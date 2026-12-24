//! Which pages open without a question: those of this computer, and those
//! that a rule names. A rule is an address, and `*` stands for any text.
use std::collections::HashSet;
use url::{Host, Url};

/// This one turns the questions off.
pub const ALL: &str = "*";

/// Pages of the web are the only ones with a site.
pub fn page(link: &str) -> Option<Url> {
    Url::parse(link)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
}

/// The browser gets the same address, so nothing can look like another site.
pub fn trusted(url: &Url, rules: &[String]) -> bool {
    if rules.iter().any(|rule| rule == ALL) {
        return true;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let local = match url.host() {
        Some(Host::Domain(name)) => name == "localhost" || name.ends_with(".localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => return false,
    };
    local || rules.iter().any(|rule| matches(url, rule))
}

fn matches(url: &Url, rule: &str) -> bool {
    let rule = rule.trim().replace('\\', "/");
    let (scheme, rest) = match rule.split_once("://") {
        Some((scheme, rest)) if !scheme.contains(['.', '/', ':']) => (Some(scheme), rest),
        _ => (None, rule.as_str()),
    };
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (site, path) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    if site.is_empty() || scheme.is_some_and(|scheme| !part(url.scheme(), scheme, false)) {
        return false;
    }
    let host = url.host_str().unwrap_or_default();
    let port = url.port().map(|port| format!(":{port}"));
    let here = format!("{host}{}", port.unwrap_or_default());
    let site = site_name(site);
    // The browser leaves out the usual port.
    let usual = match url.scheme() {
        "https" => ":443",
        _ => ":80",
    };
    let site = site.strip_suffix(usual).unwrap_or(&site);
    if !part(&here, site, true) {
        return false;
    }
    let [mut path, mut wanted] = [url.path().to_owned(), resolved(path)].map(|path| plain(&path));
    // Names on GitHub are the same in capital and small letters.
    if host == "github.com" {
        path = path.to_lowercase();
        wanted = wanted.to_lowercase();
    }
    wanted.is_empty() || part(&path, &wanted, false)
}

/// A name with other letters as the browser writes it.
fn site_name(site: &str) -> String {
    if site.starts_with('[') {
        return site.to_lowercase();
    }
    let (host, port) = match site.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (site, None),
    };
    let label = |label: &str| {
        let plain = label.contains('*') || label.bytes().all(|b| b.is_ascii_alphanumeric());
        let written = (!plain).then(|| Url::parse(&format!("http://{label}.invalid/")).ok());
        let host = written
            .flatten()
            .and_then(|url| url.host_str().map(str::to_owned));
        let host = host.and_then(|host| host.strip_suffix(".invalid").map(str::to_owned));
        host.unwrap_or_else(|| label.to_lowercase())
    };
    let host = host.split('.').map(label).collect::<Vec<_>>().join(".");
    match port {
        Some(port) => format!("{host}:{port}"),
        None => host,
    }
}

/// The path of a rule without `..` in it.
fn resolved(path: &str) -> String {
    let url = Url::parse("http://site.invalid").and_then(|url| url.join(path));
    url.map_or_else(|_| path.to_owned(), |url| url.path().to_owned())
}

/// A path without slashes at its end, with letters that need no escape as they are.
fn plain(path: &str) -> String {
    let path = path.trim_end_matches('/');
    let mut text = String::with_capacity(path.len());
    let mut rest = path;
    while let Some(at) = rest.find('%') {
        text.push_str(&rest[..at]);
        let code = rest.get(at + 1..at + 3);
        let code = code.filter(|code| code.bytes().all(|b| b.is_ascii_hexdigit()));
        let Some(code) = code else {
            text.push('%');
            rest = &rest[at + 1..];
            continue;
        };
        match u8::from_str_radix(code, 16) {
            Ok(b) if b.is_ascii_alphanumeric() || b"._~-".contains(&b) => text.push(b.into()),
            _ => text.push_str(&format!("%{}", code.to_uppercase())),
        }
        rest = &rest[at + 3..];
    }
    text + rest
}

/// Whether a rule covers a scheme, a site or a path. Without `*` it also
/// covers all that is below a path. `*.` before a site covers the site itself,
/// and `:*` after it covers all ports. This is how VS Code compares them.
fn part(text: &str, rule: &str, is_site: bool) -> bool {
    if text == rule {
        return true;
    }
    if !rule.contains('*') {
        let rest = text.strip_prefix(rule);
        return !is_site && rest.is_some_and(|rest| rest.starts_with('/'));
    }
    let text: Vec<char> = text.chars().collect();
    let rule: Vec<char> = rule.chars().collect();
    let mut seen = HashSet::from([(0, 0)]);
    let mut open = vec![(0, 0)];
    while let Some((at, star)) = open.pop() {
        let ports = is_site && rule.get(star) == Some(&':') && rule.get(star + 1) == Some(&'*');
        let mut go = |to: (usize, usize)| {
            if to.0 <= text.len() && seen.insert(to) {
                open.push(to);
            }
        };
        let Some(&ch) = text.get(at) else {
            if star == rule.len() || (ports && star + 2 == rule.len()) {
                return true;
            }
            // A star can stand for nothing.
            if rule.get(star) == Some(&'*') {
                go((at, star + 1));
            }
            continue;
        };
        let Some(&wanted) = rule.get(star) else {
            if ch == '/' && !is_site {
                return true;
            }
            continue;
        };
        if ch == wanted {
            go((at + 1, star + 1));
        }
        if wanted == '*' {
            if rule.get(star + 1) == Some(&'.') && (at == 0 || text[at - 1] == '.') {
                go((at, star + 2));
            }
            go((at, star + 1));
            // A site has no more than its name before the port.
            if !(is_site && ch == ':') {
                go((at + 1, star));
            }
        }
        if ports {
            let mut end = at;
            if ch == ':' {
                end += 1;
                while text.get(end).is_some_and(char::is_ascii_digit) {
                    end += 1;
                }
            }
            go((end, star + 2));
        }
    }
    false
}

/// What the list after a question offers for a site: a text and its rule.
pub fn offers(url: &Url) -> Vec<(String, String)> {
    let host = url.host_str().unwrap_or_default();
    let port = url.port().map(|port| format!(":{port}"));
    let site = format!(
        "{}://{host}{}",
        url.scheme(),
        port.as_deref().unwrap_or_default()
    );
    let mut offers = vec![(format!("Trust {site}"), site)];
    match url.host() {
        Some(Host::Domain(_)) => {
            let labels: Vec<_> = host.split('.').collect();
            let above = labels[labels.len().saturating_sub(2)..].join(".");
            offers.push((
                format!("Trust {above} and all its subdomains"),
                format!("*.{above}{}", port.unwrap_or_default()),
            ));
        }
        _ if port.is_some() => {
            offers.push((format!("Trust {host} on all ports"), format!("{host}:*")));
        }
        _ => {}
    }
    let all = "Trust all domains (disables link protection)";
    offers.push((all.into(), ALL.into()));
    offers
}

/// The address below a question. The middle of a long one is left out, but
/// never its site.
pub fn shown(url: &Url) -> String {
    let link = url.as_str();
    let Some(at) = link.find(['?', '#']) else {
        return link.to_owned();
    };
    let (start, tail) = link.split_at(at);
    let tail: Vec<char> = tail.chars().collect();
    let room = 60_usize.saturating_sub(start.chars().count()).max(5);
    if room >= tail.len() {
        return link.to_owned();
    }
    let end: String = tail[tail.len() - room + 1..].iter().collect();
    format!("{start}{}...{end}", tail[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_trusted(link: &str, rules: &[&str]) -> bool {
        let rules: Vec<_> = rules.iter().map(|rule| (*rule).to_owned()).collect();
        trusted(&page(link).unwrap(), &rules)
    }

    #[test]
    fn pages_of_this_computer_need_no_rule() {
        for link in [
            "http://localhost:3000",
            "http://127.0.0.1:3000",
            "http://subdomain.localhost",
            "https://[::1]",
            "http://[::1]:3000",
        ] {
            assert!(is_trusted(link, &[]), "{link}");
        }
        for link in [
            "https://example.com",
            "https://localhost.example.com",
            "https://notlocalhost",
        ] {
            assert!(!is_trusted(link, &[]), "{link}");
        }
    }

    #[test]
    fn a_name_before_the_site_is_never_trusted_by_a_rule() {
        for link in [
            "https://localhost%5C@evil.example/",
            "https://example.com%2F@evil.example/",
            "https://me:word@example.com/",
        ] {
            assert!(!is_trusted(link, &["https://example.com", "*.example.com"]));
            assert!(is_trusted(link, &["*"]), "{link}");
        }
        // The browser reads a backslash as a slash.
        assert!(!is_trusted("https://evil.com\\.localhost", &[]));
        let rule = ["https://*.github.com"];
        assert!(!is_trusted("https://evil.com\\.github.com", &rule));
    }

    #[test]
    fn rules_match_as_in_vs_code() {
        let yes = [
            ("https://example.com", "https://example.com"),
            ("https://example.com/path", "https://example.com"),
            ("https://example.com/path", "https://example.com/"),
            ("https://EXAMPLE.com", "https://example.COM"),
            ("https://api.github.com", "https://*.github.com"),
            ("https://github.com", "https://*.github.com"),
            ("https://sub.api.github.com", "https://*.github.com"),
            ("http://example.com", "example.com"),
            ("https://a.example.com", "*.example.com"),
            ("https://example.com/api/v1", "https://example.com/api/*"),
            ("https://example.com/foo", "https://example.com/foo"),
            ("https://example.com/foo/bar", "https://example.com/foo"),
            ("https://example.com/foo?x=1#y", "https://example.com/foo/"),
            ("https://example.com:8080", "https://example.com:8080"),
            ("https://example.com:443", "https://example.com:443"),
            ("https://example.com:8080", "https://example.com:*"),
            ("https://example.com", "https://example.com:*"),
            ("https://a.example.com:9", "https://*.example.com:*"),
            ("http://192.168.0.7", "http://192.168.0.*"),
            (
                "https://github.com/Some/Repo",
                "https://github.com/some/repo",
            ),
            (
                "https://bücher.example.test/page",
                "https://xn--bcher-kva.example.test",
            ),
            (
                "https://xn--bcher-kva.example.test",
                "https://bücher.example.test",
            ),
            ("https://example.com/%7Euser", "https://example.com/~user"),
        ];
        for (link, rule) in yes {
            assert!(is_trusted(link, &[rule]), "{link} {rule}");
        }
        let no = [
            ("http://example.com", "https://example.com"),
            ("https://www.example.com", "https://example.com"),
            ("https://notgithub.com", "https://*.github.com"),
            ("https://github.com.evil.test", "https://*.github.com"),
            ("https://evil.test/a.github.com", "https://*.github.com"),
            ("https://example.com/api", "https://example.com/api/*"),
            ("https://example.com/foobar", "https://example.com/foo"),
            ("https://example.com/bar", "https://example.com/foo"),
            ("https://example.com/foo/../bar", "https://example.com/foo"),
            ("https://example.com:8080", "https://example.com"),
            ("https://example.com", "https://example.com:8080"),
            ("https://example.com.evil.test:80", "https://example.com:*"),
            ("https://example.com", ""),
            ("https://example.com", "https://"),
            ("https://example.com/Some", "https://example.com/some"),
        ];
        for (link, rule) in no {
            assert!(!is_trusted(link, &[rule]), "{link} {rule}");
        }
    }

    #[test]
    fn a_question_offers_rules_that_cover_the_page() {
        let rules = |link: &str| offers(&page(link).unwrap());
        let site = rules("https://docs.example.com:8080/guide");
        let texts: Vec<_> = site.iter().map(|offer| offer.0.as_str()).collect();
        let all = "Trust all domains (disables link protection)";
        let expected = [
            "Trust https://docs.example.com:8080",
            "Trust example.com and all its subdomains",
            all,
        ];
        assert_eq!(texts, expected);
        for link in [
            "https://docs.example.com:8080/guide",
            "http://192.168.0.7:80/",
            "http://192.168.0.7:81/",
            "https://intranet/",
        ] {
            for (text, rule) in rules(link) {
                assert!(is_trusted(link, &[&rule]), "{link} {text} {rule}");
            }
        }
        let ip = rules("http://192.168.0.7:81/");
        let ports = ("Trust 192.168.0.7 on all ports", "192.168.0.7:*");
        assert_eq!((ip[1].0.as_str(), ip[1].1.as_str()), ports);
        assert_eq!(rules("http://192.168.0.7/").len(), 2);
    }

    #[test]
    fn a_long_address_keeps_its_site_and_its_end() {
        let shown = |link: &str| super::shown(&page(link).unwrap());
        assert_eq!(shown("https://a.test/b?c=d"), "https://a.test/b?c=d");
        let long = format!("https://a.test/b?token={}end", "x".repeat(80));
        let text = shown(&long);
        assert!(text.starts_with("https://a.test/b?...xx") && text.ends_with("xend"));
        assert_eq!(text.chars().count(), 63);
        let path = format!("https://a.test/{}?q=12345678", "p".repeat(90));
        assert!(shown(&path).ends_with("p?...5678"), "{}", shown(&path));
    }
}
