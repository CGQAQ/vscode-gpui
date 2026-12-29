//! Pages that a browser saved as one file. WebKit does not know this kind, so it
//! gets a page that has all of its pictures and styles in itself. Nothing in it
//! runs, and nothing comes from the web, as in Chromium.
use anyhow::{Context as _, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    path::Path,
};
use url::Url;

/// The largest file, and the most that a page gets of it.
const MOST_BYTES: usize = 256 * 1024 * 1024;
/// How deep frames, styles and parts are in one another.
const DEEPEST: usize = 6;
/// Only what the page has in itself.
const RULES: &str = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src data: 'unsafe-inline'; \
    script-src 'none'; form-action 'none'\">";

/// Whether a file is such a page, by its name.
pub fn is_saved(path: &Path) -> bool {
    let ending = path.extension().and_then(|ending| ending.to_str());
    ending.is_some_and(|it| {
        ["mht", "mhtml"]
            .iter()
            .any(|kind| it.eq_ignore_ascii_case(kind))
    })
}

/// The text of the page.
pub fn page(path: &Path) -> Result<String> {
    ensure!(
        fs::metadata(path)?.len() <= MOST_BYTES as u64,
        "This page is too large"
    );
    read(&fs::read(path)?)
}

fn read(bytes: &[u8]) -> Result<String> {
    let (head, body) = split(bytes);
    let mut parts = vec![];
    collect(&head, body, 0, &mut parts);
    let start = head.parameter("content-type", "start");
    let start = start.map(|id| id.trim_matches(['<', '>']).to_owned());
    let is_page = |part: &Part| matches!(&*part.kind, "text/html" | "application/xhtml+xml");
    let main = (parts.iter())
        .position(|part| start.is_some() && part.id == start && is_page(part))
        .or_else(|| parts.iter().position(is_page))
        .context("This file has no page")?;
    // Addresses can be relative to that of the page.
    let nowhere = Url::parse("thismessage:/")?;
    let given = [parts[main].place.as_deref(), head.value("content-location")];
    let given = given.into_iter().flatten();
    let base = given.filter_map(|url| nowhere.join(url).ok()).next();
    let base = base.unwrap_or(nowhere);
    let mut places = HashMap::new();
    for (at, part) in parts.iter().enumerate() {
        let place = part.place.as_deref().and_then(|url| base.join(url).ok());
        let named = part.id.as_ref().map(|id| format!("cid:{id}"));
        for place in place.map(|url| plain(&url)).into_iter().chain(named) {
            places.entry(place).or_insert(at);
        }
    }
    places.insert(plain(&base), main);
    let page = Saved {
        parts,
        places,
        main,
        made: RefCell::default(),
        open: RefCell::default(),
        size: Cell::new(0),
    };
    Ok(page.html(&page.parts[main].text(), base, 0))
}

fn plain(url: &Url) -> String {
    let mut url = url.clone();
    url.set_fragment(None);
    url.into()
}

/// The lines before a body, with small names.
#[derive(Default)]
struct Head(Vec<(String, String)>);

impl Head {
    fn value(&self, name: &str) -> Option<&str> {
        let found = self.0.iter().find(|(known, _)| known == name);
        found.map(|(_, value)| value.trim())
    }

    /// The first word of a value, in small letters.
    fn kind(&self, name: &str) -> Option<String> {
        let kind = self.value(name)?.split(';').next()?;
        Some(kind.trim().to_ascii_lowercase())
    }

    fn parameter(&self, name: &str, wanted: &str) -> Option<String> {
        let mut rest = self.value(name)?.split_once(';')?.1;
        loop {
            let (name, after) = rest.split_once('=')?;
            let after = after.trim_start();
            let (value, next) = match after.strip_prefix('"') {
                Some(quoted) => {
                    let (value, next) = quoted.split_once('"')?;
                    (value, next.split_once(';').map_or("", |(_, next)| next))
                }
                None => after.split_once(';').unwrap_or((after, "")),
            };
            if name.trim().eq_ignore_ascii_case(wanted) {
                return Some(value.trim().to_owned());
            }
            rest = next;
        }
    }
}

