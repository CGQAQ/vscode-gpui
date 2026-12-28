//! macOS runs the script that names the proxies. The app fetches it, since
//! macOS lets apps only have pages with encryption by themselves.
use super::{Choice, DIRECT, FRESH, System, client, named, send};
use objc2::{rc::autoreleasepool, runtime::AnyObject};
use objc2_core_foundation::{CFRetained, CFRunLoop, CFRunLoopSource, CFString};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSURL};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    ffi::c_void,
    ptr::NonNull,
    sync::Mutex,
    time::{Duration, Instant},
};
use ureq::Agent;
use url::Url;

/// Browsers take no longer scripts either.
const LONGEST: u64 = 1024 * 1024;
/// Where a network has its script, if it tells nothing else.
const WANTED: &str = "http://wpad/wpad.dat";
/// How long a script that is not there counts.
const GONE: Duration = Duration::from_secs(20);
const PATIENCE: Duration = Duration::from_secs(20);

type Proxies = NSArray<NSDictionary<NSString, AnyObject>>;
type Done = unsafe extern "C-unwind" fn(*mut c_void, *const AnyObject, *const AnyObject);

/// `CFStreamClientContext`, which has functions for its value too.
#[repr(C)]
struct Client {
    version: isize,
    value: *const c_void,
    functions: [*const c_void; 3],
}

#[link(name = "CFNetwork", kind = "framework")]
unsafe extern "C-unwind" {
    static kCFProxyTypeKey: &'static NSString;
    static kCFProxyHostNameKey: &'static NSString;
    static kCFProxyPortNumberKey: &'static NSString;
    static kCFProxyTypeNone: &'static NSString;
    static kCFProxyTypeHTTP: &'static NSString;
    static kCFProxyTypeHTTPS: &'static NSString;
    static kCFProxyTypeSOCKS: &'static NSString;
    fn CFNetworkExecuteProxyAutoConfigurationScript(
        script: &NSString,
        target: &NSURL,
        done: Done,
        client: *mut Client,
    ) -> Option<NonNull<CFRunLoopSource>>;
}

fn fetch(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    let bytes = match url.scheme() {
        "file" => {
            let path = url.to_file_path().ok()?;
            let is_short = std::fs::metadata(&path).ok()?.len() <= LONGEST;
            is_short.then(|| std::fs::read(path).ok())??
        }
        "http" | "https" => {
            // Nobody knows a proxy yet.
            let choice = Choice {
                without: vec!["*".into()],
                certificates: true,
                ..Default::default()
            };
            let mut answer = send(&url, &choice, |proxy, tls| {
                let config = Agent::config_builder().proxy(proxy).tls_config(tls);
                let config = config.timeout_global(Some(PATIENCE)).build();
                client(config).get(url.as_str()).call()
            });
            let body = answer.as_mut().ok()?.body_mut();
            body.with_config().limit(LONGEST).read_to_vec().ok()?
        }
        _ => return None,
    };
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The proxies in the words of a script.
fn words(proxies: &Proxies) -> String {
    let words = proxies.iter().filter_map(|proxy| {
        // SAFETY: macOS has these names for as long as the app runs.
        let [kind, host, port] =
            unsafe { [kCFProxyTypeKey, kCFProxyHostNameKey, kCFProxyPortNumberKey] };
        let text = |key| proxy.objectForKey(key)?.downcast::<NSString>().ok();
        let kind = text(kind)?;
        // SAFETY: as above.
        let kinds = unsafe {
            [
                (kCFProxyTypeNone, DIRECT),
                (kCFProxyTypeHTTP, ""),
                (kCFProxyTypeHTTPS, ""),
                (kCFProxyTypeSOCKS, "socks5"),
            ]
        };
        let (_, kind) = kinds.into_iter().find(|(name, _)| **name == *kind)?;
        if kind == DIRECT {
            return Some(DIRECT.to_owned());
        }
        let mut place = text(host)?.to_string();
        if place.contains(':') && !place.starts_with('[') {
            place = format!("[{place}]");
        }
        if let Some(port) = proxy.objectForKey(port)
            && let Ok(port) = port.downcast::<NSNumber>()
        {
            place += &format!(":{}", port.intValue());
        }
        named(kind, &place)
    });
    words.collect::<Vec<_>>().join("; ")
}

/// macOS calls this once, on the thread that asked.
unsafe extern "C-unwind" fn done(
    value: *mut c_void,
    proxies: *const AnyObject,
    _: *const AnyObject,
) {
    // SAFETY: `run` has the place for the answer until nobody calls this
    // any more. Without a mistake, the second one is a list of proxies.
    unsafe {
        if let Some(proxies) = proxies.cast::<Proxies>().as_ref() {
            (*value.cast::<RefCell<String>>()).replace(words(proxies));
        }
    }
    if let Some(here) = CFRunLoop::current() {
        here.stop();
    }
}

/// What the script says about an address. This waits for it.
fn run(script: &str, address: &str) -> Option<String> {
    let answer = RefCell::new(String::new());
    let mut client = Client {
        version: 0,
        value: (&raw const answer).cast(),
        functions: [std::ptr::null(); 3],
    };
    let target = NSURL::URLWithString(&NSString::from_str(address))?;
    let here = CFRunLoop::current()?;
    let mode = CFString::from_static_str("code-gpui.proxies");
    // SAFETY: the texts and the client live until the end of this function,
    // and the source belongs to the caller.
    let source: CFRetained<CFRunLoopSource> = unsafe {
        let script = NSString::from_str(script);
        CFRetained::from_raw(CFNetworkExecuteProxyAutoConfigurationScript(
            &script,
            &target,
            done,
            &raw mut client,
        )?)
    };
    here.add_source(Some(&source), Some(&mode));
    CFRunLoop::run_in_mode(Some(&mode), PATIENCE.as_secs_f64(), false);
    here.remove_source(Some(&source), Some(&mode));
    // Nobody calls `done` after this.
    source.invalidate();
    Some(answer.into_inner()).filter(|answer| !answer.is_empty())
}

/// What a script of the network or the one of the user says.
pub(super) fn ask(system: &System, origin: &str) -> Option<String> {
    type Known = BTreeMap<String, (Instant, Option<String>)>;
    /// Two scripts at the same time are too much for macOS.
    static KNOWN: Mutex<Known> = Mutex::new(BTreeMap::new());
    let mut known = KNOWN.lock().unwrap_or_else(|error| error.into_inner());
    known.retain(|_, (at, script)| {
        let time = if script.is_some() { FRESH } else { GONE };
        at.elapsed() < time
    });
    let scripts = [system.detects.then_some(WANTED), system.script.as_deref()];
    scripts.into_iter().flatten().find_map(|address| {
        let (_, script) = known
            .entry(address.to_owned())
            .or_insert_with(|| (Instant::now(), fetch(address)));
        autoreleasepool(|_| run(script.as_deref()?, &format!("{origin}/")))
    })
}
