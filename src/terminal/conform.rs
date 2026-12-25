//! What a terminal of VS Code finds in its lines, compared with the app.
//! `node scripts/conform-functions.mjs terminal` writes the examples.
use super::{
    paths::words,
    targets::{Above, Ask, Target},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use std::{collections::HashMap, path::Path};

type Place = [Option<u32>; 4];

#[derive(Debug, Deserialize, PartialEq)]
struct Link(usize, usize, String, String, Option<Place>);

pub fn examples<T: DeserializeOwned>(name: &str) -> Vec<T> {
    let all: Value = serde_json::from_str(include_str!("conform/terminal.json")).unwrap();
    serde_json::from_value(all[name].clone()).unwrap()
}

/// With slashes, and without the drive.
fn plain(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    let path = path.trim_start_matches("C:").trim_start_matches("c:");
    match path.trim_end_matches('/') {
        "" => "/".into(),
        path => path.into(),
    }
}

pub const SYSTEM: &str = if cfg!(windows) { "windows" } else { "unix" };

#[test]
fn lines_have_the_same_links() {
    let world: Vec<String> = examples("world");
    let world: HashMap<_, _> = (world.iter())
        .map(|path| (plain(Path::new(path)), path.ends_with('/')))
        .collect();
    let native = |path: &str| match cfg!(windows) {
        true => format!("C:{}", path.replace('/', "\\")),
        false => path.to_owned(),
    };
    type Row = (String, Option<String>, Option<String>, Vec<Link>);
    for (text, above, folder, mut expected) in examples::<Row>(&format!("links {SYSTEM}")) {
        let kind = Above::of(&text);
        let ask = Ask {
            above: above.and_then(|line| kind?.name(&line)),
            folder: folder.as_deref().map(native),
            start: Some(native("/work").into()),
            home: Some(native("/home/me").into()),
            files: true,
            separators: " ".into(),
            windows: cfg!(windows),
            text,
            ..Default::default()
        };
        let mut found: Vec<Link> = vec![];
        for (range, target) in ask.links(|path| world.get(&plain(path)).copied()) {
            let (kind, name, place) = match target {
                Target::File(path, place) => {
                    let place =
                        place.map(|at| [Some(at.line), at.column, at.end_line, at.end_column]);
                    ("file", plain(&path), place)
                }
                Target::Folder(path) => ("folder", plain(&path), None),
                Target::Address(address) => ("address", address, None),
                Target::Anchor(_) | Target::Word(..) => continue,
            };
            let unit = |at: usize| ask.text[..at].encode_utf16().count();
            let (start, end) = (unit(range.start), unit(range.end));
            if !found.iter().any(|link| link.0 < end && start < link.1) {
                found.push(Link(start, end, kind.into(), name, place));
            }
        }
        found.sort_by_key(|link| link.0);
        // Without a column, a link goes to the start of its line.
        for link in found.iter_mut().chain(&mut expected) {
            if let Some([_, column @ None, ..]) = &mut link.4 {
                *column = Some(1);
            }
        }
        assert_eq!(found, expected, "{:?} below {:?}", ask.text, ask.above);
    }
}

#[test]
fn lines_have_the_same_words() {
    for (text, expected) in examples::<(String, Vec<(String, String)>)>("words") {
        let words = words(&text, " ()[]{}',\"`─‘’“”|").into_iter();
        let expected = expected.iter().map(|(word, _)| word.as_str());
        assert!(words.map(|range| &text[range]).eq(expected), "{text:?}");
    }
}