/// A line without its end, and what comes after it.
fn line(bytes: &[u8]) -> (&[u8], &[u8]) {
    let end = bytes.iter().position(|b| *b == b'\n');
    let (line, rest) = match end {
        Some(end) => (&bytes[..end], &bytes[end + 1..]),
        None => (bytes, &bytes[bytes.len()..]),
    };
    (line.strip_suffix(b"\r").unwrap_or(line), rest)
}

fn split(mut bytes: &[u8]) -> (Head, &[u8]) {
    let mut head = Head::default();
    while !bytes.is_empty() {
        let (text, rest) = line(bytes);
        bytes = rest;
        if text.is_empty() {
            break;
        }
        let text = String::from_utf8_lossy(text);
        match (text.starts_with([' ', '\t']), head.0.last_mut()) {
            (true, Some((_, value))) => value.push_str(&text),
            _ => {
                if let Some((name, value)) = text.split_once(':') {
                    (head.0).push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
                }
            }
        }
    }
    (head, bytes)
}

struct Part {
    place: Option<String>,
    id: Option<String>,
    kind: String,
    charset: Option<String>,
    body: Vec<u8>,
}

fn collect(head: &Head, body: &[u8], depth: usize, parts: &mut Vec<Part>) {
    let kind = head.kind("content-type");
    let kind = kind.unwrap_or_else(|| "text/plain".into());
    let border = head.parameter("content-type", "boundary");
    if let Some(border) = border.filter(|_| kind.starts_with("multipart/")) {
        if depth < DEEPEST {
            for body in pieces(body, &border) {
                let (head, body) = split(body);
                collect(&head, body, depth + 1, parts);
            }
        }
        return;
    }
    let id = head.value("content-id");
    parts.push(Part {
        place: head.value("content-location").map(str::to_owned),
        id: id.map(|id| id.trim_matches(['<', '>']).to_owned()),
        charset: head.parameter("content-type", "charset"),
        body: match head.kind("content-transfer-encoding").as_deref() {
            Some("base64") => {
                let letters = body.iter().filter(|b| !b.is_ascii_whitespace());
                let letters: Vec<u8> = letters.copied().collect();
                STANDARD.decode(letters).unwrap_or_default()
            }
            Some("quoted-printable") => printable(body),
            _ => body.to_vec(),
        },
        kind,
    });
}

/// What is between the lines with this name.
fn pieces<'a>(body: &'a [u8], border: &str) -> Vec<&'a [u8]> {
    let border = format!("--{border}");
    let (mut found, mut start, mut rest) = (vec![], None, body);
    while !rest.is_empty() {
        let at = body.len() - rest.len();
        let (text, after) = line(rest);
        rest = after;
        let Some(end) = text.strip_prefix(border.as_bytes()) else {
            continue;
        };
        let last = end.starts_with(b"--");
        if !last && !end.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if let Some(start) = start {
            let piece = &body[start..at];
            // The end of the line before belongs to the border.
            let piece = piece.strip_suffix(b"\n").unwrap_or(piece);
            found.push(piece.strip_suffix(b"\r").unwrap_or(piece));
        }
        start = (!last).then(|| body.len() - rest.len());
        if last {
            break;
        }
    }
    if let Some(start) = start {
        found.push(&body[start..]);
    }
    found
}

fn printable(mut bytes: &[u8]) -> Vec<u8> {
    let digit = |byte: Option<&u8>| (*byte? as char).to_digit(16).map(|digit| digit as u8);
    let mut all = Vec::with_capacity(bytes.len());
    while let Some((first, rest)) = bytes.split_first() {
        bytes = rest;
        if *first != b'=' {
            all.push(*first);
            continue;
        }
        let (text, after) = line(rest);
        if text.iter().all(u8::is_ascii_whitespace) {
            // The line goes on.
            bytes = after;
        } else if let (Some(high), Some(low)) = (digit(rest.first()), digit(rest.get(1))) {
            all.push(high << 4 | low);
            bytes = &rest[2..];
        } else {
            all.push(b'=');
        }
    }
    all
}

