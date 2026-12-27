//! Folders that an extension provides, such as `memfs:/` or an archive. Their
//! paths carry the scheme of the address, and the place in front of the path
//! as the address writes it. The extension host of the window asks the
//! extension.
mod labels;

pub use labels::{Style, call, called, copied, host};

use super::{MARK, PLAIN, PLAIN_PATH, SCHEME, inside, split};
use crate::workspace::Project;
use percent_encoding::{AsciiSet, percent_decode_str, utf8_percent_encode};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

const PLAIN_PLACE: AsciiSet = PLAIN.remove(b':').remove(b'[').remove(b']');
/// Between a scheme and the number of a window. No scheme can contain it.
const NUMBER: char = '~';

/// What the parts of `scheme:` are, if an extension can provide it.
fn scheme_of(uri: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = uri.split_once(':')?;
    let known = |c: char| c.is_ascii_alphanumeric() || "+-.".contains(c);
    // One letter is a drive.
    let usable = scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.chars().all(known)
        && !matches!(scheme, "file" | "untitled" | SCHEME);
    usable.then_some((scheme, rest))
}

/// The place as `URI.toString()` writes it. Names of users keep their letters.
fn written(place: &str) -> Option<String> {
    let place = percent_decode_str(place).decode_utf8().ok()?;
    let encode = |text: &str, plain| utf8_percent_encode(text, plain).to_string();
    let (user, host) = match place.split_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, &*place),
    };
    let mut text = String::new();
    if let Some(user) = user {
        text = match user.rsplit_once(':') {
            Some((name, rest)) => {
                format!("{}:{}@", encode(name, &PLAIN), encode(rest, &PLAIN_PLACE))
            }
            None => encode(user, &PLAIN) + "@",
        };
    }
    Some(text + &encode(&host.to_lowercase(), &PLAIN_PLACE))
}

fn address(uri: &str, number: u32) -> Option<PathBuf> {
    let (scheme, rest) = scheme_of(uri)?;
    let rest = rest.split('#').next()?;
    let (rest, query) = match rest.split_once('?') {
        Some((rest, query)) => (rest, query),
        None => (rest, ""),
    };
    let (place, there) = match rest.strip_prefix("//") {
        Some(rest) => rest.split_at(rest.find('/').unwrap_or(rest.len())),
        None => ("", rest),
    };
    let mut text = format!("{MARK}{scheme}");
    if number > 0 {
        text += &format!("{NUMBER}{number}");
    }
    text.push(':');
    text += &written(place)?;
    if !query.is_empty() {
        let query = percent_decode_str(query).decode_utf8().ok()?;
        text.push('?');
        text.extend(utf8_percent_encode(&query, &PLAIN));
    }
    let there = percent_decode_str(there).decode_utf8().ok()?;
    match &*there {
        "" => inside(text, "/"),
        there => inside(text, there),
    }
}

/// The path for the address of a folder. Only a folder can bring in a scheme
/// that nobody knows yet.
pub fn folder(uri: &str) -> Option<PathBuf> {
    match uri.starts_with("vscode-remote:") {
        true => super::parse(uri),
        false => address(uri, 0),
    }
}

/// The path that a window with these folders has for a file. One that only
/// other windows know gets no number.
pub fn within(project: &Project, path: &Path) -> PathBuf {
    let written = super::uri(path).or_else(|| Some(path.to_str()?.to_owned()));
    let Some((uri, (scheme, _))) = written
        .as_deref()
        .and_then(|uri| Some((uri, scheme_of(uri)?)))
    else {
        return path.to_owned();
    };
    let keys = project
        .folders
        .iter()
        .filter_map(|folder| key(&folder.path));
    let own = keys.clone().find(|key| scheme_in(key) == scheme);
    let number = own.and_then(|key| key.split_once(NUMBER)?.1.parse().ok());
    address(uri, number.unwrap_or(0)).unwrap_or_else(|| path.to_owned())
}

/// The path as no window in particular has it.
pub fn plain(path: &Path) -> PathBuf {
    let plain = key(path).and_then(|_| folder(&super::uri(path)?));
    plain.unwrap_or_else(|| path.to_owned())
}

