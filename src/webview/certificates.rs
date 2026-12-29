//! What people read about the certificate of a site. WebKit gives its bytes and
//! says that it is bad, but neither whose it is nor what is wrong with it.
use super::{Certificate, plain};
use std::net::IpAddr;

/// One value after another, each with its kind before it.
struct Reader<'a>(&'a [u8]);

const SEQUENCE: u8 = 0x30;
const NAMES: u8 = 0xa3;

impl<'a> Reader<'a> {
    fn next(&mut self) -> Option<(u8, &'a [u8])> {
        let (&kind, rest) = self.0.split_first()?;
        let (&first, rest) = rest.split_first()?;
        let (size, rest) = match first {
            0..=0x7f => (usize::from(first), rest),
            // More than four bytes would be more than any certificate has.
            0x81..=0x84 => {
                let (bytes, rest) = rest.split_at_checked(usize::from(first & 0x7f))?;
                let size = bytes.iter().fold(0, |size, b| size << 8 | usize::from(*b));
                (size, rest)
            }
            _ => return None,
        };
        let (value, rest) = rest.split_at_checked(size)?;
        self.0 = rest;
        Some((kind, value))
    }

    fn sequence(&mut self) -> Option<Reader<'a>> {
        let (kind, value) = self.next()?;
        (kind == SEQUENCE).then_some(Reader(value))
    }
}

fn text(kind: u8, value: &[u8]) -> String {
    // Only one of the old kinds has two bytes for each letter.
    let text = match kind {
        0x1e => {
            let letters = value.as_chunks::<2>().0.iter();
            char::decode_utf16(letters.map(|letter| u16::from_be_bytes(*letter)))
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect()
        }
        _ => String::from_utf8_lossy(value).into_owned(),
    };
    plain(&text)
}

/// The name of a site or company, or the first thing that is known of it.
fn name(names: &[u8]) -> Option<String> {
    // Common name, organization, unit.
    const WANTED: [&[u8]; 3] = [&[0x55, 4, 3], &[0x55, 4, 10], &[0x55, 4, 11]];
    let mut found = [const { None }; WANTED.len()];
    let mut parts = Reader(names);
    while let Some((_, part)) = parts.next() {
        let mut pairs = Reader(part);
        while let Some(mut pair) = pairs.sequence() {
            let (_, id) = pair.next()?;
            let (kind, value) = pair.next()?;
            if let Some(at) = WANTED.iter().position(|wanted| *wanted == id) {
                found[at].get_or_insert_with(|| text(kind, value));
            }
        }
    }
    found.into_iter().flatten().next()
}

/// Seconds since 1970.
fn time(kind: u8, value: &[u8]) -> Option<i64> {
    let digits = value.strip_suffix(b"Z")?;
    let digits = std::str::from_utf8(digits).ok()?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Two digits of a year are for 1950 to 2049.
    let full = match kind {
        0x17 if digits.len() == 12 => {
            let century = if digits < "50" { "20" } else { "19" };
            format!("{century}{digits}")
        }
        0x18 if digits.len() == 14 => digits.to_owned(),
        _ => return None,
    };
    let time = jiff::civil::DateTime::strptime("%Y%m%d%H%M%S", full).ok()?;
    let time = time.to_zoned(jiff::tz::TimeZone::UTC).ok()?;
    Some(time.timestamp().as_second())
}

struct Facts {
    subject: String,
    issuer: String,
    from: i64,
    until: i64,
    /// It says itself that it is good.
    own: bool,
    sites: Vec<String>,
    addresses: Vec<Vec<u8>>,
}

fn facts(bytes: &[u8]) -> Option<Facts> {
    let mut body = Reader(bytes).sequence()?.sequence()?;
    // The version comes before the number, but the first one says nothing.
    if body.next()?.0 == 0xa0 {
        body.next()?;
    }
    body.sequence()?;
    let issuer = body.sequence()?.0;
    let mut days = body.sequence()?;
    let (from, until) = (days.next()?, days.next()?);
    let subject = body.sequence()?.0;
    let mut facts = Facts {
        subject: name(subject).unwrap_or_default(),
        issuer: name(issuer).unwrap_or_default(),
        from: time(from.0, from.1)?,
        until: time(until.0, until.1)?,
        own: issuer == subject,
        sites: vec![],
        addresses: vec![],
    };
    while let Some((kind, value)) = body.next() {
        if kind != NAMES {
            continue;
        }
        let mut more = Reader(value).sequence()?;
        while let Some(mut item) = more.sequence() {
            let (_, id) = item.next()?;
            let mut value = item.next()?;
            if value.0 == 1 {
                value = item.next()?;
            }
            // The other names of the subject.
            if id != [0x55, 0x1d, 0x11] {
                continue;
            }
            let mut names = Reader(value.1).sequence()?;
            while let Some((kind, name)) = names.next() {
                match kind {
                    0x82 => (facts.sites).push(String::from_utf8_lossy(name).into_owned()),
                    0x87 => facts.addresses.push(name.to_vec()),
                    _ => {}
                }
            }
        }
    }
    Some(facts)
}

