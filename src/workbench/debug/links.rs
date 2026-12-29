//! Pages and files that a text of a debugger names, such as the lines of a
//! stack trace.
use super::*;
use regex::Regex;
use std::{rc::Rc, sync::LazyLock};

/// Looking for links in longer lines takes too long.
const LONGEST: usize = 2000;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) enum Target {
    Web(String),
    File(PathBuf, Option<Pos>),
    /// The debugger knows where the value is. Without a session it is the one in front.
    Value(Option<String>, i64),
}

pub(in crate::workbench) type Links = Vec<(Range<usize>, Target)>;

static WEB: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?:https?://|www\.)[^\s\x00-\x20\x7f-\x9f"]{2,}[^\s\x00-\x20\x7f-\x9f"')}\],:;.!?]"#,
    )
    .expect("a pattern of this file")
});

static WINDOWS: LazyLock<Regex> = LazyLock::new(|| paths(r"(?:[a-zA-Z]:|~|\.+)(?:[\\/]PART)+"));
static OTHERS: LazyLock<Regex> = LazyLock::new(|| paths(r"(?:~|\.+)?(?:/PART)+"));

fn paths(path: &str) -> Regex {
    let path = path.replace("PART", r"[\w\s.@\-()\[\]{}!#$%^&'`~+=]+");
    Regex::new(&format!(r"({path})(?::(?:line\s+)?(\d+))?(?::(\d+))?"))
        .expect("a pattern of this file")
}

/// The ways to read a match, from the longest one. A path can have spaces and
/// brackets, and so can the text after it.
fn readings(path: &str) -> impl Iterator<Item = &str> {
    let ends = path
        .char_indices()
        .rev()
        .filter(|(_, c)| c.is_whitespace() || matches!(c, ')' | ']' | '}' | '\''))
        .map(|(end, _)| end);
    std::iter::once(path.len())
        .chain(ends)
        .map(|end| path[..end].trim_end())
        .take(12)
}

/// A dot stands for the folder and a tilde for the home of the user.
fn absolute(path: &str, folder: Option<&Path>) -> Option<PathBuf> {
    if path.starts_with("//") {
        return None;
    }
    Some(match path.as_bytes().first()? {
        b'~' => std::env::home_dir()?.join(path[1..].trim_start_matches(['/', '\\'])),
        b'.' => folder?.join(path),
        _ => PathBuf::from(path),
    })
}

/// `file` knows the files that there are, by a path as it stands in the text.
pub(super) fn find(
    text: &str,
    windows: bool,
    file: &mut dyn FnMut(&str) -> Option<PathBuf>,
) -> Links {
    let paths = if windows { &*WINDOWS } else { &*OTHERS };
    let mut found = Links::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        if line.len() <= LONGEST {
            for hit in WEB.find_iter(line) {
                let url = match hit.as_str() {
                    short if short.len() > 4 && short[..4].eq_ignore_ascii_case("www.") => {
                        format!("https://{short}")
                    }
                    url => url.to_owned(),
                };
                found.push((start + hit.start()..start + hit.end(), Target::Web(url)));
            }
            for hit in paths.captures_iter(line) {
                let (whole, path) = (hit.get(0).unwrap(), hit.get(1).unwrap());
                let read = readings(path.as_str()).find_map(|part| Some((part, file(part)?)));
                let Some((part, file)) = read else {
                    continue;
                };
                let is_whole = part.len() == path.len();
                let number = |group| {
                    let digits = hit.get(group).filter(|_| is_whole)?;
                    digits.as_str().parse::<usize>().ok()
                };
                let place = number(2).filter(|line| *line > 0).map(|line| Pos {
                    line: line - 1,
                    character: number(3).unwrap_or(1).saturating_sub(1),
                });
                let end = if is_whole {
                    whole.end()
                } else {
                    path.start() + part.len()
                };
                let range = start + path.start()..start + end;
                let overlaps = |(old, _): &(Range<usize>, Target)| {
                    old.start < range.end && range.start < old.end
                };
                if !found.iter().any(overlaps) {
                    found.push((range, Target::File(file, place)));
                }
            }
        }
        start += line.len();
    }
    found.sort_by_key(|(range, _)| range.start);
    found
}

/// What has no link of its own leads to the place of the value.
pub(in crate::workbench) fn fill(links: &Links, length: usize, target: &Target) -> Links {
    let mut all = Links::new();
    let mut end = 0;
    for (range, own) in links {
        if end < range.start {
            all.push((end..range.start, target.clone()));
        }
        all.push((range.clone(), own.clone()));
        end = range.end;
    }
    if end < length {
        all.push((end..length, target.clone()));
    }
    all
}

