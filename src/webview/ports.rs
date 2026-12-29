//! Addresses of this computer in the pages of extensions. A page can know a
//! server by a port that is always the same, wherever the server listens.
#[cfg(windows)]
use url::Url;

/// Pairs of the port that a page names and the one that it gets.
pub(super) type Ports = Vec<(u16, u16)>;

#[cfg(windows)]
const HERE: [&str; 3] = ["localhost", "127.0.0.1", "0.0.0.0"];

#[cfg(windows)]
fn mapped(address: &str, ports: &[(u16, u16)]) -> Option<String> {
    let mut url = Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !HERE.contains(&url.host_str()?) {
        return None;
    }
    let named = url.port()?;
    let &(_, real) = ports.iter().find(|(port, _)| *port == named)?;
    if real == named {
        return None;
    }
    url.set_port(Some(real)).ok()?;
    Some(url.into())
}

/// Send the requests of a page to the other ports. The page doesn't notice.
#[cfg(windows)]
pub(super) fn attach(browser: &wry::WebView, ports: Ports) -> anyhow::Result<()> {
    use ::windows::Win32::Foundation::E_POINTER;
    use ::windows::core::{HSTRING, Interface, PWSTR};
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL, ICoreWebView2_22,
        },
        WebResourceRequestedEventHandler, take_pwstr,
    };
    use wry::WebViewExtWindows;
    if ports.is_empty() {
        return Ok(());
    }
    let core = browser.webview();
    for (port, _) in &ports {
        for (scheme, host) in ["http", "https"]
            .into_iter()
            .flat_map(|scheme| HERE.map(|host| (scheme, host)))
        {
            let filter = HSTRING::from(format!("{scheme}://{host}:{port}/*"));
            // SAFETY: Called on the UI thread with a live browser.
            unsafe {
                if let Ok(core) = core.cast::<ICoreWebView2_22>() {
                    core.AddWebResourceRequestedFilterWithRequestSourceKinds(
                        &filter,
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                    )?;
                } else {
                    core.AddWebResourceRequestedFilter(
                        &filter,
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    )?;
                }
            }
        }
    }
    let change = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
        let args = args.ok_or(E_POINTER)?;
        // SAFETY: The arguments are valid while the handler runs.
        unsafe {
            let request = args.Request()?;
            let mut address = PWSTR::null();
            request.Uri(&mut address)?;
            if let Some(address) = mapped(&take_pwstr(address), &ports) {
                request.SetUri(&HSTRING::from(address))?;
            }
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: The browser belongs to the UI thread and owns its handler.
    unsafe { core.add_WebResourceRequested(&change, &mut token)? };
    Ok(())
}