impl Facts {
    fn are_for(&self, host: &str) -> bool {
        let address = host.trim_start_matches('[').trim_end_matches(']');
        if let Ok(address) = address.parse::<IpAddr>() {
            let wanted = match address {
                IpAddr::V4(address) => address.octets().to_vec(),
                IpAddr::V6(address) => address.octets().to_vec(),
            };
            return self.addresses.contains(&wanted);
        }
        self.sites.iter().any(|site| match site.strip_prefix("*.") {
            // A star is for one part of the name.
            Some(site) => (host.split_once('.'))
                .is_some_and(|(first, rest)| !first.is_empty() && rest.eq_ignore_ascii_case(site)),
            None => site.eq_ignore_ascii_case(host),
        })
    }

    /// What Chromium calls the worst thing about it.
    fn error(&self, host: &str, now: i64) -> &'static str {
        if self.own {
            "ERR_CERT_AUTHORITY_INVALID"
        } else if !self.are_for(host) {
            "ERR_CERT_COMMON_NAME_INVALID"
        } else if !(self.from..=self.until).contains(&now) {
            "ERR_CERT_DATE_INVALID"
        } else {
            "ERR_CERT_AUTHORITY_INVALID"
        }
    }
}

/// The certificate of a host, as if it were bad.
pub(in crate::webview) fn read(host: &str, bytes: &[u8], now: i64) -> Certificate {
    use sha2::{Digest, Sha256};
    let facts = facts(bytes);
    let error = match &facts {
        Some(facts) => facts.error(host, now),
        None => "ERR_CERT_INVALID",
    };
    let parts = Sha256::digest(bytes);
    let parts: Vec<_> = parts.iter().map(|byte| format!("{byte:02X}")).collect();
    let mut certificate = Certificate {
        host: host.to_owned(),
        fingerprint: parts.join(":"),
        error: error.to_owned(),
        ..Certificate::default()
    };
    if let Some(facts) = facts {
        certificate.issuer = facts.issuer;
        certificate.subject = facts.subject;
        certificate.from = facts.from;
        certificate.until = facts.until;
    }
    certificate
}

/// The names that Chromium has for what macOS calls by a number. The second one
/// comes from the system, if a connection could not be made.
pub(super) fn code(number: isize, system: Option<i64>) -> &'static str {
    match number {
        -1000 => "ERR_INVALID_URL",
        -1001 => "ERR_CONNECTION_TIMED_OUT",
        -1002 => "ERR_UNKNOWN_URL_SCHEME",
        -1003 | -1006 => "ERR_NAME_NOT_RESOLVED",
        -1004 => match system {
            Some(61) => "ERR_CONNECTION_REFUSED",
            Some(50 | 51 | 64 | 65) => "ERR_ADDRESS_UNREACHABLE",
            Some(60) => "ERR_CONNECTION_TIMED_OUT",
            _ => "ERR_CONNECTION_FAILED",
        },
        -1005 => match system {
            Some(54) => "ERR_CONNECTION_RESET",
            _ => "ERR_CONNECTION_CLOSED",
        },
        -1007 => "ERR_TOO_MANY_REDIRECTS",
        -1009 | -1020 | -2000 => "ERR_INTERNET_DISCONNECTED",
        -1011 | -1017 => "ERR_INVALID_HTTP_RESPONSE",
        -1014 => "ERR_EMPTY_RESPONSE",
        -1015 | -1016 => "ERR_CONTENT_DECODING_FAILED",
        -1100 | -1101 => "ERR_FILE_NOT_FOUND",
        -1102 => "ERR_ACCESS_DENIED",
        -1200 | -1022 => "ERR_SSL_PROTOCOL_ERROR",
        -1205 | -1206 => "ERR_BAD_SSL_CLIENT_AUTH_CERT",
        _ => "ERR_FAILED",
    }
}