/// The scheme of a path that an extension provides.
pub fn scheme(path: &Path) -> Option<&str> {
    key(path).map(scheme_in)
}

/// The scheme in what `key` returns.
pub fn scheme_in(key: &str) -> &str {
    key.split(NUMBER).next().unwrap_or(key)
}

/// Whether nobody has to vouch for the folder. VS Code asks only for what
/// comes from the net.
pub fn is_vouched(path: &Path) -> bool {
    scheme(path).is_some_and(|scheme| !matches!(scheme, "http" | "https" | "vscode-vfs"))
}

/// The scheme together with the number of the window that has it.
pub fn key(path: &Path) -> Option<&str> {
    let (scheme, ..) = split(path)?;
    (scheme != SCHEME).then_some(scheme)
}

pub(super) fn uri(path: &Path) -> Option<String> {
    let (_, place, _) = split(path)?;
    let there = super::there(path)?;
    let there = utf8_percent_encode(&there, &PLAIN_PATH);
    let (place, query) = match place.split_once('?') {
        Some((place, query)) => (place, format!("?{query}")),
        None => (place, String::new()),
    };
    let place = match place {
        "" => String::new(),
        place => format!("//{place}"),
    };
    Some(format!("{}:{place}{there}{query}", scheme(path)?))
}

/// The path as its extension wants it written, or the address.
pub fn label(path: &Path) -> Option<String> {
    let uri = uri(path)?;
    if let Some(text) = labels::written(path) {
        return Some(text);
    }
    let text = percent_decode_str(&uri).decode_utf8_lossy();
    Some(text.into_owned())
}

/// What a folder is called that has no name of its own.
pub(super) fn name(path: &Path) -> String {
    let place = split(path).map(|(_, place, _)| place).unwrap_or_default();
    let place = place.split('?').next().unwrap_or_default();
    match place {
        "" => "/".into(),
        place => percent_decode_str(place).decode_utf8_lossy().into_owned(),
    }
}

/// A message without marks and numbers.
pub(super) fn legible(text: &str) -> String {
    let mut parts = text.split(MARK);
    let mut found = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        match part.split_once(':') {
            Some((scheme, rest)) => {
                let scheme = scheme.split(NUMBER).next().unwrap_or_default();
                found.extend([scheme, ":", rest]);
            }
            None => found.push_str(part),
        }
    }
    found
}

/// Which numbers the windows have for each scheme. Two windows can show
/// folders with the same address, and each has extensions of its own. So their
/// paths differ from the second one on.
static TAKEN: Mutex<BTreeMap<String, Vec<u32>>> = Mutex::new(BTreeMap::new());

fn taken() -> MutexGuard<'static, BTreeMap<String, Vec<u32>>> {
    TAKEN.lock().unwrap_or_else(|lock| lock.into_inner())
}

struct Taken {
    scheme: String,
    number: u32,
}

impl Taken {
    fn new(scheme: &str) -> Self {
        let mut all = taken();
        let numbers = all.entry(scheme.into()).or_default();
        let number = (0..).find(|number| !numbers.contains(number)).unwrap();
        numbers.push(number);
        Self {
            scheme: scheme.into(),
            number,
        }
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        if let Some(numbers) = taken().get_mut(&self.scheme) {
            numbers.retain(|number| *number != self.number);
        }
    }
}

/// The schemes of the folders in one window. Everything else with an address
/// is no file there.
#[derive(Clone, Default)]
pub struct Schemes(Arc<Mutex<Vec<Taken>>>);

