//! The proxy that a connection to the internet goes through. The user can
//! name one in the settings or in the environment. Otherwise it is the one
//! that the system knows, as in a browser.
pub mod account;
#[cfg(target_os = "macos")]
mod cocoa;
pub mod sign_in;
mod tunnel;
#[cfg(windows)]
mod windows;
#[cfg(any(test, not(windows)))]
mod words;

use serde_json::Value;
use sign_in::Wanted;
use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
pub use tunnel::client;
use ureq::{
    Body, Error, Proxy,
    http::Response,
    tls::{Certificate, RootCerts, TlsConfig},
};
use url::Url;

/// Answers look like those of a script for proxies: `PROXY a:80; DIRECT`.
pub const DIRECT: &str = "DIRECT";
/// How long the answer of a script counts.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// How long a request waits for the network to say something about proxies.
const PATIENCE: Duration = Duration::from_secs(10);

/// What the system says about proxies.
#[derive(Clone, Debug, Default, PartialEq)]
struct System {
    /// Whether to ask the network for a script.
    detects: bool,
    /// The address of a script.
    script: Option<String>,
    /// What counts without a script.
    rules: Rules,
}

/// The proxies of a kind of address, and the places that need none.
#[derive(Clone, Debug, Default, PartialEq)]
struct Rules {
    http: Vec<String>,
    https: Vec<String>,
    others: Vec<String>,
    without: Vec<String>,
}

/// A proxy with its port, in the words of a script.
fn named(kind: &str, place: &str) -> Option<String> {
    let (scheme, place) = place.split_once("://").unwrap_or(("", place));
    let place = place.trim_end_matches('/');
    let (word, port) = match if scheme.is_empty() { kind } else { scheme } {
        "https" if !scheme.is_empty() => ("HTTPS", 443),
        "socks" | "socks4" | "socks4a" => ("SOCKS", 1080),
        "socks5" | "socks5h" => ("SOCKS5", 1080),
        _ => ("PROXY", 80),
    };
    let address = Url::parse(&format!("http://{place}")).ok()?;
    let host = address.host_str()?;
    // The port of `http` is left out when an address is read.
    let port = match address.port() {
        Some(port) => port,
        None if place.ends_with(":80") => 80,
        None => port,
    };
    Some(format!("{word} {host}:{port}"))
}

impl Rules {
    /// The words of Windows, such as `http=a:80;https=b:443` or `a:80`.
    #[cfg(any(windows, test))]
    fn of_windows(proxies: &str, without: &str) -> Self {
        let mut rules = Self::default();
        for entry in split(proxies) {
            let (kind, place) = entry.split_once('=').unwrap_or(("", entry));
            let kind = kind.to_ascii_lowercase();
            let Some(proxy) = named(&kind, place) else {
                continue;
            };
            match &*kind {
                "" => {
                    rules.http.push(proxy.clone());
                    rules.https.push(proxy);
                }
                "http" => rules.http.push(proxy),
                "https" => rules.https.push(proxy),
                "socks" => rules.others.push(proxy),
                _ => {}
            }
        }
        rules.without = split(without).map(str::to_ascii_lowercase).collect();
        rules
    }

    fn find(&self, url: &Url) -> String {
        if self.without.iter().any(|rule| needs_none(rule, url)) {
            return DIRECT.into();
        }
        let own = match url.scheme() {
            "http" => &self.http,
            _ => &self.https,
        };
        let proxies = if own.is_empty() { &self.others } else { own };
        match proxies.is_empty() {
            true => DIRECT.into(),
            false => proxies.join("; "),
        }
    }
}

#[cfg(any(windows, test))]
fn split(list: &str) -> impl Iterator<Item = &str> {
    let parts = list.split(|letter: char| letter == ';' || letter == ',' || letter.is_whitespace());
    parts.filter(|part| !part.is_empty())
}