/// Whether macOS turned a certificate down.
pub(super) fn is_certificate(number: isize) -> bool {
    (-1204..=-1201).contains(&number)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    /// For dev.test, *.dev.test, 127.0.0.1 and ::1, signed by itself.
    const OWN: &str = "MIIB2TCCAYCgAwIBAgIUU/kOKIpF6PWMOBg0owwbR8sWaF4wCgYIKoZIzj0EAwIwJTEQMA4GA1UECgwHRXhhbXBsZTERMA8GA1UEAwwIZGV2LnRlc3QwHhcNMjYxMjI4MTI1NzE5WhcNMzYxMjI1MTI1NzE5WjAlMRAwDgYDVQQKDAdFeGFtcGxlMREwDwYDVQQDDAhkZXYudGVzdDBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABOXt0GgNHshFWleq/y/NFvv8eAsIbmq/l7owH6s4W19lbBsqgW/eBaZIUH438Pk8IUSRumErdwym6gMZb2JU7jGjgY0wgYowHQYDVR0OBBYEFKg5DkcGJFYqWXpW4rImU5XCs8g8MB8GA1UdIwQYMBaAFKg5DkcGJFYqWXpW4rImU5XCs8g8MA8GA1UdEwEB/wQFMAMBAf8wNwYDVR0RBDAwLoIIZGV2LnRlc3SCCiouZGV2LnRlc3SHBH8AAAGHEAAAAAAAAAAAAAAAAAAAAAEwCgYIKoZIzj0EAwIDRwAwRAIgKK0OJI+QcmitnhT4+kmbiHQ5bnEQNsLDUnzD/3hXmQUCIEodzNqC0IhIX7tHbLrGfMc6wTDPMe037BMoywuZzOVo";

    #[test]
    fn a_certificate_says_whose_it_is_and_how_long_it_lasts() {
        let bytes = STANDARD.decode(OWN).unwrap();
        let found = read("dev.test", &bytes, 1_800_000_000);
        assert_eq!((&*found.subject, &*found.issuer), ("dev.test", "dev.test"));
        assert_eq!((found.from, found.until), (1_798_462_639, 2_113_822_639));
        assert_eq!(
            found.fingerprint,
            "48:B0:6D:2C:74:AC:0E:D6:E3:46:61:52:CE:F5:7A:73:\
             B6:DA:16:84:C0:32:1E:55:D1:BD:0E:72:DA:53:B2:9E"
        );
        assert_eq!(found.error, "ERR_CERT_AUTHORITY_INVALID");
        // Bytes that are cut off never lead beyond their end.
        for end in 0..bytes.len() {
            let found = read("dev.test", &bytes[..end], 0);
            assert_eq!(found.error, "ERR_CERT_INVALID", "{end}");
        }
    }

    #[test]
    fn the_error_is_what_is_wrong() {
        let bytes = STANDARD.decode(OWN).unwrap();
        let mut facts = facts(&bytes).unwrap();
        for (host, good) in [
            ("dev.test", true),
            ("DEV.test", true),
            ("a.dev.test", true),
            ("a.b.dev.test", false),
            (".dev.test", false),
            ("other.test", false),
            ("127.0.0.1", true),
            ("127.0.0.2", false),
            ("[::1]", true),
            ("[::2]", false),
        ] {
            assert_eq!(facts.are_for(host), good, "{host}");
        }
        facts.own = false;
        let during = facts.from + 1;
        assert_eq!(
            facts.error("dev.test", during),
            "ERR_CERT_AUTHORITY_INVALID"
        );
        assert_eq!(facts.error("dev.test", 0), "ERR_CERT_DATE_INVALID");
        assert_eq!(facts.error("a.test", 0), "ERR_CERT_COMMON_NAME_INVALID");
    }

    #[test]
    fn times_and_names_come_in_old_and_new_forms() {
        assert_eq!(time(0x17, b"700101000001Z"), Some(1));
        assert_eq!(time(0x17, b"491231235959Z"), Some(2_524_607_999));
        assert_eq!(time(0x18, b"20500101000000Z"), Some(2_524_608_000));
        for (kind, wrong) in [(0x17, "7001010000Z"), (0x18, "20501301000000Z"), (4, "")] {
            assert_eq!(time(kind, wrong.as_bytes()), None, "{wrong}");
        }
        assert_eq!(text(0x1e, &[0, b'a', 0x20, 0x2e, 0x26, 0x3a]), "a\u{263a}");
        assert_eq!(text(0x0c, "é\n".as_bytes()), "é");
    }

    #[test]
    fn numbers_of_macos_have_the_names_of_chromium() {
        assert_eq!(code(-1004, Some(61)), "ERR_CONNECTION_REFUSED");
        assert_eq!(code(-1004, None), "ERR_CONNECTION_FAILED");
        assert_eq!(code(-1003, None), "ERR_NAME_NOT_RESOLVED");
        assert_eq!(code(5, None), "ERR_FAILED");
        assert!(is_certificate(-1202) && !is_certificate(-1200));
    }
}
