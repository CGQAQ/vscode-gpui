//! Folders that aren't on a disk of this computer. They are on another one, or
//! an extension provides them. Their paths start with a mark that contains a
//! character no system accepts in a file name. What knows nothing about such
//! folders then fails, and never takes a file of this computer by mistake.
pub mod code;
#[cfg(test)]
pub mod fake;
pub mod git;
#[cfg(test)]
mod guard;
pub mod known;
pub mod link;
pub mod provided;
pub mod shells;

use anyhow::{Result, bail};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde::{Deserialize as _, Deserializer, Serialize as _, Serializer, de::DeserializeOwned};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{MAIN_SEPARATOR, Path, PathBuf},
    sync::RwLock,
};

pub const SCHEME: &str = "vscode-remote";
/// The scheme of the address follows, then the computer or whatever else the
/// address has in front of the path.
const MARK: char = '\0';

/// What `URI.toString()` of VS Code leaves as it is. Both sides compare these
/// texts letter by letter.
const PLAIN: AsciiSet = NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');
const PLAIN_PATH: AsciiSet = PLAIN.remove(b'/');

/// Whether a path leads away from the disks of this computer.
pub fn is(path: &Path) -> bool {
    path.as_os_str().as_encoded_bytes().first() == Some(&0)
}

/// The scheme, what follows it, and the path with the separators of here.
fn split(path: &Path) -> Option<(&str, &str, &str)> {
    if !is(path) {
        return None;
    }
    let text = path.to_str()?.strip_prefix(MARK)?;
    let (place, rest) = match text.find(MAIN_SEPARATOR) {
        Some(at) => text.split_at(at),
        None => (text, ""),
    };
    let (scheme, place) = place.split_once(':')?;
    Some((scheme, place, rest))
}

/// How the resolver knows the other computer, such as `ssh-remote+box`. A
/// folder that an extension provides is on none.
pub fn authority(path: &Path) -> Option<&str> {
    let (scheme, place, _) = split(path)?;
    (scheme == SCHEME).then_some(place)
}

/// The path as it is over there, always with slashes.
pub fn there(path: &Path) -> Option<String> {
    let (_, _, rest) = split(path)?;
    Some(match rest {
        "" => "/".into(),
        rest => rest.replace(MAIN_SEPARATOR, "/"),
    })
}

/// Whether a name can be part of a path here. On Windows some names of Linux
/// would lead to another place, such as `c:notes` or `a\b`.
pub fn usable(name: &str) -> bool {
    let drive = matches!(name.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    !matches!(name, "" | "." | "..")
        && !name.contains(['/', '\0', MAIN_SEPARATOR])
        && !(cfg!(windows) && drive)
}

/// The path here for one over there. `path` starts with a slash.
pub fn path(authority: &str, path: &str) -> Option<PathBuf> {
    let known = |c: char| c.is_ascii_alphanumeric() || "+-._~@%:[]".contains(c);
    if authority.is_empty() || !authority.chars().all(known) {
        return None;
    }
    inside(format!("{MARK}{SCHEME}:{authority}"), path)
}

/// A path that starts with the mark and the place in `text`.
fn inside(mut text: String, path: &str) -> Option<PathBuf> {
    if !path.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = vec![];
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    if parts.is_empty() {
        text.push(MAIN_SEPARATOR);
    }
    for (index, part) in parts.into_iter().enumerate() {
        text.push(MAIN_SEPARATOR);
        // A drive of Windows. Its server writes the letter in both ways.
        let drive =
            index == 0 && matches!(part.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic());
        match drive {
            true => text.push_str(&part.to_ascii_lowercase()),
            false if usable(part) => text.push_str(part),
            false => return None,
        }
    }
    Some(text.into())
}

/// Whether Windows has the path. Others have no drives.
pub fn on_windows(path: &Path) -> bool {
    match there(path) {
        Some(path) => path.as_bytes().get(2) == Some(&b':'),
        None => cfg!(windows),
    }
}

/// The address that VS Code writes for a path. Only this leaves the app, in
/// messages to extensions as well as in files.
pub fn uri(path: &Path) -> Option<String> {
    let Some(authority) = authority(path) else {
        return provided::uri(path);
    };
    let authority = authority.to_lowercase();
    let authority = utf8_percent_encode(&authority, &PLAIN);
    let there = there(path)?;
    let there = utf8_percent_encode(&there, &PLAIN_PATH);
    Some(format!("{SCHEME}://{authority}{there}"))
}

/// The path for an address of another computer, or for one with a scheme that
/// this thread knows as one of folders.
pub fn parse(uri: &str) -> Option<PathBuf> {
    let Some(rest) = uri.strip_prefix(SCHEME) else {
        return provided::known(uri);
    };
    let rest = rest.strip_prefix("://")?;
    let rest = rest.split(['?', '#']).next()?;
    let (authority, there) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, "/"),
    };
    let text = |part| percent_decode_str(part).decode_utf8().ok();
    path(&text(authority)?, &text(there)?)
}

