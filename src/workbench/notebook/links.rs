//! Places in a printed text that open something: pages, files, and the line
//! of a cell or a file where an error came from.
use super::*;
use regex::Regex;
use std::{ops::Range, sync::LazyLock};

/// Looking for links in longer lines takes too long.
const LONGEST: usize = 2000;
const MOST: usize = 500;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Target {
    Web(String),
    /// A line and a column count from one.
    File(String, Option<(u32, u32)>),
    /// The cell that ran as the nth one, and a line of it.
    Cell(u64, Option<u32>),
}

pub(super) type Links = Vec<(Range<usize>, Target)>;

fn regex(source: &str) -> Regex {
    Regex::new(source).expect("a pattern of this file")
}

static WEB: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r#"(?i)(?:https?://|www\.)[^\s\x00-\x20\x7f-\x9f"]{2,}[^\s\x00-\x20\x7f-\x9f"')}\],:;.!?]"#,
    )
});

/// Absolute paths, and those that start in the folder or the home of the user.
static PATH: LazyLock<Regex> = LazyLock::new(|| {
    regex(if cfg!(windows) {
        r"(?m)(?:^|\s)((?:[a-zA-Z]:|[~.])(?:[\\/][\w.-]*)+)(?::(\d+))?(?::(\d+))?"
    } else {
        r"(?m)(?:^|\s)([~.]?(?:/[\w.-]*)+)(?::(\d+))?(?::(\d+))?"
    })
});

static STACK_FILE: LazyLock<Regex> = LazyLock::new(|| regex(r"File\s+(.+):(\d+)"));
static STACK_CELL: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^\s*Cell\s*In\s*\[(\d+)\][\s,]+(line (\d+))"));
static STACK_INPUT: LazyLock<Regex> = LazyLock::new(|| regex(r"Input\s+(In\s*\[(\d+)\])"));
static STACK_LINE: LazyLock<Regex> = LazyLock::new(|| regex(r"^\s*-+>\s*(\d+)"));

/// Pages, and files if `files` is set.
pub(super) fn find(text: &str, files: bool) -> Links {
    let mut found = Links::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        if line.len() <= LONGEST {
            for hit in WEB.find_iter(line) {
                let url = hit.as_str();
                let is_short = url
                    .get(..4)
                    .is_some_and(|start| start.eq_ignore_ascii_case("www."));
                let url = if is_short {
                    format!("https://{url}")
                } else {
                    url.to_owned()
                };
                found.push((start + hit.start()..start + hit.end(), Target::Web(url)));
            }
            let paths = files
                .then(|| PATH.captures_iter(line))
                .into_iter()
                .flatten();
            for hit in paths {
                let (whole, path) = (hit.get(0).unwrap(), hit.get(1).unwrap());
                let number = |group| hit.get(group).and_then(|n| n.as_str().parse::<u32>().ok());
                let place = number(2).map(|line| (line, number(3).unwrap_or(1)));
                let range = start + path.start()..start + whole.end();
                // Most likely part of a page that did not match.
                let is_path = path.as_str().trim_matches(['/', '\\', '.', '~']).len() > 1
                    && !path.as_str().starts_with("//");
                if is_path
                    && !found
                        .iter()
                        .any(|(old, _)| old.start < range.end && range.start < old.end)
                {
                    found.push((range, Target::File(path.as_str().to_owned(), place)));
                }
            }
        }
        start += line.len();
        if found.len() >= MOST {
            break;
        }
    }
    found.sort_by_key(|(range, _)| range.start);
    found
}

/// The places in the stack of an error from IPython.
pub(super) fn stack(text: &str) -> Links {
    let mut found = Links::new();
    let mut place = None;
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let mut link = |part: regex::Match, target| {
            found.push((start + part.start()..start + part.end(), target));
        };
        let number = |part: Option<regex::Match>| part.and_then(|n| n.as_str().parse().ok());
        if line.len() > LONGEST {
            place = None;
        } else if let Some(hit) = STACK_CELL.captures(line) {
            place = number(hit.get(1)).map(|count| Target::Cell(count, None));
            if let (Some(Target::Cell(count, _)), Some(part)) = (&place, hit.get(2)) {
                link(
                    part,
                    Target::Cell(*count, number(hit.get(3)).map(|line| line as u32)),
                );
            }
        } else if let Some(hit) = STACK_FILE.captures(line) {
            place = Some(Target::File(hit[1].trim().to_owned(), None));
        } else if let Some(hit) = STACK_INPUT.captures(line) {
            place = number(hit.get(2)).map(|count| Target::Cell(count, None));
            if let (Some(target), Some(part)) = (&place, hit.get(1)) {
                link(part, target.clone());
            }
        } else if line.trim().is_empty() {
            place = None;
        } else if let Some(hit) = STACK_LINE.captures(line)
            && let (Some(target), Some(part)) = (&place, hit.get(1))
        {
            let line = number(Some(part)).map(|line| line as u32);
            link(
                part,
                match target {
                    Target::Cell(count, _) => Target::Cell(*count, line),
                    Target::File(path, _) => Target::File(path.clone(), line.map(|line| (line, 1))),
                    Target::Web(url) => Target::Web(url.clone()),
                },
            );
        }
        start += line.len();
    }
    found.truncate(MOST);
    found
}

