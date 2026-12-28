//! Registry requests use HTTPS, explicit redirect checks and bounded readers.
//! Called only by background tasks. A shared connection pool keeps typing cheap.
use crate::{installed::policy, proxies};
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::{ErrorKind, Read},
    sync::OnceLock,
    time::Duration,
};
use ureq::{Body, Error, http::Response};
use url::Url;

const FIRST: Duration = Duration::from_secs(10);
const WHOLE: Duration = Duration::from_secs(180);

fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && matches!(
            url.host_str(),
            Some("open-vsx.org" | "openvsx.eclipsecontent.org")
        )
}

fn new_client() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .user_agent(concat!("Code-GPUI/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .http_status_as_error(false)
        .max_redirects(0);
    proxies::client(config.build())
}

/// How long a request may take: for a connection, for each part of the
/// answer, and as a whole. A new connection often helps, so the first one has
/// less time. The user can wait for ever.
fn times(wanted: Option<Duration>, attempt: u8) -> [Option<Duration>; 3] {
    let connect = match attempt {
        0 => Some(wanted.map_or(FIRST, |time| time.min(FIRST))),
        _ => wanted,
    };
    [
        connect,
        wanted,
        wanted.map(|time| WHOLE.max(time.saturating_mul(3))),
    ]
}

fn ask(client: &ureq::Agent, url: &Url, attempt: u8) -> Result<Response<Body>, Error> {
    let policy = policy::current();
    let [connect, read, whole] = times(policy.timeout, attempt);
    proxies::send(url, &policy.proxies, |proxy, tls| {
        let request = client.get(url.as_str()).config();
        let request = (request.proxy(proxy).tls_config(tls))
            .timeout_connect(connect)
            .timeout_per_read(read)
            .timeout_global(whole);
        request.build().call()
    })
}

fn dropped(error: &Error) -> bool {
    matches!(error, Error::Io(e) if matches!(e.kind(),
        ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset | ErrorKind::BrokenPipe))
}

#[cfg(feature = "smoke")]
type Mock = Box<dyn Fn(&Url) -> Vec<u8> + Send + Sync>;
#[cfg(feature = "smoke")]
static MOCK: OnceLock<Mock> = OnceLock::new();

#[cfg(feature = "smoke")]
pub(crate) fn mock_requests(mock: impl Fn(&Url) -> Vec<u8> + Send + Sync + 'static) {
    assert!(
        std::env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == "--smoke-test")
    );
    assert!(MOCK.set(Box::new(mock)).is_ok());
}

pub(super) fn get(url: &str, max: u64) -> Result<Option<impl Read>> {
    static CLIENT: OnceLock<ureq::Agent> = OnceLock::new();
    get_with(url, max, |url, attempt| {
        #[cfg(feature = "smoke")]
        if let Some(mock) = MOCK.get() {
            return Ok(Response::new(Body::builder().data(mock(url))));
        }
        if attempt == 0 {
            return ask(CLIENT.get_or_init(new_client), url, attempt);
        }
        // Do not pick another stale socket from the same pool. Back off
        // briefly after two consecutive failures on this background thread.
        if attempt == 2 {
            std::thread::sleep(Duration::from_millis(300));
        }
        ask(&new_client(), url, attempt)
    })
}

fn get_with(
    url: &str,
    max: u64,
    mut send: impl FnMut(&Url, u8) -> Result<Response<Body>, Error>,
) -> Result<Option<impl Read>> {
    let mut url = Url::parse(url).context("Invalid Open VSX URL")?;
    let mut retried = false;
    for _ in 0..=4 {
        ensure!(allowed(&url), "Unexpected Open VSX download origin");
        // Only one hop may recover, and only before receiving headers.
        // Retry connection setup once. A dropped replacement socket gets
        // one final attempt, but a second timeout never extends the wait.
        let mut response = send(&url, 0);
        if !retried
            && response
                .as_ref()
                .is_err_and(|e| dropped(e) || matches!(e, Error::Timeout(ureq::Timeout::Connect)))
        {
            retried = true;
            response = send(&url, 1);
            if response.as_ref().is_err_and(dropped) {
                response = send(&url, 2);
            }
        }
        let response = response.context("Could not reach Open VSX")?;
        match response.status().as_u16() {
            200 => {
                if let Some(size) = response.headers().get("content-length") {
                    ensure!(
                        size.to_str()?.parse::<u64>()? <= max,
                        "Open VSX response exceeds the size limit"
                    );
                }
                return Ok(Some(response.into_body().into_reader().take(max + 1)));
            }
            301 | 302 | 303 | 307 | 308 => {
                let location = response
                    .headers()
                    .get("location")
                    .context("Open VSX redirect has no destination")?;
                url = url.join(location.to_str()?)?;
            }
            404 => return Ok(None),
            429 => bail!("Open VSX rate limit reached. Please try again later."),
            code => bail!("Open VSX returned HTTP {code}"),
        }
    }
    bail!("Too many Open VSX redirects")
}