impl Schemes {
    fn all(&self) -> MutexGuard<'_, Vec<Taken>> {
        self.0.lock().unwrap_or_else(|lock| lock.into_inner())
    }

    /// Take in the schemes of these folders. Their paths get the number of the
    /// window.
    pub fn adopt(&self, project: &mut Project) {
        for folder in &mut project.folders {
            if let Some(scheme) = scheme(&folder.path) {
                let mut all = self.all();
                if !all.iter().any(|taken| taken.scheme == scheme) {
                    all.push(Taken::new(scheme));
                }
                drop(all);
                folder.path = self.own(&folder.path);
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.all().is_empty()
    }

    /// The path in this window for a file, which can have come as an address.
    pub fn own(&self, path: &Path) -> PathBuf {
        let uri = super::uri(path).or_else(|| Some(path.to_str()?.to_owned()));
        uri.and_then(|uri| self.find(&uri))
            .unwrap_or_else(|| path.to_owned())
    }

    fn number(&self, scheme: &str) -> u32 {
        let all = self.all();
        let own = all.iter().find(|taken| taken.scheme == scheme);
        own.map_or(0, |own| own.number)
    }

    pub fn has(&self, scheme: &str) -> bool {
        self.all().iter().any(|taken| taken.scheme == scheme)
    }

    fn find(&self, uri: &str) -> Option<PathBuf> {
        let (scheme, _) = scheme_of(uri)?;
        self.has(scheme)
            .then(|| address(uri, self.number(scheme)))?
    }

    /// How paths begin that lead to each of them.
    pub fn keys(&self) -> Vec<String> {
        let all = self.all();
        let key = |taken: &Taken| match taken.number {
            0 => taken.scheme.clone(),
            number => format!("{}{NUMBER}{number}", taken.scheme),
        };
        all.iter().map(key).collect()
    }

    /// Addresses with these schemes are paths in everything that this reads.
    pub fn during<T>(&self, read: impl FnOnce() -> T) -> T {
        let before = HERE.replace(Some(self.clone()));
        let result = read();
        HERE.replace(before);
        result
    }
}

/// Whether some paths have a number now.
pub fn is_numbered() -> bool {
    taken().values().flatten().any(|number| *number > 0)
}

/// The marked paths in a file with JSON, with the numbers that this thread
/// knows. What the app writes has none.
pub fn renumbered(json: Vec<u8>) -> Vec<u8> {
    const ESCAPED: &str = "\\u0000";
    let Ok(text) = std::str::from_utf8(&json) else {
        return json;
    };
    let mut found = String::new();
    let mut from = 0;
    for (at, _) in text.match_indices(ESCAPED) {
        let before = text[..at].bytes().rev().take_while(|b| *b == b'\\');
        let after = at + ESCAPED.len();
        // Only an odd number of these in a row stands for the sign itself.
        let Some((name, _)) = text[after..]
            .split_once(':')
            .filter(|_| before.count() % 2 == 0)
        else {
            continue;
        };
        let scheme = scheme_in(name);
        if scheme_of(&format!("{scheme}:")).is_none() {
            continue;
        }
        let number = HERE.with_borrow(|here| here.as_ref().map_or(0, |here| here.number(scheme)));
        found.push_str(&text[from..after]);
        found.push_str(scheme);
        if number > 0 {
            found += &format!("{NUMBER}{number}");
        }
        from = after + name.len();
    }
    if from == 0 {
        return json;
    }
    found.push_str(&text[from..]);
    found.into_bytes()
}

thread_local! {
    static HERE: RefCell<Option<Schemes>> = const { RefCell::new(None) };
}

pub(super) fn known(uri: &str) -> Option<PathBuf> {
    HERE.with_borrow(|here| here.as_ref()?.find(uri))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote;
    use serde_json::{Value, json};

    fn at(uri: &str) -> PathBuf {
        folder(uri).unwrap()
    }

    #[test]
    fn a_folder_of_an_extension_is_on_no_computer() {
        let file = at("memfs:/src/a%20b.txt");
        assert!(remote::is(&file) && !file.is_absolute());
        assert_eq!(remote::authority(&file), None);
        assert_eq!(scheme(&file), Some("memfs"));
        assert_eq!(remote::there(&file).unwrap(), "/src/a b.txt");
        assert_eq!(file.parent(), Some(&*at("memfs:/src")));
        assert_eq!(at("memfs:/src").join("a b.txt"), file);
        assert!(file.starts_with(at("memfs:/")));
        assert!(!file.starts_with(at("other:/")));
        assert!(remote::together(&file, &at("memfs:/")));
        assert!(!remote::together(&file, &at("memfs://box/")));
        assert!(std::fs::metadata(at("memfs:/")).is_err() && !at("memfs:/").exists());
    }

    #[test]
    fn addresses_are_written_as_vs_code_does() {
        for (from, to) in [
            ("memfs:/", "memfs:/"),
            ("memfs:/a b(1)#x", "memfs:/a%20b%281%29"),
            ("memfs:/C:/a", "memfs:/c%3A/a"),
            ("sftp://Me:x@Box:22/home", "sftp://Me:x@box:22/home"),
            ("sftp://box", "sftp://box/"),
            ("zip://c%3A%5Cx%2Fa.zip/in", "zip://c:%5Cx%2Fa.zip/in"),
            ("db:/t?a=b%26c", "db:/t?a%3Db%26c"),
        ] {
            let path = at(from);
            assert_eq!(remote::uri(&path).as_deref(), Some(to), "{from}");
            assert_eq!(at(to), path, "{from}");
        }
        for wrong in [
            "c:/a",
            "file:///a",
            "untitled:a",
            "memfs:a",
            "1a:/b",
            "a b:/c",
            "/a:/b",
        ] {
            assert_eq!(folder(wrong), None, "{wrong}");
        }
        assert_eq!(folder("vscode-remote://box/a"), remote::path("box", "/a"));
    }

    #[test]
    fn people_read_the_address() {
        assert_eq!(remote::name(&at("memfs:/")), "/");
        assert_eq!(remote::name(&at("sftp://box/")), "box");
        assert_eq!(remote::name(&at("sftp://box/a%20b")), "a b");
        assert_eq!(remote::label(&at("memfs:/a%20b")), "/a b");
        assert_eq!(remote::full_label(&at("memfs:/a%20b")), "memfs:/a b");
        let text = remote::here(&at("memfs:/"), "A thing").unwrap_err();
        assert_eq!(
            text.to_string(),
            "A thing can't be used in a virtual folder yet."
        );
    }

    #[test]
    fn each_window_has_its_own_folder() {
        let open = || {
            let mut project = Project::single(at("test-numbers:/a"));
            let schemes = Schemes::default();
            schemes.adopt(&mut project);
            (schemes, project.folders.remove(0).path)
        };
        let (first, one) = open();
        assert_eq!(one, at("test-numbers:/a"));
        let (second, two) = open();
        assert_ne!(one, two);
        assert_eq!(key(&two), Some("test-numbers~1"));
        assert_eq!(scheme(&two), Some("test-numbers"));
        assert_eq!(remote::uri(&one), remote::uri(&two));
        assert_eq!(
            (plain(&two), plain(Path::new("a"))),
            (one.clone(), "a".into())
        );
        assert_eq!(second.own(&one.join("b")), two.join("b"));
        assert_eq!(second.own(Path::new("test-numbers:/a/b")), two.join("b"));
        assert_eq!(second.own(Path::new("other:/b")), Path::new("other:/b"));
        let text = format!("No {} here", two.display());
        assert!(!remote::legible(&text).contains(['\0', '~']));
        drop(first);
        assert_eq!(open().1, one);
        assert_eq!(second.keys(), ["test-numbers~1"]);

        // A session doesn't know which window reads it.
        let kept = serde_json::to_vec(&json!([&two, "\\u0000test-numbers~7:/x"])).unwrap();
        let plain = renumbered(kept.clone());
        let read = |json: &[u8]| serde_json::from_slice::<(PathBuf, String)>(json).unwrap();
        assert_eq!(read(&plain).0, one);
        assert_eq!(read(&plain).1, "\\u0000test-numbers~7:/x");
        assert_eq!(second.during(|| renumbered(plain)), kept);
        assert_eq!(renumbered(b"{}".to_vec()), b"{}");
    }

    #[test]
    fn only_known_schemes_become_paths() {
        let mut project = Project::single(at("test-known:/"));
        let schemes = Schemes::default();
        schemes.adopt(&mut project);
        let message = json!({"path": "test-known:/a", "file": "other:/b", "text": "test-known:/c"});
        let read = |value| remote::from_host::<Value>(value).unwrap();
        assert_eq!(read(message.clone()), message);
        let found = schemes.during(|| read(message));
        assert_eq!(
            found,
            json!({"path": at("test-known:/a"), "file": "other:/b", "text": "test-known:/c"})
        );
        assert_eq!(remote::parse("test-known:/a"), None);
    }
}
