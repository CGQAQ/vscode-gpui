//! The way through a proxy to an encrypted place, with a sign-in if the proxy
//! wants one. The client that sends requests knows only names and passwords.
use super::{
    account,
    sign_in::{self, Password, Place, Wanted},
};
use crate::installed::policy;
use std::io::{self, ErrorKind, Read, Write};
use ureq::{
    Agent, Error, ProxyProtocol,
    config::Config,
    unversioned::{
        resolver::DefaultResolver,
        transport::{
            Buffers, ConnectionDetails, Connector, Either, NextTimeout, RustlsConnector,
            SocksConnector, TcpConnector, Transport, TransportAdapter,
        },
    },
};

/// No sign-in takes longer than this.
const STEPS: usize = 8;
const LONGEST_HEAD: usize = 64 * 1024;
const LONGEST_PAGE: u64 = 1024 * 1024;

pub fn client(config: Config) -> Agent {
    let connector =
        ().chain(SocksConnector::default())
            .chain(Tunnel)
            .chain(TcpConnector::default())
            .chain(RustlsConnector::default());
    Agent::with_parts(config, connector, DefaultResolver::default())
}

#[derive(Debug)]
struct Tunnel;

/// What a proxy says to a request for a way through.
#[derive(Debug, PartialEq)]
struct Answer {
    status: u16,
    /// Each one starts with the name of a way to sign in.
    offers: Vec<String>,
    /// Whether the same connection can go on.
    stays: bool,
}

impl Answer {
    fn read(input: &mut impl Read) -> io::Result<Self> {
        let strange = || io::Error::new(ErrorKind::InvalidData, "The proxy sent no answer");
        let mut head = vec![];
        // What follows belongs to somebody else.
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            input.read_exact(&mut byte)?;
            head.push(byte[0]);
            if head.len() > LONGEST_HEAD {
                return Err(strange());
            }
        }
        let head = String::from_utf8_lossy(&head);
        let mut lines = head.split("\r\n");
        let first = lines.next().unwrap_or_default();
        let status = first
            .split(' ')
            .nth(1)
            .and_then(|status| status.parse().ok());
        let mut answer = Self {
            status: status.ok_or_else(strange)?,
            offers: vec![],
            stays: first.starts_with("HTTP/1.1 "),
        };
        let mut length = 0;
        for (name, value) in lines.filter_map(|line| line.split_once(':')) {
            let value = value.trim();
            match &*name.to_ascii_lowercase() {
                "proxy-authenticate" => {
                    let offers = value.split(',').map(|offer| offer.trim().to_owned());
                    answer.offers.extend(offers);
                }
                "content-length" => length = value.parse().map_err(|_| strange())?,
                "transfer-encoding" => answer.stays = false,
                "connection" | "proxy-connection" if value.eq_ignore_ascii_case("close") => {
                    answer.stays = false;
                }
                _ => {}
            }
        }
        if answer.status == 407 && answer.stays {
            answer.stays = length <= LONGEST_PAGE
                && io::copy(&mut input.take(length), &mut io::sink())? == length;
        }
        Ok(answer)
    }

    /// What it says about a way to sign in.
    fn offer(&self, scheme: &str) -> Option<&str> {
        self.offers.iter().find_map(|offer| {
            let (name, rest) = offer.split_once(' ').unwrap_or((offer, ""));
            name.eq_ignore_ascii_case(scheme).then(|| rest.trim())
        })
    }
}

impl<In: Transport> Connector<In> for Tunnel {
    type Out = Either<In, Box<dyn Transport>>;

