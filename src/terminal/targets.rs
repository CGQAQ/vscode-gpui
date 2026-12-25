//! Which of the texts that look like links lead somewhere. Paths have to
//! exist, seen from the folder where their command ran.
use super::{
    far,
    paths::{self, Place, split_place},
};
use regex::Regex;
use std::{
    ops::Range,
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};

/// The first part of addresses that can be opened without a question.
pub const SCHEMES: [&str; 6] = [
    "file",
    "http",
    "https",
    "mailto",
    "vscode",
    "vscode-insiders",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    File(PathBuf, Option<Place>),
    Folder(PathBuf),
    Address(String),
    /// An address that a program put behind other text.
    Anchor(String),
    /// Something to look for in the workspace, and the line it is in.
    Word(String, String),
}

/// A line of output and where it comes from.
#[derive(Clone, Debug, Default)]
pub(super) struct Ask {
    pub text: String,
    /// Parts that look different from each other.
    pub parts: Vec<Range<usize>>,
    /// The nearest line above that can name a file for this one.
    pub above: Option<String>,
    /// Where the command ran, if the shell tells.
    pub folder: Option<String>,
    /// Where the shell started.
    pub start: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub files: bool,
    pub separators: String,
    pub windows: bool,
    /// The paths belong to another computer.
    pub there: Option<far::Place>,
}

pub(super) type Hit = (Range<usize>, Target);

/// Longer lines are not searched for paths, and longer paths not looked up.
const LINE: usize = 2000;
const PATH: usize = 1024;
/// No line has more links to files than this.
const MOST: usize = 10;

/// Lines of ripgrep and ESLint that only tell a place in the file above.
static BELOW: LazyLock<Regex> = LazyLock::new(|| Regex::new("^ *([0-9]+):([0-9]+)?").unwrap());
static HUNK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(@@ .+ \+([0-9]+),([0-9]+) @@)").unwrap());
static NEW_SIDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\+\+\+ b/(.+)").unwrap());
static NUMBERED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*[0-9]").unwrap());

/// Lines that need one above them, which names their file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Above {
    Heading,
    Diff,
}

impl Above {
    pub fn of(text: &str) -> Option<Self> {
        if BELOW.is_match(text) {
            return Some(Self::Heading);
        }
        HUNK.is_match(text).then_some(Self::Diff)
    }

    /// The name, if it is in this line.
    pub fn name(self, line: &str) -> Option<String> {
        match self {
            Self::Heading => (!NUMBERED.is_match(line)).then(|| line.to_owned()),
            Self::Diff => Some(NEW_SIDE.captures(line)?[1].to_owned()),
        }
    }
}

/// Forms of paths with blanks. Each has the link and its path.
static BLANKS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r#"^ *File (?<link>"(?<path>.+)"(?:, line (?<line>[0-9]+))?)"#,
        r"^ +FILE +(?<link>(?<path>.+))",
        r"^(?<link>(?<path>.+?)\((?<line>[0-9]+)(?:, ?(?<column>[0-9]+))?\)) ?:",
        r"^(?<link>(?<path>.+?):(?<line>[0-9]+)(?::(?<column>[0-9]+))?) ?:",
        r"^(?:PS\s+)?(?<link>(?<path>[^>]+))>",
        r"^ *(?<link>(?<path>.+))",
    ]
    .map(|form| Regex::new(form).unwrap())
    .into()
});

impl Ask {
    /// All links of the line, those that count more first.
    pub fn links(&self, look: impl Fn(&Path) -> Option<bool>) -> Vec<Hit> {
        let mut hits = vec![];
        if self.files && !self.text.is_empty() && self.text.len() <= LINE {
            hits.extend(self.below(&look));
            hits.extend(self.local(&look));
        }
        hits.extend(self.addresses(&look));
        if self.text.len() <= LINE {
            let words = paths::words(&self.text, &self.separators).into_iter();
            hits.extend(words.map(|word| {
                let text = self.text[word.clone()].to_owned();
                (word, Target::Word(text, self.text.clone()))
            }));
        }
        hits
    }