/// A path as people read it.
pub fn label(path: &Path) -> String {
    let Some(there) = there(path) else {
        return path.display().to_string();
    };
    // `/c:/work` is `c:/work` over there.
    match there.as_bytes() {
        [b'/', letter, b':', ..] if letter.is_ascii_alphabetic() => there[1..].into(),
        _ => there,
    }
}

/// The way from a folder to something in it, written as that computer does.
pub fn below(folder: &Path, path: &Path) -> Option<String> {
    let short = path.strip_prefix(folder).ok()?.to_string_lossy();
    Some(match is(folder) {
        true => short.replace(MAIN_SEPARATOR, "/"),
        false => short.into_owned(),
    })
}

/// A message without the mark, whoever has written it.
pub fn legible(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains(MARK) {
        return text.into();
    }
    let text = text.replace(&format!("{MARK}{SCHEME}:"), "");
    provided::legible(&text).into()
}

/// What the extension that knows a computer calls it, such as `SSH: box`.
static NAMES: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());

pub fn call(authority: &str, name: &str) {
    let mut names = NAMES.write().unwrap_or_else(|lock| lock.into_inner());
    match name == authority {
        true => names.remove(&authority.to_lowercase()),
        false => names.insert(authority.to_lowercase(), name.into()),
    };
}

/// The name that its extension has for another computer.
pub fn called(authority: &str) -> Option<String> {
    let names = NAMES.read().unwrap_or_else(|lock| lock.into_inner());
    names.get(&authority.to_lowercase()).cloned()
}

/// The name of another computer, as people read it.
pub fn place(authority: &str) -> String {
    called(authority).unwrap_or_else(|| authority.into())
}

/// A path together with its computer, where both can be mistaken.
pub fn full_label(path: &Path) -> String {
    match authority(path) {
        Some(authority) => format!("{} [{}]", label(path), place(authority)),
        None => provided::label(path).unwrap_or_else(|| label(path)),
    }
}

/// The last part of a path, or the name of the computer.
pub fn name(path: &Path) -> String {
    let there = there(path).unwrap_or_default();
    let last = there.rsplit('/').find(|part| !part.is_empty());
    let place = || authority(path).map_or_else(|| provided::name(path), str::to_owned);
    last.map_or_else(place, str::to_owned)
}

/// What somebody has written for a path, seen from a folder.
pub fn resolve(folder: &Path, text: &str) -> Option<PathBuf> {
    let Some(authority) = authority(folder) else {
        return Some(folder.join(text));
    };
    if is(Path::new(text)) {
        return Some(text.into());
    }
    shells::folder(authority, text)
        .or_else(|| path(authority, &format!("{}/{text}", there(folder)?)))
}

/// The way from a folder to another one on the same computer, with slashes.
pub fn way(from: &Path, to: &Path) -> Option<String> {
    let (from, to) = (there(from)?, there(to)?);
    let parts = |path: &str| -> Vec<String> {
        let parts = path.split('/').filter(|part| !part.is_empty());
        parts.map(str::to_owned).collect()
    };
    let (from, to) = (parts(&from), parts(&to));
    let same = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let up = std::iter::repeat_n("..", from.len() - same);
    let way: Vec<_> = up.chain(to[same..].iter().map(String::as_str)).collect();
    Some(match way.is_empty() {
        true => ".".into(),
        false => way.join("/"),
    })
}