/// Only WebView2 can send requests to another port. For others the app listens
/// where the page expects the server, and passes everything on.
#[cfg(any(not(windows), drawn_pages, test))]
#[cfg_attr(windows, allow(dead_code))]
pub(super) mod ways {
    use super::Ports;
    use std::{
        cell::RefCell,
        io,
        net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
        rc::{Rc, Weak},
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering::Relaxed},
        },
        thread::{Builder, JoinHandle},
        time::Duration,
    };

    /// No server of a page needs more connections at the same time.
    const MOST: usize = 256;
    const HERE: [IpAddr; 2] = [
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
    ];

    /// Pages that name the same port share this. It ends with the last one.
    pub struct Way {
        port: u16,
        shared: Arc<Shared>,
        doors: Vec<(SocketAddr, JoinHandle<()>)>,
    }

    struct Shared {
        /// Where the server listens. A later page can know better.
        to: AtomicU16,
        ends: AtomicBool,
        open: AtomicUsize,
    }

    thread_local! {
        static ALL: RefCell<Vec<Weak<Way>>> = RefCell::default();
    }

    /// Open a way for each pair, for as long as the result lives.
    pub fn open(ports: &Ports) -> Vec<Rc<Way>> {
        let pairs = ports.iter().filter(|(port, to)| port != to);
        // Two that lead to each other would go round for ever.
        let pairs = pairs.filter(|(port, to)| {
            let is_door = |to: &u16| ports.iter().any(|(port, _)| port == to);
            !is_door(to) && !leads(*port, *to)
        });
        let ways = pairs.filter_map(|(port, to)| way(*port, *to));
        ways.collect()
    }

    fn all() -> Vec<Rc<Way>> {
        ALL.with_borrow_mut(|all| {
            all.retain(|way| way.strong_count() > 0);
            all.iter().filter_map(Weak::upgrade).collect()
        })
    }

    /// Whether a way that is open already begins or ends at the wrong side.
    fn leads(port: u16, to: u16) -> bool {
        (all().iter()).any(|way| way.port == to || way.shared.to.load(Relaxed) == port)
    }

    fn way(port: u16, to: u16) -> Option<Rc<Way>> {
        if let Some(way) = all().into_iter().find(|way| way.port == port) {
            way.shared.to.store(to, Relaxed);
            return Some(way);
        }
        let shared = Arc::new(Shared {
            to: AtomicU16::new(to),
            ends: AtomicBool::new(false),
            open: AtomicUsize::new(0),
        });
        let mut doors = vec![];
        for host in HERE {
            let address = SocketAddr::new(host, port);
            let shared = shared.clone();
            let door = TcpListener::bind(address).and_then(|door| {
                let run = move || listen(&door, &shared);
                Builder::new().name("port of a page".into()).spawn(run)
            });
            match door {
                Ok(door) => doors.push((address, door)),
                // Some computers don't have the newer addresses.
                Err(_) if host.is_ipv6() => {}
                Err(error) => eprintln!("A page can't use port {port}: {error}"),
            }
        }
        if doors.is_empty() {
            return None;
        }
        let way = Rc::new(Way {
            port,
            shared,
            doors,
        });
        ALL.with_borrow_mut(|all| all.push(Rc::downgrade(&way)));
        Some(way)
    }

    impl Drop for Way {
        fn drop(&mut self) {
            self.shared.ends.store(true, Relaxed);
            for (address, door) in self.doors.drain(..) {
                // It waits for somebody to come.
                if TcpStream::connect_timeout(&address, Duration::from_secs(1)).is_ok() {
                    let _ = door.join();
                }
            }
        }
    }

    fn listen(door: &TcpListener, shared: &Arc<Shared>) {
        for page in door.incoming() {
            if shared.ends.load(Relaxed) {
                return;
            }
            let Ok(page) = page else {
                // There can be too many open files for a moment.
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };
            if shared.open.load(Relaxed) >= MOST {
                continue;
            }
            shared.open.fetch_add(1, Relaxed);
            let guest = shared.clone();
            let run = move || {
                let _ = pass(&page, guest.to.load(Relaxed));
                guest.open.fetch_sub(1, Relaxed);
            };
            if Builder::new().spawn(run).is_err() {
                shared.open.fetch_sub(1, Relaxed);
            }
        }
    }

    fn pass(page: &TcpStream, to: u16) -> io::Result<()> {
        let mut server = Err(io::ErrorKind::ConnectionRefused.into());
        for host in HERE {
            let address = SocketAddr::new(host, to);
            server = TcpStream::connect_timeout(&address, Duration::from_secs(10));
            if server.is_ok() {
                break;
            }
        }
        let server = &server?;
        page.set_nodelay(true)?;
        server.set_nodelay(true)?;
        let carry = |mut from: &TcpStream, mut to: &TcpStream| {
            let done = io::copy(&mut from, &mut to);
            // The other side can still have something to say, unless this one
            // is gone.
            let _ = to.shutdown(Shutdown::Write);
            if done.is_err() {
                let _ = from.shutdown(Shutdown::Both);
            }
        };
        std::thread::scope(|scope| {
            Builder::new().spawn_scoped(scope, || carry(server, page))?;
            carry(page, server);
            Ok(())
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::io::{Read, Write};
        use std::prelude::v1::test;
        use std::sync::Mutex;

        /// A server that says its name and then repeats what it hears.
        fn server(name: &'static str) -> u16 {
            let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let port = door.local_addr().unwrap().port();
            std::thread::spawn(move || {
                for guest in door.incoming() {
                    let mut guest = guest.unwrap();
                    guest.write_all(name.as_bytes()).unwrap();
                    let mut heard = String::new();
                    guest.read_to_string(&mut heard).unwrap();
                    guest.write_all(heard.as_bytes()).unwrap();
                }
            });
            port
        }

        /// A port that no other check of this program got.
        fn free() -> u16 {
            static GIVEN: Mutex<Vec<u16>> = Mutex::new(vec![]);
            loop {
                let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
                let port = door.local_addr().unwrap().port();
                let mut given = GIVEN.lock().unwrap();
                if !given.contains(&port) {
                    given.push(port);
                    return port;
                }
            }
        }

        fn ask(host: IpAddr, port: u16, text: &str) -> io::Result<String> {
            let mut stream = TcpStream::connect((host, port))?;
            stream.write_all(text.as_bytes())?;
            stream.shutdown(Shutdown::Write)?;
            let mut answer = String::new();
            stream.read_to_string(&mut answer)?;
            Ok(answer)
        }

        #[test]
        fn a_page_reaches_the_server_by_the_port_that_it_knows() {
            let (one, two, port) = (server("one "), server("two "), free());
            let way = open(&vec![(port, one)]);
            let long = "text ".repeat(100_000);
            for host in HERE {
                let door = way[0].doors.iter().any(|(address, _)| address.ip() == host);
                if door {
                    assert_eq!(ask(host, port, &long).unwrap(), format!("one {long}"));
                }
            }
            let here = HERE[0];
            assert_eq!(ask(here, port, "").unwrap(), "one ");
            // Another page of the extension, after its server has moved.
            let second = open(&vec![(port, two)]);
            assert!(Rc::ptr_eq(&way[0], &second[0]));
            assert_eq!(ask(here, port, "a").unwrap(), "two a");
            drop(way);
            assert_eq!(ask(here, port, "b").unwrap(), "two b");
            drop(second);
            assert!(ask(here, port, "").is_err());
            // The port is free for others again.
            drop(TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap());
        }

        #[test]
        fn ports_that_lead_to_each_other_stay_closed() {
            let (one, two) = (free(), free());
            assert!(open(&vec![(one, one)]).is_empty());
            assert!(open(&vec![(one, two), (two, one)]).is_empty());
            let way = open(&vec![(one, two)]);
            assert_eq!(way.len(), 1);
            assert!(open(&vec![(two, one)]).is_empty());
        }

        #[test]
        fn a_page_hears_at_once_that_there_is_no_server() {
            let (port, gone) = (free(), free());
            let _way = open(&vec![(port, gone)]);
            let answer = ask(HERE[0], port, "");
            assert!(answer.is_err() || answer.unwrap().is_empty());
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn only_the_named_ports_of_this_computer_become_others() {
        fn there(address: &str) -> Option<String> {
            mapped(address, &[(3000, 4711), (80, 81), (5000, 5000)])
        }
        assert_eq!(
            there("http://localhost:3000/a%20b?c=1#d").as_deref(),
            Some("http://localhost:4711/a%20b?c=1#d")
        );
        for host in ["127.0.0.1", "0.0.0.0"] {
            let real = format!("https://{host}:4711/");
            assert_eq!(there(&format!("https://{host}:3000")), Some(real));
        }
        for other in [
            "http://localhost:5000/",
            "http://localhost:3001/",
            "http://localhost/",
            "http://example.com:3000/",
            "http://localhost.example.com:3000/",
            "ws://localhost:3000/",
            "nonsense",
        ] {
            assert_eq!(there(other), None, "{other}");
        }
    }
}