    fn below(&self, look: &impl Fn(&Path) -> Option<bool>) -> Option<Hit> {
        let above = self.above.as_deref()?;
        let number = |text: &str| text.parse().unwrap_or(1);
        let (range, place) = if let Some(found) = BELOW.captures(&self.text) {
            let place = Place {
                line: number(&found[1]),
                column: found.get(2).map(|column| number(column.as_str())),
                ..Default::default()
            };
            (0..self.text.len(), place)
        } else {
            let found = HUNK.captures(&self.text)?;
            let line = number(&found[2]);
            let place = Place {
                line,
                end_line: Some(line + number(&found[3])),
                ..Default::default()
            };
            (found.get(1)?.range(), place)
        };
        Some((range, self.resolve(above, look)?.at(Some(place))))
    }

    fn local(&self, look: &impl Fn(&Path) -> Option<bool>) -> Vec<Hit> {
        let mut hits = vec![];
        for found in paths::paths(&self.text, self.windows)
            .into_iter()
            .take(MOST)
        {
            let path = &self.text[found.path.clone()];
            if path.len() > PATH {
                continue;
            }
            let hit = self.candidates(path).into_iter().find_map(|candidate| {
                // Punctuation can belong to the text around.
                let ends = ['[', ']', '"', '\'', '.'];
                let mut shorter = candidate.as_str();
                loop {
                    if let Some(target) = self.resolve(shorter, look) {
                        return Some((target, candidate.len() - shorter.len()));
                    }
                    shorter = shorter.strip_suffix(ends)?;
                }
            });
            let Some((target, cut)) = hit else {
                continue;
            };
            let mut whole = found.whole.clone();
            if found.place.is_none() {
                whole.end -= cut;
            }
            hits.push((whole, target.at(found.place)));
        }
        if !hits.is_empty() {
            return hits;
        }
        for form in BLANKS.iter() {
            let Some(found) = form.captures(&self.text) else {
                continue;
            };
            let (link, path) = (&found["link"], &found["path"]);
            if link.len() > PATH {
                continue;
            }
            let number = |name| found.name(name)?.as_str().parse().ok();
            let place = number("line").map(|line| Place {
                line,
                column: number("column"),
                ..Default::default()
            });
            let place = place.or_else(|| split_place(path).1);
            if let Some(target) = self.resolve(path, look) {
                let range = found.name("link").unwrap().range();
                hits.push((range, target.at(place)));
            }
        }
        if hits.is_empty() {
            for part in self.parts.iter().take(MOST) {
                let text = &self.text[part.clone()];
                if let Some(target) = self.resolve(text, look) {
                    hits.push((part.clone(), target.at(split_place(text).1)));
                }
            }
        }
        hits
    }

    fn addresses(&self, look: &impl Fn(&Path) -> Option<bool>) -> Vec<Hit> {
        let found = paths::addresses(&self.text).into_iter();
        let links = found.filter_map(|range| {
            let text = &self.text[range.clone()];
            if !text.get(..5)?.eq_ignore_ascii_case("file:") {
                return Some((range, Target::Address(text.to_owned())));
            }
            let (address, place) = split_place(text);
            let target = self.resolve(address, look)?;
            Some((range, target.at(place)))
        });
        links.collect()
    }