impl Part {
    fn text(&self) -> String {
        let start = &self.body[..self.body.len().min(1024)];
        let start = String::from_utf8_lossy(start).to_ascii_lowercase();
        let named = start.split_once("charset=").map(|(_, rest)| {
            let rest = rest.trim_start_matches(['"', '\'', ' ']);
            let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && !"-_:.".contains(c));
            rest[..end.unwrap_or(rest.len())].to_owned()
        });
        let known = self.charset.clone().or(named);
        let known = known.and_then(|name| Encoding::for_label(name.as_bytes()));
        let valid = std::str::from_utf8(&self.body).is_ok();
        let encoding = known.unwrap_or(if valid { UTF_8 } else { WINDOWS_1252 });
        encoding.decode(&self.body).0.into_owned()
    }
}

struct Saved {
    parts: Vec<Part>,
    /// The parts by their addresses.
    places: HashMap<String, usize>,
    main: usize,
    made: RefCell<HashMap<usize, String>>,
    /// Those that are being made, as styles can ask for one another.
    open: RefCell<Vec<usize>>,
    size: Cell<usize>,
}

/// What an attribute of an element is for.
#[derive(Clone, Copy, PartialEq)]
enum Use {
    /// The page shows it.
    Shows,
    /// It leads to another page.
    Leads,
    Set,
    Style,
    Page,
    /// The files changed, and nobody shall hear of a click.
    Gone,
}

fn purpose(element: &str, name: &str) -> Option<Use> {
    Some(match name {
        "href" if matches!(element, "a" | "area") => Use::Leads,
        "action" | "formaction" | "cite" | "longdesc" => Use::Leads,
        "src" | "href" | "xlink:href" | "poster" | "background" | "data" => Use::Shows,
        "srcset" | "imagesrcset" => Use::Set,
        "style" => Use::Style,
        "srcdoc" => Use::Page,
        "integrity" | "crossorigin" | "ping" => Use::Gone,
        _ => return None,
    })
}

fn decoded(text: &str) -> String {
    let marks = [
        ("&quot;", "\""),
        ("&#34;", "\""),
        ("&#39;", "'"),
        ("&#x27;", "'"),
    ];
    let more = [("&lt;", "<"), ("&gt;", ">"), ("&#38;", "&"), ("&amp;", "&")];
    let all = marks.into_iter().chain(more);
    all.fold(text.to_owned(), |text, (from, to)| text.replace(from, to))
}

fn encoded(text: &str) -> String {
    text.replace('&', "&amp;").replace('"', "&quot;")
}

/// Where an element ends. Its values can have the letter for that.
fn element_end(text: &str) -> usize {
    let mut quote = None;
    let mut before = ' ';
    for (at, letter) in text.char_indices() {
        match (quote, letter) {
            (Some(open), _) if open == letter => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') if before == '=' => quote = Some(letter),
            (None, '>') => return at + 1,
            _ => {}
        }
        if !letter.is_whitespace() {
            before = letter;
        }
    }
    text.len()
}

fn find(text: &str, wanted: &str) -> Option<usize> {
    let (text, wanted) = (text.as_bytes(), wanted.as_bytes());
    let mut windows = text.windows(wanted.len());
    windows.position(|part| part.eq_ignore_ascii_case(wanted))
}