/// Whether a name has this form, with `*` for anything.
fn fits(form: &str, name: &str) -> bool {
    let Some((first, rest)) = form.split_once('*') else {
        return form == name;
    };
    let Some(mut name) = name.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<_> = rest.split('*').collect();
    let last = parts.pop().unwrap_or_default();
    for part in parts {
        let Some(at) = name.find(part) else {
            return false;
        };
        name = &name[at + part.len()..];
    }
    name.ends_with(last)
}

fn host_of(url: &Url) -> &str {
    url.host_str().unwrap_or_default().trim_matches(['[', ']'])
}

/// The address of a net, whose end can be missing, such as `169.254`.
fn net_of(text: &str) -> Option<IpAddr> {
    let text = text.trim_matches(['[', ']']);
    let missing = match text.contains(':') {
        true => 0,
        false => 3_usize.saturating_sub(text.matches('.').count()),
    };
    (text.to_owned() + &".0".repeat(missing)).parse().ok()
}

/// Whether both addresses begin with the same bits.
fn is_within(address: IpAddr, net: IpAddr, bits: u32) -> bool {
    let (address, net, all) = match (address, net) {
        (IpAddr::V4(a), IpAddr::V4(b)) => (a.to_bits().into(), b.to_bits().into(), 32),
        (IpAddr::V6(a), IpAddr::V6(b)) => (a.to_bits(), b.to_bits(), 128),
        _ => return false,
    };
    bits <= all && (bits == 0 || (address ^ net) >> (all - bits) == 0)
}

/// Whether an entry of a list of the system is about this address.
fn needs_none(rule: &str, url: &Url) -> bool {
    let host = host_of(url);
    let address: Option<IpAddr> = host.parse().ok();
    if rule == "<local>" {
        return address.is_none() && !host.contains('.');
    }
    let rule = match rule.split_once("://") {
        Some((scheme, _)) if scheme != url.scheme() => return false,
        Some((_, rule)) => rule,
        None => rule,
    };
    if let Some((net, bits)) = rule.split_once('/') {
        return matches!((address, net_of(net), bits.parse()), (Some(address), Some(net), Ok(bits))
            if is_within(address, net, bits));
    }
    let (name, port) = match rule.rsplit_once(':') {
        Some((name, port)) if !name.contains(':') || name.ends_with(']') => match port.parse() {
            Ok(port) => (name, Some(port)),
            Err(_) => return false,
        },
        _ => (rule, None),
    };
    if port.is_some_and(|port: u16| Some(port) != url.port_or_known_default()) {
        return false;
    }
    let name = name.trim_matches(['[', ']']);
    match name.strip_prefix('.') {
        Some(domain) => host.ends_with(domain) && host[..host.len() - domain.len()].ends_with('.'),
        None => fits(name, host),
    }
}

/// Browsers never ask a proxy for something on this computer or its cable.
fn is_near(url: &Url) -> bool {
    let host = host_of(url);
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    match host.parse() {
        Ok(IpAddr::V4(address)) => address.is_loopback() || address.is_link_local(),
        Ok(IpAddr::V6(address)) => address.is_loopback() || address.is_unicast_link_local(),
        Err(_) => false,
    }
}

#[derive(Default)]
struct Answers {
    system: System,
    known: HashMap<String, (Instant, String)>,
}

static ANSWERS: OnceLock<Mutex<Answers>> = OnceLock::new();

fn answers<T>(use_them: impl FnOnce(&mut Answers) -> T) -> T {
    let answers = ANSWERS.get_or_init(Default::default);
    use_them(&mut answers.lock().unwrap_or_else(|error| error.into_inner()))
}

/// Checks don't depend on the computer that they run on.
#[cfg(all(feature = "smoke", not(test)))]
static PRETENDED: Mutex<Option<System>> = Mutex::new(None);
#[cfg(test)]
thread_local! {
    static PRETENDED: std::cell::RefCell<System> = std::cell::RefCell::default();
}

fn is_check() -> bool {
    cfg!(test) || cfg!(feature = "smoke") && std::env::args_os().any(|arg| arg == "--smoke-test")
}

fn variable(name: &str) -> Option<String> {
    if is_check() {
        return None;
    }
    std::env::var(name).ok()
}