    /// The paths that a relative one can mean. A program that runs in
    /// `a/common` can print `common/file` for a file beside it.
    fn candidates(&self, path: &str) -> Vec<String> {
        let whole = path.starts_with('~') || path.starts_with("file://") || self.absolute(path);
        if whole {
            return vec![path.to_owned()];
        }
        let Some(folder) = self.folder.as_deref() else {
            let mut inner = path;
            while let Some(rest) = inner
                .strip_prefix("..")
                .and_then(|p| p.strip_prefix(SLASHES))
            {
                inner = rest;
            }
            let mut all = vec![path.to_owned()];
            all.extend((inner != path).then(|| inner.to_owned()));
            return all;
        };
        let slash = if self.windows { '\\' } else { '/' };
        let folder = folder.trim_end_matches(SLASHES);
        let mut all = vec![];
        let mut parts = path;
        for name in folder.rsplit(SLASHES) {
            all.push(format!("{folder}{slash}{parts}"));
            match parts
                .strip_prefix(name)
                .and_then(|p| p.strip_prefix(SLASHES))
            {
                Some(rest) if !name.is_empty() => parts = rest,
                _ => break,
            }
        }
        all
    }

    fn absolute(&self, path: &str) -> bool {
        path.starts_with(SLASHES) && (!self.windows || path.starts_with('/') || path.len() > 1)
            || self.windows && drive(path).is_some()
    }

    /// The links of the text, with a look at the disk of the right computer.
    pub fn find(&self) -> Vec<Hit> {
        let Some(place) = &self.there else {
            return self.links(on_disk);
        };
        let links = self.links(|path| place.look(path)).into_iter();
        let links = links.filter_map(|(part, target)| Some((part, target.there(place)?)));
        links.collect()
    }

    fn resolve_anywhere(&self, text: &str) -> Option<Target> {
        match &self.there {
            None => self.resolve(text, &on_disk),
            Some(place) => {
                let target = self.resolve(text, &|path: &Path| place.look(path))?;
                target.there(place)
            }
        }
    }

    /// The path in an address of a file.
    fn in_address(&self, inside: &str) -> Option<PathBuf> {
        if self.there.is_some() {
            let path = percent_encoding::percent_decode_str(inside);
            let path = path.decode_utf8().ok()?;
            let bare = path.trim_start_matches('/');
            let path = if drive(bare).is_some() { bare } else { &path };
            return Some(path.into());
        }
        let address = url::Url::parse(&format!("file://{inside}")).ok()?;
        address.to_file_path().ok()
    }

    /// The file or folder that a text names, with or without a place.
    pub fn resolve(&self, text: &str, look: &impl Fn(&Path) -> Option<bool>) -> Option<Target> {
        let (path, _) = split_place(text);
        if path.starts_with("file:") {
            // `ls` writes the name of the computer.
            let mut inside = url::Url::parse(path).ok()?.path().to_owned();
            // A drive alone is the folder where a program is on it.
            if inside.ends_with(':') {
                inside.push('/');
            }
            let path = self.in_address(&inside);
            // Without a drive, it is the one where the shell started.
            let path = path.or_else(|| {
                let path = percent_encoding::percent_decode_str(&inside);
                let path = path.decode_utf8().ok().filter(|_| self.windows)?;
                self.windows_path(&path)
            });
            return found(path?, look);
        }
        // Questions are no part of a path, but of some forms on Windows.
        let from = if path.starts_with(r"\\?\") { 4 } else { 0 };
        let end = path[from..].find('?').map_or(path.len(), |at| from + at);
        let path = &path[..end];
        if path.trim().is_empty() {
            return None;
        }
        if let Some(rest) = path.strip_prefix('~') {
            let rest = rest.trim_start_matches(SLASHES);
            return found(self.home.as_ref()?.join(rest), look);
        }
        if self.windows {
            return found(self.windows_path(path)?, look);
        }
        let path = Path::new(path);
        if path.is_absolute() || path.starts_with("/") {
            return found(path.to_owned(), look);
        }
        found(self.start.as_ref()?.join(path), look)
    }

    fn windows_path(&self, path: &str) -> Option<PathBuf> {
        let path = path.strip_prefix(r"\\?\").unwrap_or(path);
        // The drives of Windows in the shells of Linux.
        if let Some(rest) = path.strip_prefix("/mnt/") {
            let mut letters = rest.chars();
            let letter = letters.next().filter(char::is_ascii_alphabetic)?;
            let rest = letters.as_str();
            if rest.is_empty() || rest.starts_with('/') {
                return Some(PathBuf::from(format!(
                    "{letter}:\\{}",
                    rest.trim_start_matches('/')
                )));
            }
        }
        if drive(path).is_some() {
            return Some(PathBuf::from(path));
        }
        if path.len() == 2 && path.ends_with(':') {
            return None;
        }
        let mut slashes = path.chars().take_while(|ch| SLASHES.contains(ch));
        if slashes.by_ref().nth(1).is_some() {
            // A look at another computer would sign in there.
            let linux = path[2..].to_ascii_lowercase();
            let linux = linux.starts_with("wsl$") || linux.starts_with("wsl.localhost");
            return linux.then(|| PathBuf::from(path.replace('/', "\\")));
        }
        // One backslash at the start does not make a path whole.
        Some(self.start.as_ref()?.join(path.trim_start_matches('\\')))
    }
}

const SLASHES: [char; 2] = ['/', '\\'];

fn drive(path: &str) -> Option<char> {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    let mut letters = path.chars();
    let letter = letters.next().filter(char::is_ascii_alphabetic)?;
    let rest = letters.as_str().strip_prefix(':')?;
    rest.starts_with(SLASHES).then_some(letter)
}

fn found(path: PathBuf, look: &impl Fn(&Path) -> Option<bool>) -> Option<Target> {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                plain.pop();
            }
            part => plain.push(part),
        }
    }
    let folder = look(&plain)?;
    Some(match folder {
        true => Target::Folder(plain),
        false => Target::File(plain, None),
    })
}