/// A file that a notebook in `folder` names.
fn local(path: &str, folder: &Path) -> Option<PathBuf> {
    let is_share = |path: &str| path.starts_with(r"\\") || path.starts_with("//");
    let path = match path.strip_prefix('~') {
        Some(rest) if rest.starts_with(['/', '\\']) => std::env::home_dir()?.join(&rest[1..]),
        Some(_) => return None,
        None => folder.join(path),
    };
    // Looking at a share tells its server who the user is.
    let is_file = !is_share(path.to_str()?) && path.is_file();
    is_file.then_some(path)
}

/// The same for a notebook of another computer. Nobody knows yet whether the
/// file is there.
fn far(name: &str, folder: &Path) -> Option<PathBuf> {
    let text = name.replace('\\', "/");
    if text.starts_with(['~', '/']) && !text.starts_with("//") || text.get(1..3) == Some(":/") {
        let whole = match text.starts_with('~') {
            true => return None,
            false => format!("/{}", text.trim_start_matches('/')),
        };
        return crate::remote::beside(folder, &whole);
    }
    (!text.starts_with("//")).then(|| file_dialogs::clean(&folder.join(name)))
}

impl Workbench {
    /// Open what a click in an output of the active notebook asks for.
    pub(super) fn open_target(&mut self, target: &Target, w: &mut Window, cx: &mut Context<Self>) {
        if let Target::Web(url) = target {
            return self.open_page(&url.clone(), sites::From::Workspace, false, w, cx);
        }
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        match target {
            Target::Web(_) => {}
            Target::File(name, place) => {
                let folder = book.path.as_deref().and_then(Path::parent);
                let folder = folder.unwrap_or(&self.workspace.root);
                let is_far = crate::remote::is(folder);
                let found = match is_far {
                    true => far(name, folder),
                    false => local(name, folder),
                };
                let Some(path) = found else {
                    return self.message("warn", format!("Cannot find {name}."), cx);
                };
                let place = place.map(|(line, column)| Pos {
                    line: line.saturating_sub(1) as usize,
                    character: column.saturating_sub(1) as usize,
                });
                let (file, name) = (path.clone(), name.clone());
                let open = move |app: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
                    let is_file = crate::disk::metadata(&file).is_ok_and(|meta| meta.file);
                    match !is_far || is_file || app.key_index(&file).is_some() {
                        true => _ = app.open_file(&file, place, w, cx),
                        false => app.message("warn", format!("Cannot find {name}."), cx),
                    }
                };
                if self.is_away(&path) {
                    self.goes_later(&path, w, cx, open);
                } else {
                    open(self, w, cx);
                }
            }
            Target::Cell(count, line) => {
                let mut cells = book.cells.iter();
                let Some(index) = cells.position(|cell| cell.last.order == Some(*count)) else {
                    let text = format!("No cell in this notebook ran as number {count}.");
                    return self.message("info", text, cx);
                };
                let start = Pos {
                    line: line.unwrap_or(1).saturating_sub(1) as usize,
                    character: 0,
                };
                self.edit_cell_at(index, (start, start), w, cx);
            }
        }
    }

    /// Select a part of the text of a cell.
    pub(super) fn edit_cell_at(
        &mut self,
        index: usize,
        range: (Pos, Pos),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let cell = &mut book.cells[index];
        cell.look.input = false;
        cell.look.editing = cell.markup;
        multi_cursor::set(&cell.editor, range, &[], cx);
        book.selection = Selection::single(index, book.cells.len());
        book.ask(false);
        book.unfold_to(index);
        let handle = book.cells[index].handle;
        book.show_text(handle, None);
        book.sticky.keep(index);
        book.focus(&self.focus, w, cx);
        let mut events = book.look_events();
        events.push(book.selection_event());
        for event in events {
            self.send(event);
        }
        cx.notify();
    }
}