impl Saved {
    /// A part as an address, with everything it needs.
    fn part(&self, at: usize, depth: usize) -> Option<String> {
        if let Some(made) = self.made.borrow().get(&at) {
            let size = self.size.get() + made.len();
            self.size.set(size);
            return (size <= MOST_BYTES).then(|| made.clone());
        }
        if depth >= DEEPEST || self.open.borrow().contains(&at) {
            return None;
        }
        let part = &self.parts[at];
        let base = part.place.as_deref().and_then(|url| Url::parse(url).ok());
        let base = base.or_else(|| Url::parse("thismessage:/").ok())?;
        self.open.borrow_mut().push(at);
        let (kind, body) = match &*part.kind {
            "text/html" | "application/xhtml+xml" => {
                let page = self.html(&part.text(), base, depth + 1);
                ("text/html;charset=utf-8", STANDARD.encode(page))
            }
            "text/css" => {
                let style = self.css(&part.text(), &base, depth + 1);
                ("text/css;charset=utf-8", STANDARD.encode(style))
            }
            kind => (kind, STANDARD.encode(&part.body)),
        };
        self.open.borrow_mut().pop();
        let made = format!("data:{kind};base64,{body}");
        let size = self.size.get() + made.len();
        self.size.set(size);
        if size > MOST_BYTES {
            return None;
        }
        self.made.borrow_mut().insert(at, made.clone());
        Some(made)
    }

    /// Where an address leads now. Some stay as they are.
    fn address(&self, text: &str, base: &Url, shows: bool, depth: usize) -> Option<String> {
        let text = text.trim();
        if text.is_empty() || text.starts_with('#') || find(text, "data:") == Some(0) {
            return None;
        }
        let url = base.join(text).ok()?;
        let after = url.fragment().map(|name| format!("#{name}"));
        let after = after.unwrap_or_default();
        match self.places.get(&plain(&url)) {
            Some(at) if *at == self.main && !shows => Some(match after.is_empty() {
                true => "#".into(),
                false => after,
            }),
            Some(at) if shows => Some(self.part(*at, depth)? + &after),
            _ => Some(url.into()),
        }
    }