pub(super) fn bytes(url: &str, max: u64) -> Result<Option<Vec<u8>>> {
    let Some(mut body) = get(url, max)? else {
        return Ok(None);
    };
    let mut bytes = vec![];
    body.read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= max,
        "Open VSX response exceeds the size limit"
    );
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = "https://open-vsx.org/api/-/search?query=clangd";

    #[test]
    fn retries_a_dropped_get_once_across_redirects() -> Result<()> {
        let mut calls = 0;
        let mut body = get_with(SEARCH, 16, |url, _| {
            calls += 1;
            assert_eq!(url.as_str(), SEARCH);
            if calls == 1 {
                Err(Error::Io(ErrorKind::UnexpectedEof.into()))
            } else {
                Ok(Response::new(Body::builder().data("items")))
            }
        })?
        .unwrap();
        let mut text = String::new();
        body.read_to_string(&mut text)?;
        drop(body);
        assert_eq!(text, "items");
        assert_eq!(calls, 2);

        let mut attempts = 0;
        assert!(
            get_with(SEARCH, 16, |_, _| {
                attempts += 1;
                match attempts {
                    1 => Err(Error::Io(ErrorKind::ConnectionReset.into())),
                    2 => Ok(Response::builder()
                        .status(302)
                        .header("Location", "/api/next")
                        .body(Body::builder().data(""))?),
                    _ => Err(Error::Io(ErrorKind::BrokenPipe.into())),
                }
            })
            .is_err()
        );
        assert_eq!(attempts, 3);
        Ok(())
    }

    #[test]
    fn uses_fresh_connections_for_interrupted_setup_and_caps_repeated_drops() -> Result<()> {
        for (failure, expected) in [
            (ureq::Timeout::Connect, 2),
            (ureq::Timeout::PerRead, 1),
            (ureq::Timeout::Global, 1),
        ] {
            let mut calls = 0;
            assert!(
                get_with(SEARCH, 16, |_, attempt| {
                    assert_eq!(attempt, calls);
                    calls += 1;
                    Err(Error::Timeout(failure))
                })
                .is_err()
            );
            assert_eq!(calls, expected);
        }
        for recovered in [false, true] {
            let mut calls = 0;
            let response = get_with(SEARCH, 16, |url, attempt| {
                assert_eq!(url.as_str(), SEARCH);
                assert_eq!(attempt, calls);
                calls += 1;
                if recovered && attempt == 2 {
                    Ok(Response::new(Body::builder().data("items")))
                } else {
                    Err(Error::Io(ErrorKind::UnexpectedEof.into()))
                }
            });
            assert_eq!(response.is_ok(), recovered);
            drop(response);
            assert_eq!(calls, 3);
        }
        Ok(())
    }

    #[test]
    fn never_retries_tls_errors_rate_limits_or_partial_bodies() -> Result<()> {
        let mut calls = 0;
        assert!(
            get_with(SEARCH, 16, |_, _| {
                calls += 1;
                Err(Error::Tls("invalid certificate"))
            })
            .is_err()
        );
        assert_eq!(calls, 1);
        assert!(
            get_with(SEARCH, 16, |_, _| {
                calls += 1;
                Ok(Response::builder()
                    .status(429)
                    .body(Body::builder().data(""))?)
            })
            .is_err()
        );
        assert_eq!(calls, 2);

        struct Dropped;
        impl Read for Dropped {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(ErrorKind::UnexpectedEof.into())
            }
        }
        let mut body = get_with(SEARCH, 16, |_, _| {
            calls += 1;
            Ok(Response::new(
                Body::builder().reader((&b"abc"[..]).chain(Dropped)),
            ))
        })?
        .unwrap();
        let mut bytes = vec![];
        assert!(body.read_to_end(&mut bytes).is_err());
        drop(body);
        assert_eq!(bytes, b"abc");
        assert_eq!(calls, 3);
        Ok(())
    }

    #[test]
    fn the_user_decides_how_long_a_request_may_take() {
        let seconds = |time| Some(Duration::from_secs(time));
        let minute = seconds(60);
        assert_eq!(times(minute, 0), [seconds(10), minute, seconds(180)]);
        assert_eq!(times(minute, 1), [minute, minute, seconds(180)]);
        assert_eq!(times(seconds(2), 0), [seconds(2), seconds(2), seconds(180)]);
        assert_eq!(times(seconds(300), 1)[2], seconds(900));
        assert_eq!(times(None, 0), [seconds(10), None, None]);
        assert_eq!(times(None, 1), [None; 3]);
    }

    #[test]
    fn validates_origin_on_every_hop() {
        for (url, ok) in [
            ("https://open-vsx.org/api/-/search", true),
            ("https://openvsx.eclipsecontent.org/file", true),
            ("https://user@open-vsx.org/api", false),
            ("https://open-vsx.org:445/api", false),
            ("http://open-vsx.org/file", false),
            ("https://open-vsx.org.example.org/", false),
            ("file:///etc/hosts", false),
        ] {
            assert_eq!(super::allowed(&url.parse().unwrap()), ok, "{url}");
        }
    }
}
