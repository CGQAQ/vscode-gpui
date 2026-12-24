//! What someone types into the address bar: an address, or words to search.
//! The rules are those of VS Code, which are close to the ones of Chromium.
use regex::Regex;
use std::sync::LazyLock;
use url::{Url, form_urlencoded::byte_serialize};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Empty,
    Address,
    Words,
    /// Perhaps an address of a network at work. A search comes first.
    Either,
}

const SCHEMES: [&str; 11] = [
    "file",
    "ftp",
    "ftps",
    "about",
    "data",
    "view-source",
    "mailto",
    "chrome",
    "edge",
    "vscode",
    "vscode-insiders",
];

fn rule(text: &str) -> Regex {
    Regex::new(text).expect("a fixed pattern")
}

static SCHEME: LazyLock<Regex> = LazyLock::new(|| rule(r"^([a-zA-Z][a-zA-Z0-9+\-.]*):"));
static NO_SCRIPT: LazyLock<Regex> = LazyLock::new(|| rule(r#"^(?i:javascript):[^;=()."]*$"#));
static LOGIN: LazyLock<Regex> = LazyLock::new(|| rule(r"^[^\s:@/?#]+:[^\s@/?#]+@"));

fn is_port(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The parts of `user@host:port/path`. The port stays out of the host.
struct Parts<'a> {
    user: Option<&'a str>,
    host: &'a str,
    has_port: bool,
    path: &'a str,
}

fn parts(text: &str) -> Parts<'_> {
    let at = text.find(['/', '?', '#']).unwrap_or(text.len());
    let (authority, path) = text.split_at(at);
    let (user, place) = match authority.rsplit_once('@') {
        Some((user, place)) => (Some(user), place),
        None => (None, authority),
    };
    // The colons of a bare IPv6 address are not in front of a port.
    let cut = place
        .rsplit_once(':')
        .filter(|(host, port)| is_port(port) && (!place.starts_with('[') || host.ends_with(']')));
    Parts {
        user,
        host: cut.map_or(place, |(host, _)| host),
        has_port: cut.is_some(),
        path,
    }
}

/// The host as a page would name it.
fn canonical(host: &str) -> Option<String> {
    if !host.starts_with('[') && host.is_ascii() {
        return Some(host.to_owned());
    }
    let url = Url::parse(&format!("http://{host}")).ok()?;
    url.host_str().map(str::to_owned)
}

fn has_known_end(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    let Some((_, last)) = host.rsplit_once('.') else {
        return false;
    };
    last != "invalid"
        && ((last.len() > 1 && last.bytes().all(|byte| byte.is_ascii_lowercase()))
            || (last.starts_with("xn--") && last.len() > 4))
}

/// Whether four numbers lead somewhere, or nothing if the host is a name.
fn numbers(host: &str) -> Option<bool> {
    let parts: Vec<_> = host.split('.').collect();
    let fits = |part: &&str| is_port(part) && part.len() < 4;
    if parts.len() != 4 || !parts.iter().all(fits) {
        return None;
    }
    let bytes: Result<Vec<u8>, _> = parts.iter().map(|part| part.parse()).collect();
    let bytes = bytes.ok()?;
    Some(bytes[0] != 0 || bytes.iter().all(|byte| *byte == 0))
}

pub(super) fn kind(input: &str) -> Kind {
    let text = input.trim();
    if text.is_empty() {
        return Kind::Empty;
    }
    let login = || match LOGIN.is_match(text) && !text.contains(char::is_whitespace) {
        true => Kind::Address,
        false => Kind::Either,
    };
    let scheme = SCHEME.captures(text).map(|found| found[1].to_owned());
    let mut rest = text;
    let mut web = false;
    if let Some(scheme) = scheme {
        let after = &text[scheme.len() + 1..];
        let scheme = scheme.to_ascii_lowercase();
        web = matches!(&*scheme, "http" | "https");
        if web {
            rest = after.strip_prefix("//").unwrap_or(after);
        } else if scheme == "javascript" {
            return match NO_SCRIPT.is_match(text) {
                true => Kind::Either,
                false => Kind::Address,
            };
        } else if SCHEMES.contains(&&*scheme) {
            return Kind::Address;
        } else {
            // `localhost:3000` has a port, `site:name` is for a search.
            let end = after.find(['/', '?', '#']).unwrap_or(after.len());
            if !is_port(&after[..end]) {
                return login();
            }
        }
    }
    let found = parts(rest);
    if found.host.is_empty() {
        return match found.path.starts_with('/') {
            true => Kind::Address,
            false => Kind::Words,
        };
    }
    let Some(host) = canonical(found.host) else {
        return Kind::Words;
    };
    if host.starts_with('[') && host.ends_with(']') {
        return Kind::Address;
    }
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~%".contains(&byte);
    if !host.bytes().all(plain) {
        return Kind::Words;
    }
    match numbers(&host) {
        Some(true) => return Kind::Address,
        Some(false) => return Kind::Words,
        None => {}
    }
    if !web
        && found
            .user
            .is_some_and(|user| user.contains(char::is_whitespace))
    {
        return Kind::Either;
    }
    if web
        || host.eq_ignore_ascii_case("localhost")
        || found.path.ends_with(['/', '\\'])
        || found.has_port
        || has_known_end(&host)
    {
        return Kind::Address;
    }
    if found.user.is_some() {
        return Kind::Either;
    }
    let parts = [
        found.path.starts_with('/'),
        found.path.contains('?'),
        found.path.contains('#'),
    ];
    match parts.iter().filter(|part| **part).count() > 1 {
        true => Kind::Address,
        false => Kind::Either,
    }
}

/// The address that these words lead to. Most sites go on to HTTPS.
pub(super) fn complete(text: &str) -> String {
    let text = text.trim();
    let named = SCHEME.captures(text).is_some_and(|found| {
        let after = &text[found[0].len()..];
        let end = after.find(['/', '?', '#']).unwrap_or(after.len());
        !is_port(&after[..end])
    });
    if named {
        return text.to_owned();
    }
    format!("http://{}", text.strip_prefix("//").unwrap_or(text))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Engine {
    Bing,
    Google,
    Yahoo,
    DuckDuckGo,
}

impl Engine {
    /// The engine that the setting names, if the bar searches at all.
    pub fn of(setting: &str) -> Option<Self> {
        match setting {
            "none" => None,
            "google" => Some(Self::Google),
            "yahoo" => Some(Self::Yahoo),
            "duckduckgo" => Some(Self::DuckDuckGo),
            _ => Some(Self::Bing),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bing => "Bing",
            Self::Google => "Google",
            Self::Yahoo => "Yahoo!",
            Self::DuckDuckGo => "DuckDuckGo",
        }
    }

    pub fn address(self, words: &str) -> String {
        let start = match self {
            Self::Bing => "https://www.bing.com/search?q=",
            Self::Google => "https://www.google.com/search?q=",
            Self::Yahoo => "https://search.yahoo.com/search?p=",
            Self::DuckDuckGo => "https://duckduckgo.com/?q=",
        };
        let words: Vec<_> = words.split_whitespace().collect();
        let words = words.join(" ");
        start
            .chars()
            .chain(byte_serialize(words.as_bytes()).flat_map(str::chars))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_are(expected: Kind, inputs: &[&str]) {
        for input in inputs {
            assert_eq!(kind(input), expected, "{input}");
        }
    }

    // The same examples as in the tests of VS Code.
    #[test]
    fn addresses_are_told_from_words() {
        all_are(Kind::Empty, &["", "   ", "\t\n"]);
        all_are(
            Kind::Address,
            &[
                "https://example.com",
                "http://example.com/path?q=1",
                "file:///etc/passwd",
                "about:blank",
                "data:text/html,<h1>hi</h1>",
                "view-source:https://example.com",
                "ftp://files.example.com",
                "vscode://settings",
                "HTTP://EXAMPLE.COM",
                "https://münchen.de/pfad?q=wert",
                "example.com",
                "sub.example.com:8080/path",
                "example.com?q=1",
                "foo.bank",
                "foo.zzzznotatld",
                "127.0.0.1",
                "127.0.0.1:8080",
                "192.168.1.1/admin",
                "0.0.0.0",
                "0.0.0.0:8080",
                "[::]",
                "[::]:8080",
                "[::1]",
                "[::1]:8080",
                "[2001:db8::1]/path",
                "[2001:0db8::0001]",
                "localhost",
                "localhost:3000",
                "localhost/foo",
                "localhost?q=1",
                "go/",
                "go/there/",
                "/",
                "/usr/local/bin",
                "//example.com",
                "münchen.de",
                "xn--mnchen-3ya.de",
                "münchen.de:8080/pfad",
                "foo.test",
                "foo.local",
                "foo.example",
                "foo.internal",
                "http://localhost:8888/my file.php",
                "localhost:8888/my file.php",
                "example.com/foo bar",
                "example.com?q=hello world",
                "example.com/a#frag ment",
                "http://user name@example.com",
                "user name@127.0.0.1",
                "user name@[::1]",
                "   example.com",
                "https://example.com   ",
                "\tlocalhost:3000\n",
                "user:pass@example.com",
                "javascript:alert(1)",
            ],
        );
        all_are(
            Kind::Words,
            &[
                "hello world",
                "what is 2+2",
                "  spaced  query  ",
                "a&b?c=d",
                "0.1.2.3",
                "[:::::::]",
                "foo bar/baz",
            ],
        );
        all_are(
            Kind::Either,
            &[
                "user name@example.com",
                "user name@example.com/",
                "user name@localhost",
                "cats",
                "intranet",
                "wiki/page",
                "c#",
                "日本語",
                "unknownscheme:foo",
                "foo.invalid",
                "javascript:hello",
                "me@intranet",
            ],
        );
    }

    #[test]
    fn a_scheme_is_added_where_none_is() {
        for (text, address) in [
            ("localhost:3000", "http://localhost:3000"),
            ("example.com", "http://example.com"),
            (" //example.com/a ", "http://example.com/a"),
            ("[::1]:9999/test", "http://[::1]:9999/test"),
            ("https://example.com", "https://example.com"),
            ("about:blank", "about:blank"),
            ("file:///c:/a.html", "file:///c:/a.html"),
            ("javascript:alert(1)", "javascript:alert(1)"),
        ] {
            assert_eq!(complete(text), address);
        }
    }

    #[test]
    fn a_search_goes_to_the_chosen_engine() {
        let to = |engine, words| Engine::of(engine).unwrap().address(words);
        assert_eq!(
            to("bing", "  spaced  query "),
            "https://www.bing.com/search?q=spaced+query"
        );
        assert_eq!(to("yahoo", "c#"), "https://search.yahoo.com/search?p=c%23");
        assert_eq!(to("google", "2+2"), "https://www.google.com/search?q=2%2B2");
        assert_eq!(
            to("duckduckgo", "日本"),
            "https://duckduckgo.com/?q=%E6%97%A5%E6%9C%AC"
        );
        assert_eq!(to("other", "a/b"), "https://www.bing.com/search?q=a%2Fb");
        assert_eq!(Engine::of("none"), None);
        assert_eq!(Engine::of("google").unwrap().label(), "Google");
    }
}