    fn connect(
        &self,
        details: &ConnectionDetails,
        chained: Option<In>,
    ) -> Result<Option<Self::Out>, Error> {
        if let Some(transport) = chained {
            return Ok(Some(Either::A(transport)));
        }
        let proxy = details
            .config
            .proxy()
            .filter(|proxy| matches!(proxy.protocol(), ProxyProtocol::Http | ProxyProtocol::Https));
        let Some(proxy) = proxy else {
            return Ok(None);
        };
        let place = Place::of(proxy);
        let (Some(host), Some(scheme)) = (details.uri.host(), details.uri.scheme_str()) else {
            return Err(Error::BadUri(details.uri.to_string()));
        };
        let usual = if scheme == "https" { 443 } else { 80 };
        let target = format!("{host}:{}", details.uri.port_u16().unwrap_or(usual));

        let policy = policy::current();
        let choice = &policy.proxies;
        let after = sign_in::answers(&place);
        let own = proxy.username().map(|user| Password {
            user: user.to_owned(),
            password: proxy.password().unwrap_or_default().to_owned(),
        });
        let mut authorization = match &*choice.authorization {
            "" => own
                .map(|own| own.header())
                .or_else(|| sign_in::password(&place).map(|password| password.header())),
            own => Some(own.to_owned()),
        };
        let had_password = authorization.is_some();
        let mut talk: Option<(&str, account::Exchange)> = None;
        let mut open: Option<Box<dyn Transport>> = None;
        for _ in 0..STEPS {
            let transport = match open.take() {
                Some(transport) => transport,
                None => reach(details, proxy.uri())?,
            };
            let mut stream = TransportAdapter::new(transport, details.current_time.clone());
            stream.set_timeout(details.timeout);
            write!(stream, "CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n")?;
            write!(stream, "Proxy-Connection: Keep-Alive\r\n")?;
            if let Some(authorization) = authorization.take() {
                write!(stream, "Proxy-Authorization: {authorization}\r\n")?;
            }
            stream.write_all(b"\r\n")?;
            stream.flush()?;
            let answer = Answer::read(&mut stream)?;
            match answer.status {
                200..=299 => return Ok(Some(Either::B(Box::new(Through(stream.into_inner()))))),
                407 => {}
                status => {
                    let reason = format!("{place} answered with status {status}");
                    return Err(Error::ConnectProxyFailed(reason));
                }
            }
            // The account of the user, in as many steps as it takes.
            if let Some((scheme, exchange)) = &mut talk {
                let riddle = answer.offer(scheme).filter(|riddle| !riddle.is_empty());
                let token = riddle.and_then(account::decode).filter(|_| answer.stays);
                if let Some(token) = token.and_then(|token| exchange.step(Some(&token)).ok()) {
                    authorization = Some(format!("{scheme} {}", account::encode(&token)));
                    open = Some(stream.into_inner());
                    continue;
                }
            } else if sign_in::may_tell(&place, choice) {
                let service = account::service(&place.host, &choice.principal);
                let begin = |scheme: &'static str| {
                    answer.offer(scheme)?;
                    let mut exchange = account::Exchange::new(scheme, &service).ok()?;
                    let token = exchange.step(None).ok()?;
                    Some((
                        format!("{scheme} {}", account::encode(&token)),
                        (scheme, exchange),
                    ))
                };
                if let Some((first, exchange)) = begin("Negotiate").or_else(|| begin("NTLM")) {
                    authorization = Some(first);
                    talk = Some(exchange);
                    open = answer.stays.then(|| stream.into_inner());
                    continue;
                }
            }
            let has_account = answer.offer("Negotiate").is_some()
                || cfg!(windows) && answer.offer("NTLM").is_some();
            let wanted = Wanted {
                password: answer.offer("Basic").is_some(),
                // Nobody has two accounts.
                account: has_account && talk.is_none(),
                refused: had_password || talk.is_some(),
                after,
                place,
            };
            if wanted.password || wanted.account {
                return Err(Error::Other(Box::new(wanted)));
            }
            let reason = match talk {
                Some(_) => format!("{} does not accept your account", wanted.place),
                None => format!("{} wants an unknown kind of sign-in", wanted.place),
            };
            return Err(Error::ConnectProxyFailed(reason));
        }
        Err(Error::ConnectProxyFailed(format!("{place} asks for ever")))
    }
}

/// A connection to the proxy itself.
fn reach(details: &ConnectionDetails, uri: &ureq::http::Uri) -> Result<Box<dyn Transport>, Error> {
    let config = Config::builder()
        .proxy(None)
        .tls_config(details.config.tls_config().clone())
        .build();
    let resolver = details.resolver;
    (details.run_connector)(&ConnectionDetails {
        uri,
        addrs: resolver.resolve(uri, &config, details.timeout)?,
        config: &config,
        request_level: details.request_level,
        resolver,
        now: details.now,
        timeout: details.timeout,
        current_time: details.current_time.clone(),
        run_connector: details.run_connector.clone(),
        register_shutdown: details.register_shutdown.clone(),
    })
}