/// The system has this proxy, or a script that knows better.
#[cfg(feature = "smoke")]
pub fn pretend(proxy: &str, script: Option<String>) {
    let proxies: Vec<_> = named("", proxy).into_iter().collect();
    let rules = Rules {
        http: proxies.clone(),
        https: proxies,
        ..Default::default()
    };
    let system = System {
        script,
        rules,
        ..Default::default()
    };
    #[cfg(test)]
    PRETENDED.set(system);
    #[cfg(not(test))]
    PRETENDED.lock().unwrap().replace(system);
}

fn system() -> System {
    #[cfg(test)]
    return PRETENDED.with_borrow(Clone::clone);
    #[cfg(not(test))]
    {
        #[cfg(feature = "smoke")]
        if is_check() {
            return PRETENDED.lock().unwrap().clone().unwrap_or_default();
        }
        #[cfg(windows)]
        return windows::system();
        #[cfg(not(windows))]
        words::system()
    }
}

/// The proxies that the system has for an address. This can take seconds.
pub fn of_system(url: &Url) -> String {
    if is_near(url) || !matches!(url.scheme(), "http" | "https") {
        return DIRECT.into();
    }
    let system = system();
    if !system.detects && system.script.is_none() {
        return system.rules.find(url);
    }
    // Scripts learn nothing but the place.
    let origin = url.origin().ascii_serialization();
    let known = answers(|answers| {
        if answers.system != system {
            *answers = Answers {
                system: system.clone(),
                ..Default::default()
            };
        }
        let known = answers.known.get(&origin);
        known.filter(|(at, _)| at.elapsed() < FRESH).cloned()
    });
    if let Some((_, answer)) = known {
        return answer;
    }
    let (send, receive) = mpsc::channel();
    let rules = system.rules.find(url);
    std::thread::spawn(move || {
        let answer = ask_script(&system, &origin);
        let answer = answer.unwrap_or_else(|| {
            let url = Url::parse(&origin);
            url.map_or(DIRECT.into(), |url| system.rules.find(&url))
        });
        answers(|answers| {
            if answers.system == system {
                let known = (Instant::now(), answer.clone());
                answers.known.insert(origin, known);
            }
        });
        let _ = send.send(answer);
    });
    receive.recv_timeout(PATIENCE).unwrap_or(rules)
}

/// Let the system run a script, which can come from the network.
fn ask_script(system: &System, origin: &str) -> Option<String> {
    #[cfg(windows)]
    return windows::ask(system, origin);
    #[cfg(target_os = "macos")]
    return cocoa::ask(system, origin);
    #[cfg(not(any(windows, target_os = "macos")))]
    words::ask(system, origin)
}

/// What the user says about proxies. A folder has no say in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    proxy: String,
    without: Vec<String>,
    /// Whether the certificates of the system count.
    certificates: bool,
    /// What every proxy gets to hear.
    authorization: String,
    /// These may know the account of the user.
    accounts: HashSet<String>,
    /// The name of the proxy in the directory of a company.
    principal: String,
}

impl Choice {
    pub fn new(user: &Value) -> Self {
        let without = user["http.noProxy"].as_array();
        let without = without.into_iter().flatten().filter_map(Value::as_str);
        let text = |key: &str| user[key].as_str().unwrap_or_default().trim().to_owned();
        let accounts = user["http.proxyKerberosAllowedProxies"].as_array();
        let accounts = accounts.into_iter().flatten().filter_map(Value::as_str);
        Self {
            authorization: text("http.proxyAuthorization"),
            accounts: accounts.map(str::to_ascii_lowercase).collect(),
            principal: text("http.proxyKerberosServicePrincipal"),
            proxy: text("http.proxy"),
            without: without.map(str::to_ascii_lowercase).collect(),
            certificates: user["http.systemCertificates"] != false,
        }
    }