impl Target {
    fn at(self, place: Option<Place>) -> Self {
        match self {
            Self::File(path, _) => Self::File(path, place),
            other => other,
        }
    }

    /// The same on another computer.
    fn there(self, place: &far::Place) -> Option<Self> {
        Some(match self {
            Self::File(path, at) => Self::File(place.path(&path)?, at),
            Self::Folder(path) => Self::Folder(place.path(&path)?),
            other => other,
        })
    }

    /// What an address of a file leads to, if that exists. `root` is on the
    /// computer of the terminal.
    pub fn of_address(address: &str, root: &Path) -> Option<Self> {
        static LINE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new("#L([0-9]+)(?:,([0-9]+))?(?:-.*)?$").unwrap());
        let there = far::Place::of(root);
        let ask = Ask {
            windows: there.as_ref().map_or(cfg!(windows), |place| place.windows),
            there,
            ..Default::default()
        };
        if let Some(found) = LINE.captures(address) {
            let place = Place {
                line: found[1].parse().ok()?,
                column: found.get(2).and_then(|column| column.as_str().parse().ok()),
                ..Default::default()
            };
            let file = &address[..found.get(0)?.start()];
            return Some(ask.resolve_anywhere(file)?.at(Some(place)));
        }
        let place = split_place(address).1;
        Some(ask.resolve_anywhere(address)?.at(place))
    }

    /// What a path leads to, seen from a folder. That can be a name from the
    /// output, so other computers are left alone too.
    pub fn of_path(path: &str, folder: &Path) -> Option<Self> {
        let there = far::Place::of(folder);
        let ask = Ask {
            folder: Some(crate::remote::label(folder)),
            home: std::env::home_dir().filter(|_| there.is_none()),
            windows: there.as_ref().map_or(cfg!(windows), |place| place.windows),
            there,
            ..Default::default()
        };
        let mut paths = ask.candidates(path).into_iter();
        paths.find_map(|path| ask.resolve_anywhere(&path))
    }

    /// Whether to show it before someone asks for links. Any word is one.
    pub fn sure(&self) -> bool {
        !matches!(self, Self::Word(..))
    }
}