    fn css(&self, text: &str, base: &Url, depth: usize) -> String {
        let mut all = String::with_capacity(text.len());
        let mut rest = text;
        loop {
            let marks = ["url(", "@import"].map(|mark| Some((find(rest, mark)?, mark.len())));
            let Some((at, size)) = marks.into_iter().flatten().min() else {
                break;
            };
            let (before, after) = rest.split_at(at + size);
            all.push_str(before);
            let value = after.trim_start();
            let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''));
            rest = after;
            let (inner, end) = match quote {
                Some(quote) => (&value[1..], quote),
                // The address of an import comes with the other mark.
                None if size > 4 => continue,
                None => (value, ')'),
            };
            let Some((address, after)) = inner.split_once(end) else {
                continue;
            };
            let address = self.address(address, base, true, depth);
            if let Some(address) = address {
                let space = if size > 4 { " " } else { "" };
                all.push_str(&format!("{space}\"{}\"", address.replace('"', "%22")));
                rest = if quote.is_some() {
                    after
                } else {
                    &inner[inner.len() - after.len() - 1..]
                };
            }
        }
        all + rest
    }

    fn set(&self, text: &str, base: &Url, depth: usize) -> String {
        let pictures = text.split(", ").flat_map(|part| part.split(",\n"));
        let changed = pictures.map(|picture| {
            let picture = picture.trim();
            let (url, size) = picture
                .split_once(char::is_whitespace)
                .unwrap_or((picture, ""));
            let url = url.trim_end_matches(',');
            let url = self
                .address(url, base, true, depth)
                .unwrap_or_else(|| url.to_owned());
            format!("{url} {size}")
        });
        changed.collect::<Vec<_>>().join(", ")
    }

    /// An element with its addresses, or nothing if it has to go.
    fn element(&self, text: &str, name: &str, base: &mut Url, depth: usize) -> String {
        let mut all = text[..name.len() + 1].to_owned();
        let mut rest = &text[name.len() + 1..];
        let mut known: HashMap<String, String> = HashMap::new();
        loop {
            let start = rest.find(|c: char| !c.is_whitespace() && c != '/');
            let start = start.unwrap_or(rest.len());
            let (space, after) = rest.split_at(start);
            all.push_str(space);
            let end = after.find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/'));
            let end = end.unwrap_or(after.len());
            if end == 0 {
                all.push_str(after);
                break;
            }
            let (own, after) = after.split_at(end);
            let name_of = own.to_ascii_lowercase();
            let Some(value) = after.trim_start().strip_prefix('=').map(str::trim_start) else {
                all.push_str(own);
                rest = after;
                continue;
            };
            let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''));
            let (value, after) = match quote {
                Some(quote) => value[1..].split_once(quote).unwrap_or((&value[1..], "")),
                None => {
                    let end = value.find(|c: char| c.is_whitespace() || c == '>');
                    value.split_at(end.unwrap_or(value.len()))
                }
            };
            rest = after;
            let value = decoded(value);
            let changed = match purpose(name, &name_of) {
                Some(Use::Gone) => continue,
                Some(Use::Shows) => self.address(&value, base, true, depth),
                Some(Use::Leads) => self.address(&value, base, false, depth),
                Some(Use::Set) => Some(self.set(&value, base, depth)),
                Some(Use::Style) => Some(self.css(&value, base, depth)),
                Some(Use::Page) if depth < DEEPEST => {
                    Some(self.html(&value, base.clone(), depth + 1))
                }
                Some(Use::Page) => continue,
                None => None,
            };
            let shown = changed.as_deref().unwrap_or(&value);
            all.push_str(&format!("{own}=\"{}\"", encoded(shown)));
            known.insert(name_of, value);
        }
        let has = |name: &str, words: &[&str]| {
            let value = known.get(name).map(|value| value.to_ascii_lowercase());
            value.is_some_and(|value| value.split_whitespace().any(|word| words.contains(&word)))
        };
        // Its own rules would be about the addresses from before, and some
        // elements reach the web although the page may not.
        let goes = match name {
            "base" => {
                let url = known.get("href").and_then(|url| base.join(url).ok());
                *base = url.unwrap_or_else(|| base.clone());
                true
            }
            "meta" => has("http-equiv", &["content-security-policy", "refresh"]),
            "link" => has(
                "rel",
                &[
                    "preconnect",
                    "dns-prefetch",
                    "prefetch",
                    "preload",
                    "modulepreload",
                ],
            ),
            _ => false,
        };
        if goes { String::new() } else { all }
    }

    fn html(&self, text: &str, mut base: Url, depth: usize) -> String {
        let text = text.trim_start_matches('\u{feff}').trim_start();
        let start = match find(text, "<!doctype") {
            Some(0) => element_end(text),
            _ => 0,
        };
        let (kind, mut rest) = text.split_at(start);
        let mut all = format!("{kind}{RULES}");
        while let Some(at) = rest.find('<') {
            all.push_str(&rest[..at]);
            rest = &rest[at..];
            if rest.starts_with("<!--") {
                let end = rest.find("-->").map_or(rest.len(), |end| end + 3);
                all.push_str(&rest[..end]);
                rest = &rest[end..];
                continue;
            }
            let name = &rest[1..];
            let end = name.find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, ':' | '-'));
            let name = &name[..end.unwrap_or(name.len())];
            if name.is_empty() {
                all.push('<');
                rest = &rest[1..];
                continue;
            }
            let small = name.to_ascii_lowercase();
            let (element, after) = rest.split_at(element_end(rest));
            all.push_str(&self.element(element, &small, &mut base, depth));
            rest = after;
            // What is in these is no page.
            if matches!(&*small, "script" | "style") && !element.ends_with("/>") {
                let end = find(rest, &format!("</{small}")).unwrap_or(rest.len());
                if small == "style" {
                    all.push_str(&self.css(&rest[..end], &base, depth));
                }
                rest = &rest[end..];
            }
        }
        all + rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "From: <Saved by Blink>\r\nSnapshot-Content-Location: https://a.test/b/page?x=1&y=2\r\n\
MIME-Version: 1.0\r\nContent-Type: multipart/related;\r\n\ttype=\"text/html\";\r\n\tboundary=\"--line--\"\r\n\r\n\r\n\
----line--\r\nContent-Type: text/html\r\nContent-ID: <frame-1@mhtml.blink>\r\nContent-Transfer-Encoding: quoted-printable\r\n\
Content-Location: https://a.test/b/page?x=1&y=2\r\n\r\n\
<!DOCTYPE html><html><head><meta http-equiv=3D\"Refresh\" content=3D\"0\"><link rel=3D\"stylesheet\" href=3D\"cid:css-1@mhtml.blink\" integrity=3D\"x\">\r\n\
<script>run(\"<p>\")</script></head><body>caf=C3=A9 <img src=3D\"../dot.png?a&amp;b\" alt=3D\"a > b\"><img src=3D'https://b.test/no.png'>=\r\n\
<a href=3D\"https://a.test/b/page?x=3D1&amp;y=3D2#end\">End</a><a href=3Dother.html>Other</a><iframe src=3D\"cid:frame-2@mhtml.blink\"></iframe></body></html>\r\n\
----line--\r\nContent-Type: text/css\r\nContent-ID: <css-1@mhtml.blink>\r\nContent-Location: https://a.test/style/main.css\r\n\r\n\
@import 'more.css'; body { background: url(../dot.png?a&b) } i { background: URL( \"none.png\" ) }\r\n\
----line--\r\nContent-Type: text/css\r\nContent-Location: https://a.test/style/more.css\r\n\r\n@import \"main.css\"; b { color: red }\r\n\
----line--\r\nContent-Type: image/png\r\nContent-Transfer-Encoding: base64\r\nContent-Location: https://a.test/dot.png?a&b\r\n\r\nAQ\r\nID\r\n\
----line--\r\nContent-Type: text/html; charset=\"iso-8859-1\"\r\nContent-ID: <frame-2@mhtml.blink>\r\nContent-Location: https://a.test/frame\r\n\r\n<p>in\r\n\
----line----\r\n";

    fn inner(text: &str, kind: &str) -> String {
        let start = format!("data:{kind};charset=utf-8;base64,");
        let rest = text.split_once(&start).unwrap().1;
        let end = rest.find('"').unwrap();
        String::from_utf8(STANDARD.decode(&rest[..end]).unwrap()).unwrap()
    }

    #[test]
    fn a_saved_page_has_everything_in_itself() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.mht");
        fs::write(&file, FILE).unwrap();
        let page = page(&file).unwrap();
        assert!(
            page.starts_with(&format!("<!DOCTYPE html>{RULES}<html><head><link ")),
            "{page}"
        );
        for has in [
            "<img src=\"data:image/png;base64,AQID\" alt=\"a > b\">",
            "café ",
            "<img src=\"https://b.test/no.png\">",
            "<a href=\"#end\">End</a>",
            "<a href=\"https://a.test/b/other.html\">Other</a>",
            "<script></script>",
        ] {
            assert!(page.contains(has), "{has}: {page}");
        }
        for not in ["Refresh", "integrity", "run(", "cid:"] {
            assert!(!page.contains(not), "{not}: {page}");
        }
        let style = inner(&page, "text/css");
        assert!(
            style.contains("url(\"data:image/png;base64,AQID\")"),
            "{style}"
        );
        assert!(
            style.contains("URL(\"https://a.test/style/none.png\" )"),
            "{style}"
        );
        // Two styles that want each other end somewhere.
        assert!(inner(&style, "text/css").contains("b { color: red }"));
        assert_eq!(inner(&page, "text/html"), format!("{RULES}<p>in"));
    }

    #[test]
    fn only_files_with_a_page_open() {
        assert!(is_saved(Path::new("a/b.MHTML")) && is_saved(Path::new("b.mht")));
        assert!(!is_saved(Path::new("mht")) && !is_saved(Path::new("a.html")));
        assert!(read(b"").is_err());
        assert!(read(b"Content-Type: image/png\r\n\r\nabc").is_err());
        // One without parts, and a border that never comes again.
        let one = read(b"Content-Type: text/html\n\n<p>caf\xe9").unwrap();
        assert!(one.ends_with("<p>caf\u{e9}"), "{one}");
        let open = b"Content-Type: multipart/related; boundary=x\n\n--x\nContent-Type: text/html\n\n<p title='1'>a";
        assert!(read(open).unwrap().ends_with("<p title=\"1\">a"));
        assert!(read(b"Content-Type: text/html\n\n<a href=\"x").is_ok());
    }
}
