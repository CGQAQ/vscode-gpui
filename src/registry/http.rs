//! Registry requests use HTTPS, explicit redirect checks and bounded readers.
//! Called only by background tasks. A shared connection pool keeps typing cheap.
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::{ErrorKind, Read},
    sync::OnceLock,
    time::Duration,
};
use ureq::{Body, Error, http::Response};
use url::Url;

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

fn client() -> &'static ureq::Agent {
    static CLIENT: OnceLock<ureq::Agent> = OnceLock::new();
    CLIENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .user_agent(concat!("Code-GPUI/", env!("CARGO_PKG_VERSION")))
            .https_only(true)
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_per_read(Some(Duration::from_secs(20)))
            .timeout_global(Some(Duration::from_secs(180)))
            .build()
            .into()
    })
}

pub(super) fn get(url: &str, max: u64) -> Result<Option<impl Read>> {
    get_with(url, max, |url| client().get(url.as_str()).call())
}

fn get_with(
    url: &str,
    max: u64,
    mut send: impl FnMut(&Url) -> Result<Response<Body>, Error>,
) -> Result<Option<impl Read>> {
    let mut url = Url::parse(url).context("Invalid Open VSX URL")?;
    let mut retried = false;
    for _ in 0..=4 {
        ensure!(allowed(&url), "Unexpected Open VSX download origin");
        // A peer can drop a pooled connection just before a GET. Retry once
        // across the entire redirect chain, only before receiving a response.
        let response = match send(&url) {
            Err(Error::Io(e))
                if !retried
                    && matches!(
                        e.kind(),
                        ErrorKind::UnexpectedEof
                            | ErrorKind::ConnectionReset
                            | ErrorKind::BrokenPipe
                    ) =>
            {
                retried = true;
                send(&url)
            }
            result => result,
        }
        .context("Could not reach Open VSX")?;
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
        let mut body = get_with(SEARCH, 16, |url| {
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
            get_with(SEARCH, 16, |_| {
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
    fn never_retries_tls_errors_rate_limits_or_partial_bodies() -> Result<()> {
        let mut calls = 0;
        assert!(
            get_with(SEARCH, 16, |_| {
                calls += 1;
                Err(Error::Tls("invalid certificate"))
            })
            .is_err()
        );
        assert_eq!(calls, 1);
        assert!(
            get_with(SEARCH, 16, |_| {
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
        let mut body = get_with(SEARCH, 16, |_| {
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