/// What is on the disk: a folder, something else, or nothing.
pub(super) fn on_disk(path: &Path) -> Option<bool> {
    Some(std::fs::metadata(path).ok()?.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(text: &str) -> Ask {
        Ask {
            text: text.into(),
            start: Some("/work".into()),
            home: Some("/home/me".into()),
            files: true,
            separators: " ".into(),
            ..Default::default()
        }
    }

    /// The links to files and folders if there are only these paths. Folders
    /// end with a slash.
    fn hits(ask: &Ask, disk: &[&str]) -> Vec<(String, Target)> {
        let look = |path: &Path| {
            let path = path.to_string_lossy().replace('\\', "/");
            if disk.contains(&path.as_str()) {
                return Some(false);
            }
            disk.contains(&format!("{path}/").as_str()).then_some(true)
        };
        let hits = ask
            .links(look)
            .into_iter()
            .filter(|(_, target)| target.sure());
        hits.map(|(range, target)| (ask.text[range].to_owned(), target))
            .collect()
    }

    fn file(path: &str, place: Option<(u32, Option<u32>)>) -> Target {
        let place = place.map(|(line, column)| Place {
            line,
            column,
            ..Default::default()
        });
        Target::File(path.into(), place)
    }

    #[test]
    fn only_what_exists_is_a_link() {
        let disk = ["/work/src/a.rs", "/work/src/", "/home/me/b", "/etc/c.txt"];
        let line = "src/a.rs:3:4 src/none.rs ./src ~/b /etc/c.txt.";
        let found = hits(&ask(line), &disk);
        let expected = [
            ("src/a.rs:3:4", file("/work/src/a.rs", Some((3, Some(4))))),
            ("./src", Target::Folder("/work/src".into())),
            ("~/b", file("/home/me/b", None)),
            ("/etc/c.txt", file("/etc/c.txt", None)),
        ];
        assert_eq!(
            found,
            expected.map(|(text, target)| (text.to_owned(), target))
        );
        let mut off = ask(line);
        off.files = false;
        assert!(hits(&off, &disk).is_empty());
    }

    #[test]
    fn the_folder_of_a_command_comes_first() {
        let mut ask = ask("common/file ../x/y");
        let disk = ["/home/common/file", "/home/x/y", "/work/x/y"];
        ask.folder = Some("/home/common".into());
        let found = hits(&ask, &disk);
        assert_eq!(found[0].1, file("/home/common/file", None));
        assert_eq!(found[1].1, file("/home/x/y", None));
        // Without a folder, dots in front may be wrong.
        ask.folder = None;
        assert_eq!(
            hits(&ask, &disk),
            [("../x/y".into(), file("/work/x/y", None))]
        );
    }

    #[test]
    fn paths_with_blanks_need_a_known_form() {
        let disk = ["/work/a b.rs", "/work/c d/"];
        let found = |line: &str| hits(&ask(line), &disk);
        let at = |place| file("/work/a b.rs", place);
        let python = "  File \"a b.rs\", line 3";
        assert_eq!(
            found(python),
            [("\"a b.rs\", line 3".into(), at(Some((3, None))))]
        );
        let clang = "a b.rs:3:4: error: no";
        assert_eq!(
            found(clang),
            [("a b.rs:3:4".into(), at(Some((3, Some(4)))))]
        );
        let visual = "a b.rs(3,4) : error";
        assert_eq!(
            found(visual)[0],
            ("a b.rs(3,4)".into(), at(Some((3, Some(4)))))
        );
        assert_eq!(found("PS c d> ls")[0].1, Target::Folder("/work/c d".into()));
        assert_eq!(found("  a b.rs"), [("a b.rs".into(), at(None))]);
        let mut parts = ask("see a b.rs now");
        parts.parts = vec![0..4, 4..10, 10..14];
        assert_eq!(hits(&parts, &disk), [("a b.rs".into(), at(None))]);
    }

    #[test]
    fn lines_with_numbers_belong_to_the_file_above() {
        let disk = ["/work/src/a.rs"];
        let mut rg = ask("16:4 let x");
        assert_eq!(Above::of("16:4 let x"), Some(Above::Heading));
        assert_eq!(Above::of("16: let x"), Some(Above::Heading));
        assert_eq!(Above::Heading.name("3:x"), None);
        rg.above = Above::Heading.name("src/a.rs");
        let place = file("/work/src/a.rs", Some((16, Some(4))));
        assert_eq!(hits(&rg, &disk)[0], ("16:4 let x".into(), place));
        let mut diff = ask("@@ -8,11 +9,12 @@ fn x");
        assert_eq!(Above::of(&diff.text), Some(Above::Diff));
        assert_eq!(Above::Diff.name("--- a/src/a.rs"), None);
        diff.above = Above::Diff.name("+++ b/src/a.rs");
        let (text, target) = hits(&diff, &disk).remove(0);
        assert_eq!(text, "@@ -8,11 +9,12 @@");
        let Target::File(_, Some(place)) = target else {
            panic!("no file");
        };
        assert_eq!((place.line, place.end_line), (9, Some(21)));
        assert_eq!(Above::of("plain"), None);
    }

    #[test]
    fn addresses_of_files_can_have_a_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a b.txt");
        std::fs::write(&path, "").unwrap();
        let address = String::from(url::Url::from_file_path(&path).unwrap());
        let here = dir.path();
        let line = |line, column| {
            let place = Place {
                line,
                column,
                ..Default::default()
            };
            Some(Target::File(path.clone(), Some(place)))
        };
        let plain = Some(Target::File(path.clone(), None));
        assert_eq!(Target::of_address(&address, here), plain);
        assert_eq!(
            Target::of_address(&format!("{address}#L3"), here),
            line(3, None)
        );
        assert_eq!(
            Target::of_address(&format!("{address}#L3,4-L5,1"), here),
            line(3, Some(4))
        );
        assert_eq!(
            Target::of_address(&format!("{address}:7"), here),
            line(7, None)
        );
        assert_eq!(Target::of_address(&format!("{address}x"), here), None);
        assert_eq!(Target::of_path("a b.txt", dir.path()), plain);
        assert_eq!(Target::of_path("a b.txt", Path::new("/none")), None);
    }

    #[test]
    fn addresses_and_words_need_nothing_on_the_disk() {
        let ask = ask("see https://a.b/c. now");
        let all = ask.links(|_| None);
        assert_eq!(all[0], (4..17, Target::Address("https://a.b/c".into())));
        let words: Vec<_> = all[1..]
            .iter()
            .map(|(range, _)| &ask.text[range.clone()])
            .collect();
        assert_eq!(words, ["see", "https://a.b/c.", "now"]);
        assert!(all[0].1.sure() && !all[1].1.sure());
    }

    #[test]
    fn windows_has_drives_and_other_computers() {
        let mut ask = ask("");
        ask.windows = true;
        ask.start = Some("C:\\work".into());
        let path = |text: &str| {
            let path = ask.windows_path(text)?;
            Some(path.to_string_lossy().replace('/', "\\"))
        };
        assert_eq!(path("C:/a\\b").unwrap(), "C:\\a\\b");
        assert_eq!(path(r"\\?\C:\a").unwrap(), "C:\\a");
        assert_eq!(path("/mnt/d/x y").unwrap(), "d:\\x y");
        assert_eq!(path("/mnt/data").map(|p| p.contains("mnt")), Some(true));
        assert_eq!(path(r"\\server\share\x"), None);
        assert_eq!(path("//server/share"), None);
        assert_eq!(path("//wsl$/Ubuntu/x").unwrap(), r"\\wsl$\Ubuntu\x");
        assert!(drive("https://a").is_none() && drive("c:x").is_none());
        ask.folder = Some("C:\\work\\src".into());
        assert_eq!(ask.candidates("a.rs"), ["C:\\work\\src\\a.rs"]);
        let both = ["C:\\work\\src\\src/a.rs", "C:\\work\\src\\a.rs"];
        assert_eq!(ask.candidates("src/a.rs"), both);
        assert_eq!(ask.candidates("D:\\a.rs"), ["D:\\a.rs"]);
    }
}