impl Workbench {
    /// Links in the text of a value, and the one to the place of the value.
    pub(in crate::workbench) fn value_links(
        &self,
        text: &str,
        location: Option<i64>,
        session: Option<&str>,
    ) -> Rc<Links> {
        let known = self.debug.value_links.borrow().get(text).cloned();
        let links = known.unwrap_or_else(|| {
            let (links, all) = self.debug_links(text);
            let links = Rc::new(links);
            if all {
                let mut known = self.debug.value_links.borrow_mut();
                known.insert(text.to_owned(), links.clone());
            }
            links
        });
        match location {
            Some(id) => {
                let target = Target::Value(session.map(str::to_owned), id);
                Rc::new(fill(&links, text.len(), &target))
            }
            None => links,
        }
    }

    /// Links in a text of the program that runs, and whether that are all. On
    /// another computer some files are not known at first.
    pub(in crate::workbench) fn debug_links(&self, text: &str) -> (Links, bool) {
        if self.is_off_disk() {
            return self.links_there(text);
        }
        let root = Some(&*self.workspace.root);
        let mut file = |text: &str| absolute(text, root).filter(|path| path.is_file());
        (find(text, cfg!(windows), &mut file), true)
    }

    pub(in crate::workbench) fn open_debug_link(
        &mut self,
        target: &Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            Target::File(path, place) => {
                self.open_file(path, *place, window, cx);
            }
            Target::Value(session, id) => self.send(json!({
                "type":"debug", "action":"locate", "session":session, "id":id,
            })),
            // Anyone can write an address into a text.
            Target::Web(url) => {
                if self.opens_port(url, window, cx) {
                    return;
                }
                // One for this computer can have a tab here.
                let from = sites::From::Elsewhere;
                self.open_page(url, from, false, window, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(text: &str, files: &[&str]) -> Vec<(String, Target)> {
        let folder = Path::new(if cfg!(windows) { "C:\\work" } else { "/work" });
        let is_file = |path: &PathBuf| files.iter().any(|file| path == Path::new(file));
        let mut file = |text: &str| absolute(text, Some(folder)).filter(is_file);
        find(text, cfg!(windows), &mut file)
            .into_iter()
            .map(|(range, target)| (text[range].to_owned(), target))
            .collect()
    }

    fn at(line: usize, character: usize) -> Option<Pos> {
        Some(Pos { line, character })
    }

    #[test]
    fn a_stack_trace_names_pages_and_the_places_of_files_that_exist() {
        let file = if cfg!(windows) {
            "C:\\work\\my app\\main (1).js"
        } else {
            "/work/my app/main (1).js"
        };
        let text = format!(
            "Error: no\n  at run ({file}:12:3)\n  at {file}:line 7\n  at gone ({file}x:1)\n  at www.example.com/a, then (https://x.dev/b)."
        );
        let target = |place| Target::File(file.into(), place);
        assert_eq!(
            named(&text, &[file]),
            [
                (format!("{file}:12:3"), target(at(11, 2))),
                (format!("{file}:line 7"), target(at(6, 0))),
                (
                    "www.example.com/a".into(),
                    Target::Web("https://www.example.com/a".into())
                ),
                (
                    "https://x.dev/b".into(),
                    Target::Web("https://x.dev/b".into())
                ),
            ]
        );
    }

    #[test]
    fn a_path_ends_where_the_file_does_and_a_dot_is_the_folder() {
        let (long, file) = if cfg!(windows) {
            ("C:\\work\\a.js (in main) here", "C:\\work\\a.js")
        } else {
            ("/work/a.js (in main) here", "/work/a.js")
        };
        let target = Target::File(file.into(), None);
        assert_eq!(named(long, &[file]), [(file.to_owned(), target)]);
        let near = Path::new(if cfg!(windows) { "C:\\work" } else { "/work" }).join("./a.js");
        assert_eq!(
            named("see ./a.js:3", &[near.to_str().unwrap()]),
            [("./a.js:3".to_owned(), Target::File(near, at(2, 0)))]
        );
        assert_eq!(named("ftp://host/a.js", &[]), []);
    }

    #[test]
    fn the_rest_of_a_value_leads_to_its_place() {
        let web = |range| (range, Target::Web("https://x.dev".into()));
        let value = |range| (range, Target::Value(None, 4));
        let target = Target::Value(None, 4);
        assert_eq!(fill(&vec![], 5, &target), [value(0..5)]);
        assert_eq!(fill(&vec![], 0, &target), []);
        let links = vec![web(2..4), web(4..6)];
        let all = [value(0..2), web(2..4), web(4..6), value(6..9)];
        assert_eq!(fill(&links, 9, &target), all);
        assert_eq!(fill(&vec![web(0..3)], 3, &target), [web(0..3)]);
    }

    #[test]
    fn a_path_follows_the_system_of_its_computer() {
        let found = |windows| {
            let mut seen = vec![];
            find("at C:\\a.js:3 or /b.js:4", windows, &mut |text| {
                seen.push(text.to_owned());
                None
            });
            seen
        };
        assert!(found(true).contains(&"C:\\a.js".to_owned()));
        assert!(!found(true).contains(&"/b.js".to_owned()));
        assert!(found(false).contains(&"/b.js".to_owned()));
    }
}