/// A path in the same place as another one. `there` starts with a slash.
pub fn beside(path: &Path, there: &str) -> Option<PathBuf> {
    let (scheme, place, _) = split(path)?;
    inside(format!("{MARK}{scheme}:{place}"), there)
}

/// Whether both paths lead to the same computer, or to the same place of an
/// extension.
pub fn together(a: &Path, b: &Path) -> bool {
    let place = |path| split(path).map(|(scheme, place, _)| (scheme, place));
    place(a) == place(b)
}

/// Everything that starts a program or uses files of this computer asks this
/// first. `path` belongs to the folder that is open.
pub fn here(path: &Path, what: &str) -> Result<()> {
    if is(path) {
        bail!("{}", refusal(path, what));
    }
    Ok(())
}

pub fn refusal(path: &Path, what: &str) -> String {
    match authority(path) {
        Some(_) => format!("{what} can't be used in a folder of another computer yet."),
        None => format!("{what} can't be used in a virtual folder yet."),
    }
}

/// Messages to the extension host carry addresses in place of marked paths.
pub fn to_host(value: &mut Value) {
    match value {
        Value::String(text) if text.starts_with(MARK) => {
            if let Some(uri) = uri(Path::new(text)) {
                *text = uri;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(to_host),
        Value::Object(fields) => {
            let marked: Vec<_> = (fields.keys())
                .filter(|key| key.starts_with(MARK))
                .cloned()
                .collect();
            for key in marked {
                if let (Some(value), Some(uri)) = (fields.remove(&key), uri(Path::new(&key))) {
                    fields.insert(uri, value);
                }
            }
            fields.values_mut().for_each(to_host);
        }
        _ => {}
    }
}

/// How files of the app keep a path. One on another computer has its address
/// there. That of an extension counts as a path only where its scheme is known.
pub mod written {
    use super::*;

    /// The same for what is a folder, whatever its scheme.
    pub mod folder {
        use super::*;

        pub fn serialize<S: Serializer>(path: &Path, to: S) -> Result<S::Ok, S::Error> {
            text(path).serialize(to)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<PathBuf, D::Error> {
            PathBuf::deserialize(from).map(found_folder)
        }
    }

    fn found_folder(path: PathBuf) -> PathBuf {
        path.to_str().and_then(provided::folder).unwrap_or(path)
    }

    fn text(path: &Path) -> PathBuf {
        uri(path).map_or_else(|| path.to_owned(), Into::into)
    }

    fn found(path: PathBuf) -> PathBuf {
        path.to_str().and_then(parse).unwrap_or(path)
    }

    pub fn serialize<S: Serializer>(path: &Path, to: S) -> Result<S::Ok, S::Error> {
        text(path).serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<PathBuf, D::Error> {
        PathBuf::deserialize(from).map(found)
    }

    /// A folder, or a file of this computer.
    pub mod maybe {
        use super::*;

        pub fn serialize<S: Serializer>(path: &Option<PathBuf>, to: S) -> Result<S::Ok, S::Error> {
            path.as_deref().map(text).serialize(to)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(
            from: D,
        ) -> Result<Option<PathBuf>, D::Error> {
            Ok(Option::deserialize(from)?.map(found_folder))
        }
    }

    /// Several folders.
    pub mod list {
        use super::*;

        pub fn serialize<S: Serializer>(paths: &[PathBuf], to: S) -> Result<S::Ok, S::Error> {
            to.collect_seq(paths.iter().map(|path| text(path)))
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<PathBuf>, D::Error> {
            let paths = Vec::deserialize(from)?;
            Ok(paths.into_iter().map(found_folder).collect())
        }
    }
}

/// Files that the extension host names by their address.
pub fn from_host<T: DeserializeOwned>(mut value: Value) -> serde_json::Result<T> {
    fn mark(value: &mut Value) {
        match value {
            Value::String(text) => {
                if let Some(path) = parse(text) {
                    *text = path.to_string_lossy().into_owned();
                }
            }
            Value::Array(items) => items.iter_mut().for_each(mark),
            // Files can have more than a path.
            other => visit(other),
        }
    }
    fn visit(value: &mut Value) {
        match value {
            Value::Array(items) => items.iter_mut().for_each(visit),
            Value::Object(fields) => {
                for (name, value) in fields {
                    match name.as_str() {
                        "path" | "paths" | "newPath" | "file" | "files" | "root" => mark(value),
                        _ => visit(value),
                    }
                }
            }
            _ => {}
        }
    }
    visit(&mut value);
    serde_json::from_value(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(text: &str) -> PathBuf {
        path("ssh+box", text).unwrap()
    }

    #[test]
    fn the_way_to_a_file_is_written_as_it_is_there() {
        let short = |folder, path| below(&at(folder), &at(path));
        assert_eq!(short("/work", "/work/a/b.txt").unwrap(), "a/b.txt");
        assert_eq!(short("/work", "/work").unwrap(), "");
        assert_eq!(short("/work", "/works/a"), None);
        let here = Path::new("work").join("a").join("b.txt");
        let own = Path::new("a").join("b.txt");
        let short = below(Path::new("work"), &here);
        assert_eq!(short.as_deref(), own.to_str());
    }

    #[test]
    fn a_marked_path_works_like_others() {
        let file = at("/home/me/a b.txt");
        assert!(is(&file) && !is(Path::new("/home/me")) && !is(Path::new("")));
        assert_eq!(authority(&file), Some("ssh+box"));
        assert_eq!(there(&file).unwrap(), "/home/me/a b.txt");
        assert_eq!(file.file_name().unwrap(), "a b.txt");
        let folder = at("/home/me");
        assert_eq!(file.parent(), Some(&*folder));
        assert_eq!(folder.join("a b.txt"), file);
        assert_eq!(file.strip_prefix(&folder).unwrap(), Path::new("a b.txt"));
        assert_eq!(at("//home/./x/../me/"), folder);
        assert!(!folder.is_absolute());

        let root = at("/");
        assert_eq!(there(&root).unwrap(), "/");
        assert_eq!(root.join("home").join("me"), folder);
        assert!(folder.starts_with(&root));
        assert_eq!(
            path("ssh+other", "/home/me")
                .unwrap()
                .strip_prefix(&root)
                .ok(),
            None
        );
    }

    #[test]
    fn nothing_here_opens_a_marked_path() {
        use std::{fs, process::Command};
        // A file with the same path exists, as far as a system can tell.
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), "here").unwrap();
        for text in [dir.path().join("a.txt"), dir.path().to_owned(), "/".into()] {
            let text = text.to_string_lossy().replace('\\', "/");
            let path = at(&format!("/{}", text.trim_start_matches('/')));
            assert!(fs::metadata(&path).is_err() && fs::read(&path).is_err());
            assert!(fs::read_dir(&path).is_err() && fs::canonicalize(&path).is_err());
            assert!(fs::write(&path, "x").is_err() && fs::write(path.join("b"), "x").is_err());
            assert!(fs::create_dir_all(&path).is_err() && fs::remove_file(&path).is_err());
            assert!(fs::rename(&path, dir.path().join("new")).is_err());
            assert!(!path.exists() && !path.is_dir() && !path.is_file());
            assert!(
                std::path::absolute(&path)
                    .map_or(true, |path| path.to_string_lossy().contains('\0'))
            );
            let program = std::env::current_exe().unwrap();
            for mut command in [Command::new(&path), Command::new(&program)] {
                assert!(command.current_dir(&path).spawn().is_err());
            }
            assert!(Command::new(&program).arg(&path).spawn().is_err());
            assert!(Command::new(program).env("AT", &path).spawn().is_err());
        }
        assert_eq!(
            fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "here"
        );
    }

    #[test]
    fn addresses_are_written_as_vs_code_does() {
        for (path, uri) in [
            (
                at("/home/me/ä #1.txt"),
                "vscode-remote://ssh%2Bbox/home/me/%C3%A4%20%231.txt",
            ),
            (at("/C:/a(1)"), "vscode-remote://ssh%2Bbox/c%3A/a%281%29"),
            (at("/"), "vscode-remote://ssh%2Bbox/"),
            (at("/ssh+box"), "vscode-remote://ssh%2Bbox/ssh%2Bbox"),
            (at("/%41"), "vscode-remote://ssh%2Bbox/%2541"),
        ] {
            assert_eq!(super::uri(&path).as_deref(), Some(uri));
            assert_eq!(parse(uri), Some(path));
        }
        assert_eq!(parse("vscode-remote://ssh+box/a?x#y"), Some(at("/a")));
        assert_eq!(parse("vscode-remote://ssh+box"), Some(at("/")));
        for wrong in [
            "file:///a",
            "vscode-remote:///a",
            "vscode-remote://a b/x",
            "vscode-remote://b/%00",
        ] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
        assert_eq!(super::uri(Path::new("/home/me")), None);
    }

    #[test]
    fn people_read_paths_without_the_mark() {
        assert_eq!(label(&at("/c:/work")), "c:/work");
        assert_eq!(label(&at("/home")), "/home");
        assert_eq!(name(&at("/home/a b")), "a b");
        assert_eq!(name(&at("/")), "ssh+box");
    }

    #[test]
    fn names_that_would_lead_elsewhere_are_left_out() {
        for name in ["", ".", "..", "a/b", "a\0b"] {
            assert!(!usable(name), "{name:?}");
        }
        for name in ["a", "a b", ".git", "é"] {
            assert!(usable(name));
            assert_eq!(at("/x").join(name), at(&format!("/x/{name}")));
        }
        for name in ["c:", "c:notes", "a\\b", "\\\\host\\share"] {
            assert_eq!(usable(name), !cfg!(windows), "{name}");
        }
        assert_eq!(path("ssh+box", "/x/c:notes").is_none(), cfg!(windows));
    }

    #[test]
    fn no_message_shows_the_mark() {
        let file = path("test+box", "/a/b.txt").unwrap();
        let text = format!("Could not open {}.", file.display());
        let shown = legible(&text);
        assert!(
            !shown.contains('\0') && shown.contains("test+box"),
            "{shown}"
        );
        assert_eq!(legible("Could not open a.txt."), "Could not open a.txt.");
    }

    #[test]
    fn files_of_the_app_keep_addresses() {
        #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        struct Kept(
            #[serde(with = "written")] PathBuf,
            #[serde(with = "written::maybe")] Option<PathBuf>,
            #[serde(with = "written::list")] Vec<PathBuf>,
        );
        let other = provided::folder("memfs:/x").unwrap();
        let kept = Kept(
            at("/a b"),
            Some("c".into()),
            vec![at("/"), other, "d".into()],
        );
        let text = serde_json::to_string(&kept).unwrap();
        assert_eq!(
            text,
            r#"["vscode-remote://ssh%2Bbox/a%20b","c",["vscode-remote://ssh%2Bbox/","memfs:/x","d"]]"#
        );
        assert_eq!(serde_json::from_str::<Kept>(&text).unwrap(), kept);
    }

    #[test]
    fn a_computer_gets_the_name_from_its_extension() {
        let file = path("test+Named", "/a").unwrap();
        assert_eq!(full_label(&file), "/a [test+Named]");
        call("test+named", "Test: Named");
        assert_eq!(full_label(&file), "/a [Test: Named]");
        assert_eq!(full_label(Path::new("a")), "a");
    }

    #[test]
    fn the_host_gets_addresses() {
        let file = at("/a.txt");
        let mut message = json!({"path": file, "all": [file, "/b", 1], "text": "a\0b"});
        message[file.to_str().unwrap()] = 2.into();
        to_host(&mut message);
        let uri = "vscode-remote://ssh%2Bbox/a.txt";
        let mut wanted = json!({"path": uri, "all": [uri, "/b", 1], "text": "a\0b"});
        wanted[uri] = 2.into();
        assert_eq!(message, wanted);
        let message = json!({"type": "open", "path": uri, "text": uri,
            "edits": [{"paths": [uri, "/b"]}]});
        let message: Value = from_host(message).unwrap();
        let wanted = json!({"type": "open", "path": file, "text": uri,
            "edits": [{"paths": [file, Path::new("/b")]}]});
        assert_eq!(message, wanted);
        let covered = json!({"files": [{"path": uri, "id": uri}, uri]});
        let covered: Value = from_host(covered).unwrap();
        assert_eq!(covered, json!({"files": [{"path": file, "id": uri}, file]}));
    }
}