    /// The ways to an address, the best one first. None is a direct one.
    fn ways(&self, url: &Url, env: impl Fn(&str) -> Option<String>) -> Vec<Option<Proxy>> {
        let env = |name: &str| {
            let value = env(name).or_else(|| env(&name.to_ascii_uppercase()));
            value.filter(|value| !value.trim().is_empty())
        };
        if is_near(url) {
            return vec![None];
        }
        // The same order as for extensions.
        let mut without = self.without.clone();
        if without.is_empty() {
            let list = env("no_proxy").unwrap_or_default().to_ascii_lowercase();
            without = list.split(',').map(str::to_owned).collect();
        }
        if without.iter().any(|rule| is_left_out(rule.trim(), url)) {
            return vec![None];
        }
        let named = Some(self.proxy.clone()).filter(|proxy| !proxy.is_empty());
        let named = named
            .or_else(|| env("https_proxy"))
            .or_else(|| env("http_proxy"))
            .or_else(|| env("all_proxy"));
        if let Some(proxy) = named.and_then(|proxy| Proxy::new(&proxy).ok()) {
            return vec![Some(proxy)];
        }
        ways_of(&of_system(url))
    }
}

/// Whether an entry of `http.noProxy` or `NO_PROXY` is about this address.
fn is_left_out(rule: &str, url: &Url) -> bool {
    if rule == "*" {
        return true;
    }
    let (name, port) = match rule.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (rule, None),
    };
    if name.is_empty() || port.is_some_and(|port| port.parse().ok() != url.port_or_known_default())
    {
        return false;
    }
    let (host, domain) = (host_of(url), name.trim_start_matches('.'));
    (host.strip_suffix(domain)).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// The ways in the answer of a script.
fn ways_of(answer: &str) -> Vec<Option<Proxy>> {
    let ways = answer.split(';').filter_map(|entry| {
        let (word, place) = entry.trim().split_once(' ').unwrap_or((entry.trim(), ""));
        let scheme = match &*word.to_ascii_uppercase() {
            DIRECT => return Some(None),
            "PROXY" | "HTTP" => "http",
            "HTTPS" => "https",
            "SOCKS" | "SOCKS4" => "socks4a",
            "SOCKS5" => "socks5h",
            _ => return None,
        };
        Proxy::new(&format!("{scheme}://{}", place.trim()))
            .ok()
            .map(Some)
    });
    let ways: Vec<_> = ways.collect();
    if ways.is_empty() { vec![None] } else { ways }
}

/// Whether nobody was at the other end, so that the next way can help.
fn is_dead_end(error: &Error) -> bool {
    match error {
        Error::HostNotFound
        | Error::ConnectionFailed
        | Error::ConnectProxyFailed(_)
        | Error::Timeout(ureq::Timeout::Connect | ureq::Timeout::Resolve) => true,
        Error::Io(error) => matches!(
            error.kind(),
            std::io::ErrorKind::ConnectionRefused
                | std::io::ErrorKind::HostUnreachable
                | std::io::ErrorKind::NetworkUnreachable
        ),
        _ => false,
    }
}

/// Whether nobody that the app knows itself has signed for the other end. The
/// system can know more, such as the company whose proxy looks into all that
/// goes through it.
fn is_unknown(error: &Error) -> bool {
    let text = match error {
        Error::Rustls(error) => error.to_string(),
        Error::Io(error) if error.kind() == std::io::ErrorKind::InvalidData => error.to_string(),
        _ => return false,
    };
    text.contains("UnknownIssuer")
}

fn certificates() -> RootCerts {
    static KNOWN: OnceLock<Arc<Vec<Certificate<'static>>>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| {
        let known = rustls_native_certs::load_native_certs().certs;
        let known = known
            .iter()
            .map(|one| Certificate::from_der(one).to_owned());
        Arc::new(known.collect())
    });
    RootCerts::Specific(known.clone())
}