/// A page can send a link without a click, so the user sees the address before
/// it opens here. The way out of the app has a question of its own.
pub(super) fn ask_for_tab(url: &str, w: &mut Window, cx: &mut Context<Workbench>) -> Task<()> {
    let url = url.to_owned();
    let question = "Open this link in a browser tab?";
    let answers = ["Cancel", "Open Link"];
    let answer = w.ask(gpui::PromptLevel::Info, question, Some(&url), &answers, cx);
    cx.spawn_in(w, async move |app, cx| {
        if matches!(answer.await, Ok(1)) {
            let _ = app.update_here(cx, |app, w, cx| {
                app.open_page(&url, sites::From::Workspace, false, w, cx);
            });
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(text: &str, links: Links) -> Vec<(&str, Target)> {
        let links = links.into_iter();
        links
            .map(|(range, target)| (&text[range], target))
            .collect()
    }

    #[test]
    fn pages_end_before_punctuation_and_other_schemes_are_text() {
        let text = "See (https://example.com/a?b=c), www.example.com.\nftp://x.y javascript://x command:run";
        assert_eq!(
            named(text, find(text, false)),
            [
                (
                    "https://example.com/a?b=c",
                    Target::Web("https://example.com/a?b=c".into())
                ),
                (
                    "www.example.com",
                    Target::Web("https://www.example.com".into())
                ),
            ]
        );
        let long = format!("https://example.com/{}\nhttps://a.b/c", "x".repeat(LONGEST));
        assert_eq!(find(&long, false).len(), 1);
    }

    #[test]
    fn paths_are_links_only_if_wanted() {
        let (text, path) = if cfg!(windows) {
            (r"at C:\work\a.py:12:3 and .\b.py", r"C:\work\a.py")
        } else {
            ("at /work/a.py:12:3 and ./b.py", "/work/a.py")
        };
        assert!(find(text, false).is_empty());
        let found = named(text, find(text, true));
        assert_eq!(
            found[0],
            (
                &text[3..3 + path.len() + 5],
                Target::File(path.into(), Some((12, 3)))
            )
        );
        assert_eq!(
            found[1].1,
            Target::File(text[text.len() - 6..].into(), None)
        );
        assert!(
            find("1 / 2 // 3 ./ https://a.b/c/d", true)
                .iter()
                .all(|(_, t)| matches!(t, Target::Web(_)))
        );
    }

    #[test]
    fn a_stack_leads_to_cells_and_files() {
        let text = "ValueError   Traceback (most recent call last)\n\
            Cell In[3], line 2\n      1 def f():\n----> 2     g()\n\n\
            File ~/work/tools.py:12, in g()\n     11 # -> 5\n---> 12     raise\n\n---> 7 nowhere\n\
            Input In [4], in <cell line: 1>()\n----> 1 f()\n";
        let file = Target::File("~/work/tools.py".into(), Some((12, 1)));
        assert_eq!(
            named(text, stack(text)),
            [
                ("line 2", Target::Cell(3, Some(2))),
                ("2", Target::Cell(3, Some(2))),
                ("12", file),
                ("In [4]", Target::Cell(4, None)),
                ("1", Target::Cell(4, Some(1))),
            ]
        );
    }

    #[test]
    fn a_notebook_of_another_computer_leads_to_files_there() {
        let at = |text: &str| crate::remote::path("test+box", text);
        for (folder, whole) in [("/home/me", "/etc/hosts"), ("/d:/work", "/c:/a.py")] {
            let path = at(folder).unwrap();
            assert_eq!(far("./a.py", &path), Some(path.join("a.py")));
            assert_eq!(far(r"sub\..\a.py", &path), Some(path.join("a.py")));
            assert_eq!(far(whole, &path), at(whole));
            assert_eq!(far("~/a.py", &path), None);
            assert_eq!(far("//server/share/a.py", &path), None);
        }
        let path = at("/d:/work").unwrap();
        assert_eq!(far(r"C:\a.py", &path), at("/c:/a.py"));
    }

    #[test]
    fn files_are_found_from_the_folder_of_the_notebook_but_not_on_servers() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.py"), "").unwrap();
        assert_eq!(local("./a.py", dir.path()), Some(dir.path().join("./a.py")));
        assert_eq!(local("./b.py", dir.path()), None);
        assert_eq!(local("~someone/a.py", dir.path()), None);
        assert_eq!(local(r"\\server\share\a.py", dir.path()), None);
        assert_eq!(local("//server/share/a.py", dir.path()), None);
    }
}
