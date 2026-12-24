//! Pages and files that a text of a debugger names, such as the lines of a
//! stack trace.
use super::*;
use regex::Regex;
use std::sync::LazyLock;

/// Looking for links in longer lines takes too long.
const LONGEST: usize = 2000;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) enum Target {
    Web(String),
    File(PathBuf, Option<Pos>),
}

pub(in crate::workbench) type Links = Vec<(Range<usize>, Target)>;

static WEB: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?:https?://|www\.)[^\s\x00-\x20\x7f-\x9f"]{2,}[^\s\x00-\x20\x7f-\x9f"')}\],:;.!?]"#,
    )
    .expect("a pattern of this file")
});

static PATH: LazyLock<Regex> = LazyLock::new(|| {
    let part = r"[\w\s.@\-()\[\]{}!#$%^&'`~+=]+";
    let path = if cfg!(windows) {
        format!(r"(?:[a-zA-Z]:|~|\.+)(?:[\\/]{part})+")
    } else {
        format!(r"(?:~|\.+)?(?:/{part})+")
    };
    Regex::new(&format!(r"({path})(?::(?:line\s+)?(\d+))?(?::(\d+))?"))
        .expect("a pattern of this file")
});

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

pub(in crate::workbench) fn find(
    text: &str,
    folder: Option<&Path>,
    is_file: &dyn Fn(&Path) -> bool,
) -> Links {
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
            for hit in PATH.captures_iter(line) {
                let (whole, path) = (hit.get(0).unwrap(), hit.get(1).unwrap());
                let read = readings(path.as_str()).find_map(|part| {
                    let path = absolute(part, folder)?;
                    is_file(&path).then_some((part, path))
                });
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

impl Workbench {
    /// Links in a text of the program that runs.
    pub(in crate::workbench) fn debug_links(&self, text: &str) -> Links {
        find(text, Some(&self.workspace.root), &|path| path.is_file())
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
            // Anyone can write an address into a text, so the user sees it first.
            Target::Web(url) => {
                let answers = ["Cancel", "Open Link"];
                let question = "Open this link in your browser?";
                let answer = window.prompt(PromptLevel::Info, question, Some(url), &answers, cx);
                let url = url.clone();
                cx.spawn(async move |_, cx| {
                    if matches!(answer.await, Ok(1)) {
                        cx.update(|cx| crate::external::open(&url, cx));
                    }
                })
                .detach();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(text: &str, files: &[&str]) -> Vec<(String, Target)> {
        let folder = Path::new(if cfg!(windows) { "C:\\work" } else { "/work" });
        let is_file = |path: &Path| files.iter().any(|file| path == Path::new(file));
        find(text, Some(folder), &is_file)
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
}