/// Send a request on the ways that the user or the system has for its address.
/// `ask` sends it once, with a proxy and the certificates to trust. If a proxy
/// wants a sign-in, this waits for the user.
pub fn send(
    url: &Url,
    choice: &Choice,
    mut ask: impl FnMut(Option<Proxy>, TlsConfig) -> Result<Response<Body>, Error>,
) -> Result<Response<Body>, Error> {
    /// Whether the certificates of the system were needed before.
    static NEEDED: AtomicBool = AtomicBool::new(false);
    let trusting = |certificates| TlsConfig::builder().root_certs(certificates).build();
    let mut ways = choice.ways(url, variable);
    let last = ways.pop().flatten();
    let mut try_once = |way: Option<Proxy>| {
        if choice.certificates && NEEDED.load(Ordering::Relaxed) {
            return ask(way, trusting(certificates()));
        }
        let answer = ask(way.clone(), trusting(RootCerts::WebPki));
        if !choice.certificates || !answer.as_ref().is_err_and(is_unknown) {
            return answer;
        }
        let answer = ask(way, trusting(certificates()));
        NEEDED.fetch_or(answer.is_ok(), Ordering::Relaxed);
        answer
    };
    let mut once = |way: Option<Proxy>| loop {
        let answer = try_once(way.clone());
        let wanted = match &answer {
            Err(Error::Other(error)) => error.downcast_ref::<Wanted>(),
            _ => None,
        };
        if !wanted.is_some_and(sign_in::ask) {
            return answer;
        }
    };
    for way in ways {
        let answer = once(way);
        if !answer.as_ref().is_err_and(is_dead_end) {
            return answer;
        }
    }
    once(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn the_words_of_windows_name_a_proxy_for_each_kind_of_address() {
        let find =
            |proxies: &str, address: &str| Rules::of_windows(proxies, "").find(&url(address));
        assert_eq!(
            find("Proxy.corp:8080", "https://a.b"),
            "PROXY proxy.corp:8080"
        );
        assert_eq!(find("proxy.corp", "http://a.b"), "PROXY proxy.corp:80");
        assert_eq!(
            find("http://proxy.corp:80/", "http://a.b"),
            "PROXY proxy.corp:80"
        );
        assert_eq!(
            find("https://proxy.corp", "http://a.b"),
            "HTTPS proxy.corp:443"
        );
        let kinds = "http=one:1;https=two:2 https=three:3;socks=four;ftp=five:5";
        assert_eq!(find(kinds, "http://a.b"), "PROXY one:1");
        assert_eq!(find(kinds, "https://a.b"), "PROXY two:2; PROXY three:3");
        assert_eq!(
            find("http=one:1;socks=four", "https://a.b"),
            "SOCKS four:1080"
        );
        assert_eq!(find("http=one:1", "https://a.b"), DIRECT);
        assert_eq!(
            find("http=[2001:db8::1]:3128", "http://a.b"),
            "PROXY [2001:db8::1]:3128"
        );
        assert_eq!(find("", "http://a.b"), DIRECT);
        assert_eq!(find("http=;=;a b", "http://a.b"), "PROXY a:80; PROXY b:80");
    }

    #[test]
    fn places_of_a_list_need_no_proxy() {
        let needs = |rule: &str, address: &str| !needs_none(rule, &url(address));
        for (rule, address) in [
            ("<local>", "http://intranet/"),
            ("*.corp.example", "https://a.b.corp.example"),
            (".corp.example", "https://a.corp.example"),
            ("192.168.*", "http://192.168.1.20"),
            ("10.0.0.0/8", "http://10.200.3.4"),
            ("172.16/12", "http://172.31.0.1"),
            ("fd00::/8", "http://[fd12::1]"),
            ("a.example:8443", "https://a.example:8443"),
            ("a.example:443", "https://a.example"),
            ("https://a.example", "https://a.example"),
            ("*", "https://a.example"),
            ("a*c*.example", "https://abcd.example"),
            ("[2001:db8::1]:80", "http://[2001:db8::1]"),
        ] {
            assert!(!needs(rule, address), "{rule} {address}");
        }
        for (rule, address) in [
            ("<local>", "http://a.example"),
            ("<local>", "http://[2001:db8::1]"),
            ("*.corp.example", "https://corp.example"),
            (".corp.example", "https://notcorp.example"),
            ("10.0.0.0/8", "http://11.0.0.1"),
            ("10.0.0.0/33", "http://10.0.0.1"),
            ("10.0.0.0/8", "http://ten.example"),
            ("a.example:8443", "https://a.example"),
            ("http://a.example", "https://a.example"),
            ("a*c*.example", "https://acd.exampl"),
            ("a.example:x", "https://a.example"),
        ] {
            assert!(needs(rule, address), "{rule} {address}");
        }
        assert!(
            [
                "http://localhost:3",
                "http://a.localhost",
                "http://127.9.9.9",
                "http://[::1]"
            ]
            .iter()
            .all(|near| is_near(&url(near)))
        );
        assert!(!is_near(&url("http://localhost.example")));
    }

    fn told(way: &Option<Proxy>) -> String {
        way.as_ref().map_or(DIRECT.into(), |proxy| {
            format!("{:?} {}:{}", proxy.protocol(), proxy.host(), proxy.port())
        })
    }

    #[test]
    fn settings_come_before_the_environment_and_that_before_the_system() {
        let ways = |user: Value, env: &[(&str, &str)], address: &str| {
            let env = |name: &str| {
                let found = env.iter().find(|(key, _)| *key == name);
                found.map(|(_, value)| value.to_string())
            };
            let ways = Choice::new(&user).ways(&url(address), env);
            ways.iter().map(told).collect::<Vec<_>>()
        };
        let set = json!({"http.proxy": "http://me:secret@set.example:8888",
            "http.noProxy": [".free.example", "port.example:8443"]});
        let env = [
            ("HTTPS_PROXY", "http://env.example:1"),
            ("no_proxy", "a.example, b.example"),
        ];
        let page = "https://page.example";
        assert_eq!(ways(set.clone(), &env, page), ["Http set.example:8888"]);
        assert_eq!(
            ways(set.clone(), &env, "https://a.example"),
            ["Http set.example:8888"]
        );
        assert_eq!(ways(set.clone(), &env, "https://x.free.example"), [DIRECT]);
        assert_eq!(ways(set.clone(), &env, "https://free.example"), [DIRECT]);
        assert_eq!(
            ways(set.clone(), &env, "https://notfree.example"),
            ["Http set.example:8888"]
        );
        assert_eq!(
            ways(set.clone(), &env, "https://port.example:8443"),
            [DIRECT]
        );
        assert_eq!(
            ways(set.clone(), &env, "https://port.example"),
            ["Http set.example:8888"]
        );
        assert_eq!(ways(set, &env, "https://localhost"), [DIRECT]);
        assert_eq!(ways(json!({}), &env, page), ["Http env.example:1"]);
        assert_eq!(ways(json!({}), &env, "https://www.b.example"), [DIRECT]);
        assert_eq!(ways(json!({"http.noProxy": ["*"]}), &env, page), [DIRECT]);
        assert_eq!(
            ways(json!({}), &[("all_proxy", "socks5://s.example")], page),
            ["Socks5 s.example:1080"]
        );
        assert_eq!(ways(json!({}), &[("HTTPS_PROXY", " ")], page), [DIRECT]);
    }

    #[test]
    fn the_answer_of_a_script_can_have_several_ways() {
        let ways = |answer: &str| ways_of(answer).iter().map(told).collect::<Vec<_>>();
        assert_eq!(
            ways("PROXY a:1; HTTPS b:2;SOCKS c:3 ; SOCKS5 d:4; DIRECT"),
            [
                "Http a:1",
                "Https b:2",
                "Socks4A c:3",
                "Socks5h d:4",
                DIRECT
            ]
        );
        assert_eq!(ways(""), [DIRECT]);
        assert_eq!(ways("SOMETHING a:1"), [DIRECT]);
    }

    /// Something that answers each connection, and tells the first line of it.
    pub(super) fn answering(answer: String) -> (u16, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut first = String::new();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                reader.read_line(&mut first).unwrap();
                let mut line = String::from("-");
                while !line.trim().is_empty() {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                }
                stream.write_all(answer.as_bytes()).unwrap();
                if send.send(first.trim().to_owned()).is_err() {
                    break;
                }
            }
        });
        (port, receive)
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn the_system_runs_a_script() {
        const SCRIPT: &str = "function FindProxyForURL(url, host) {
            if (dnsDomainIs(host, '.free.invalid')) return 'DIRECT';
            if (shExpMatch(url, 'http:*')) return 'PROXY plain.invalid:8080; PROXY second.invalid:81';
            return 'PROXY secure.invalid:3128; DIRECT';
        }";
        let head = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig";
        let length = SCRIPT.len();
        let (port, _lines) = answering(format!(
            "{head}\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{SCRIPT}"
        ));
        let system = System {
            script: Some(format!("http://127.0.0.1:{port}/proxy.pac")),
            ..Default::default()
        };
        let ask = |origin: &str| ask_script(&system, origin).unwrap();
        assert_eq!(ask("https://a.free.invalid"), DIRECT);
        assert_eq!(
            ask("http://page.invalid"),
            "PROXY plain.invalid:8080; PROXY second.invalid:81"
        );
        let answer = ask("https://page.invalid:8443");
        assert!(answer.starts_with("PROXY secure.invalid:3128"), "{answer}");
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn nobody_answers_for_a_script_that_is_gone() {
        let system = System {
            script: Some("http://127.0.0.1:9/proxy.pac".into()),
            ..Default::default()
        };
        assert_eq!(ask_script(&system, "https://page.invalid"), None);
    }

    #[test]
    fn a_request_goes_through_the_proxy_and_on_to_the_next_one() {
        let (port, lines) = answering("HTTP/1.1 502 Busy\r\nContent-Length: 0\r\n\r\n".into());
        let agent: ureq::Agent = ureq::Agent::config_builder().build().into();
        let page = url("https://page.invalid/a?b");
        let ask = |proxy: Option<Proxy>, tls| {
            let request = agent.get(page.as_str()).config();
            request.proxy(proxy).tls_config(tls).build().call()
        };
        let choice = Choice::new(&json!({"http.proxy": format!("http://127.0.0.1:{port}")}));
        assert!(matches!(
            send(&page, &choice, ask),
            Err(Error::ConnectProxyFailed(_))
        ));
        // The proxy learns the place, but not the page.
        assert_eq!(lines.recv().unwrap(), "CONNECT page.invalid:443 HTTP/1.1");

        let mut asked = vec![];
        let mut problems = vec![Error::HostNotFound, Error::Tls("strange")];
        problems.reverse();
        PRETENDED.set(System {
            rules: Rules::of_windows("one.invalid:1 two.invalid:2 three.invalid:3", ""),
            ..Default::default()
        });
        let page = url("https://next.invalid");
        let answer = send(&page, &Choice::default(), |proxy, _| {
            asked.push(told(&proxy));
            Err(problems.pop().unwrap())
        });
        assert!(matches!(answer, Err(Error::Tls(_))));
        assert_eq!(asked, ["Http one.invalid:1", "Http two.invalid:2"]);
    }

    #[test]
    fn certificates_of_the_system_help_when_the_app_knows_nobody() {
        let unknown = || {
            let text = "invalid peer certificate: UnknownIssuer";
            Error::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, text))
        };
        let page = url("https://127.0.0.1/");
        let roots = |tls: &TlsConfig| matches!(tls.root_certs(), RootCerts::Specific(_));
        let mut asked = vec![];
        let choice = Choice::new(&json!({"http.systemCertificates": false}));
        let answer = send(&page, &choice, |_, tls| {
            asked.push(roots(&tls));
            Err(unknown())
        });
        assert!(answer.is_err());
        assert_eq!(asked, [false]);
        for expected in [&[false, true][..], &[true]] {
            asked.clear();
            let answer = send(&page, &Choice::new(&json!({})), |_, tls| {
                asked.push(roots(&tls));
                match roots(&tls) {
                    true => Ok(Response::new(Body::builder().data(""))),
                    false => Err(unknown()),
                }
            });
            assert!(answer.is_ok());
            assert_eq!(asked, expected);
        }
    }
}