/// A way through. It can be encrypted up to the proxy, but the place behind
/// it needs an encryption of its own.
#[derive(Debug)]
struct Through(Box<dyn Transport>);

impl Transport for Through {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.0.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        self.0.transmit_output(amount, timeout)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        self.0.await_input(timeout)
    }

    fn is_open(&mut self) -> bool {
        self.0.is_open()
    }

    fn is_tls(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxies::{
        Choice, send,
        sign_in::{Answer as Reply, tests::*},
    };
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        sync::mpsc::{self, Receiver},
    };
    use url::Url;

    /// The first line of a request, and what it says about somebody.
    fn head(input: &mut impl BufRead) -> Option<(String, Option<String>)> {
        let mut lines = vec![];
        loop {
            let mut line = String::new();
            if input.read_line(&mut line).ok()? == 0 {
                return None;
            }
            if line.trim().is_empty() {
                break;
            }
            lines.push(line.trim().to_owned());
        }
        let name = "Proxy-Authorization: ";
        let said = lines.iter().find_map(|line| line.strip_prefix(name));
        Some((lines[0].clone(), said.map(str::to_owned)))
    }

    /// A proxy with one page behind it. The guard lets somebody in, or says
    /// what it wants to hear. The first line of each request comes back, with
    /// the number of its connection.
    fn proxy(
        stays: bool,
        mut guard: impl FnMut(Option<&str>) -> Result<(), Vec<String>> + Send + 'static,
    ) -> (String, Receiver<(usize, String)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (told, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for (number, stream) in listener.incoming().enumerate() {
                let mut stream = stream.unwrap();
                let mut input = BufReader::new(stream.try_clone().unwrap());
                while let Some((first, said)) = head(&mut input) {
                    let _ = told.send((number, first));
                    let Err(offers) = guard(said.as_deref()) else {
                        stream.write_all(b"HTTP/1.1 200 Come in\r\n\r\n").unwrap();
                        head(&mut input).unwrap();
                        let page = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello";
                        stream.write_all(page).unwrap();
                        break;
                    };
                    let offers: String = (offers.iter())
                        .map(|offer| format!("Proxy-Authenticate: {offer}\r\n"))
                        .collect();
                    let connection = if stays { "Keep-Alive" } else { "close" };
                    let text = format!(
                        "HTTP/1.1 407 Who are you?\r\n{offers}Proxy-Connection: {connection}\r\nContent-Length: 4\r\n\r\nWho?"
                    );
                    stream.write_all(text.as_bytes()).unwrap();
                    if !stays {
                        break;
                    }
                }
            }
        });
        (address, lines)
    }

    fn get(settings: serde_json::Value) -> Result<String, String> {
        policy::tests::choose(settings.clone());
        let page = Url::parse("http://page.invalid/").unwrap();
        let agent = client(Agent::config_builder().build());
        let answer = send(&page, &Choice::new(&settings), |proxy, tls| {
            let request = agent.get(page.as_str()).config();
            request.proxy(proxy).tls_config(tls).build().call()
        });
        let mut answer = answer.map_err(|error| error.to_string())?;
        answer
            .body_mut()
            .read_to_string()
            .map_err(|error| error.to_string())
    }

    #[test]
    fn a_name_and_a_password_are_asked_for_once() {
        let right = word("me", "pass:word").header();
        let guard = move |said: Option<&str>| match said {
            Some(said) if said == right => Ok(()),
            _ => Err(vec!["Basic realm=\"Somewhere, far\"".into()]),
        };
        let (address, lines) = proxy(false, guard.clone());
        let (closed, _lines) = proxy(false, guard.clone());
        let (known, known_lines) = proxy(true, guard);
        let (told, questions) = mpsc::channel();
        let no = closed.clone();
        answer_with(move |question| {
            let place = question.wanted.place.address();
            let seen = (
                place.clone(),
                question.wanted.refused,
                question.user.clone(),
            );
            told.send(seen).unwrap();
            assert!(question.wanted.password && !question.wanted.account);
            let password = if question.wanted.refused {
                "pass:word"
            } else {
                "wrong"
            };
            (place != no).then(|| Reply::Password {
                password: word("me", password),
                keep: false,
            })
        });
        let settings = json!({"http.proxy": address});
        assert_eq!(get(settings.clone()).unwrap(), "hello");
        let asked: Vec<_> = questions.try_iter().collect();
        assert_eq!(
            asked,
            [
                (address.clone(), false, String::new()),
                (address, true, "me".into())
            ]
        );
        assert_eq!(lines.try_iter().count(), 3);
        // The next request says it right away.
        assert_eq!(get(settings).unwrap(), "hello");
        assert_eq!(lines.recv().unwrap().1, "CONNECT page.invalid:80 HTTP/1.1");
        assert!(lines.try_recv().is_err() && questions.try_recv().is_err());

        // A no counts for a while.
        for _ in 0..2 {
            let error = get(json!({"http.proxy": closed})).unwrap_err();
            assert!(error.ends_with("wants a sign-in"), "{error}");
        }
        assert_eq!(questions.try_iter().count(), 1);

        // An address or a setting can have the answer already.
        let own = known.replace("http://", "http://me:pass%3Aword@");
        assert_eq!(get(json!({"http.proxy": own})).unwrap(), "hello");
        let own = word("me", "pass:word").header();
        let settings = json!({"http.proxy": known, "http.proxyAuthorization": own});
        assert_eq!(get(settings).unwrap(), "hello");
        assert_eq!(known_lines.try_iter().count(), 2);
        assert!(questions.try_recv().is_err());
    }

    #[cfg(windows)]
    #[test]
    fn windows_signs_in_with_the_account_of_the_user() {
        use crate::proxies::account::{decode, encode, system::tests::Guard};
        for (scheme, stays) in [("Negotiate", true), ("NTLM", true), ("NTLM", false)] {
            let mut guard = Guard::new(scheme);
            let (address, lines) = proxy(stays, move |said| {
                let offers = || vec!["Digest realm=\"x\"".into(), format!("Basic, {scheme}")];
                let Some(token) = said.and_then(|said| said.strip_prefix(scheme)) else {
                    guard = Guard::new(scheme);
                    return Err(offers());
                };
                match guard.hear(&decode(token.trim()).unwrap()) {
                    Ok(None) => Ok(()),
                    Ok(Some(riddle)) => Err(vec![format!("{scheme} {}", encode(&riddle))]),
                    Err(_) => Err(offers()),
                }
            });
            let mut settings = json!({"http.proxy": address});
            settings["http.proxyKerberosAllowedProxies"] = json!([address]);
            let answer = get(settings);
            let connections: Vec<_> = lines.try_iter().map(|(number, _)| number).collect();
            if stays {
                assert_eq!(answer.unwrap(), "hello", "{scheme}");
                assert_eq!(connections, [0, 0, 0]);
            } else {
                // The riddle got lost with its connection.
                assert!(answer.unwrap_err().contains("proxy"));
                assert_eq!(connections, [0, 1]);
            }
        }
    }

    #[test]
    fn other_answers_of_a_proxy_end_it() {
        let read = |text: &str| Answer::read(&mut text.as_bytes());
        let answer = read(
            "HTTP/1.1 407 No\r\nproxy-authenticate: Negotiate, NTLM\r\nContent-Length: 2\r\n\r\nno",
        )
        .unwrap();
        assert!(
            answer.stays && answer.offer("ntlm") == Some("") && answer.offer("Basic").is_none()
        );
        let answer =
            read("HTTP/1.1 407 No\r\nProxy-Authenticate: NTLM TlRM\r\nContent-Length: 9\r\n\r\nno")
                .unwrap();
        assert_eq!((answer.stays, answer.offer("NTLM")), (false, Some("TlRM")));
        assert!(!read("HTTP/1.0 407 No\r\n\r\n").unwrap().stays);
        assert!(
            !read("HTTP/1.1 407 No\r\nTransfer-Encoding: chunked\r\n\r\n")
                .unwrap()
                .stays
        );
        for strange in ["", "HTTP/1.1 200 OK\r\n", "SSH-2.0\r\n\r\n"] {
            assert!(read(strange).is_err(), "{strange}");
        }
        assert!(read(&"x".repeat(LONGEST_HEAD + 1)).is_err());

        let (address, _lines) = proxy(true, |_| Err(vec!["Digest realm=\"x\"".into()]));
        let error = get(json!({"http.proxy": address})).unwrap_err();
        assert!(error.contains("unknown kind of sign-in"), "{error}");
    }
}
