//! Which file and line a line of the results stands for, as the extension
//! `search-result` of Code - OSS finds it.
use super::*;
use crate::workspace::search::SKIP;
use language::Target;

/// The parts of a line with a number: `  12: text` or `  12  text`.
struct Numbered<'a> {
    /// The length of all that is in front of the text.
    prefix: usize,
    number: usize,
    matched: bool,
    text: &'a str,
}

fn numbered(line: &str) -> Option<Numbered<'_>> {
    let rest = line.trim_start();
    let digits = rest.find(|c: char| !c.is_ascii_digit())?;
    let number: usize = rest[..digits].parse().ok()?;
    let matched = rest[digits..].starts_with(": ");
    let marked = matched || rest[digits..].starts_with("  ");
    (marked && rest.len() < line.len()).then(|| Numbered {
        prefix: line.len() - rest.len() + digits + 2,
        number: number.saturating_sub(1),
        matched,
        text: &rest[digits + 2..],
    })
}

fn file(line: &str) -> Option<&str> {
    let name = line.strip_suffix(':')?;
    let first = name.chars().next()?;
    (!first.is_whitespace()).then_some(name)
}

fn resolve(name: &str, project: &workspace::Project, own: Option<&Path>) -> Option<PathBuf> {
    if let Some(authority) = project.authority() {
        // A whole path is one of the other computer, too.
        let drive = name.as_bytes().get(1) == Some(&b':');
        if name.starts_with("~/") {
            return None;
        }
        if drive || name.starts_with(['/', '\\']) {
            return crate::remote::path(authority, &format!("/{}", name.replace('\\', "/")));
        }
    } else if let Some(rest) = name.strip_prefix("~/") {
        return Some(std::env::home_dir()?.join(rest));
    } else if Path::new(name).is_absolute() {
        return Some(name.into());
    }
    if let Some((folder, rest)) = name.rsplit_once(" • ") {
        let mut folders = project.folders.iter();
        let folder = folders.find(|root| root.name == folder)?;
        return below(&folder.path, rest);
    }
    let folder = match &project.folders[..] {
        [folder] => folder,
        // A search that was saved while this was the only folder.
        _ => project.folder(own?)?,
    };
    below(&folder.path, name)
}

fn below(folder: &Path, name: &str) -> Option<PathBuf> {
    match crate::remote::there(folder) {
        Some(there) => {
            let name = name.replace('\\', "/");
            crate::remote::beside(folder, &format!("{there}/{name}"))
        }
        None => Some(folder.join(name)),
    }
}

/// The pieces of a line between the letters that were left out: where each
/// one starts here, and the column of its first letter in the file.
fn pieces(text: &str) -> Vec<(std::ops::Range<usize>, usize)> {
    let mut pieces = vec![];
    let (mut start, mut column) = (0, 0);
    let mut from = 0;
    while let Some(at) = text[from..].find(SKIP[0]).map(|at| from + at) {
        from = at + SKIP[0].len();
        let Some((count, _)) = text[from..].split_once(SKIP[1]) else {
            break;
        };
        let Ok(skipped) = count.parse::<usize>() else {
            continue;
        };
        pieces.push((start..at, column));
        column += document::units(&text[start..at]) + skipped;
        start = from + count.len() + SKIP[1].len();
        from = start;
    }
    if start < text.len() {
        pieces.push((start..text.len(), column));
    }
    pieces
}

fn target(path: &Path, line: usize, column: usize) -> Target {
    let at = Pos {
        line,
        character: column,
    };
    Target {
        path: path.to_owned(),
        start: at,
        end: at,
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Place {
    /// The name of a file, with its results.
    File(PathBuf, Vec<Target>),
    Line(Target),
}

/// What the line at an offset stands for.
pub(super) fn at(
    text: &str,
    offset: usize,
    project: &workspace::Project,
    own: Option<&Path>,
) -> Option<Place> {
    let start = text[..offset].rfind('\n').map_or(0, |at| at + 1);
    let line = text[start..].split('\n').next()?;
    if let Some(name) = file(line) {
        let path = resolve(name, project, own)?;
        let below = text[start..].split('\n').skip(1);
        let below = below.take_while(|line| file(line).is_none());
        let found = below.filter_map(numbered).filter(|line| line.matched);
        let found = found.flat_map(|line| {
            let pieces = pieces(line.text).into_iter();
            pieces.map(move |(_, column)| (line.number, column))
        });
        let found = found.map(|(line, column)| target(&path, line, column));
        let found = found.collect();
        return Some(Place::File(path, found));
    }
    let line = numbered(line)?;
    let name = text[..start].split('\n').rev().find_map(file)?;
    let path = resolve(name, project, own)?;
    let column = match (offset - start).checked_sub(line.prefix) {
        None => 0,
        Some(at) => {
            let mut pieces = pieces(line.text).into_iter();
            let piece = pieces.find(|(piece, _)| piece.start <= at && at <= piece.end);
            let (piece, column) = piece.or((line.text.is_empty()).then_some((0..0, 0)))?;
            column + document::units(&line.text[piece.start..at])
        }
    };
    Some(Place::Line(target(&path, line.number, column)))
}

impl Workbench {
    fn place_in_results(&self, offset: usize) -> Option<Place> {
        let Some(Tab::Search(page)) = self.tabs.get(self.active) else {
            return None;
        };
        at(&page.doc.text, offset, &self.workspace.project, page.path())
    }

    fn peek_results(&mut self, places: Vec<Target>, w: &mut Window, cx: &mut Context<Self>) {
        let places = goto::places::Places {
            list: places,
            ..Default::default()
        };
        if !places.list.is_empty() {
            let title = goto::Kind::Definition.title();
            self.toggle_peek(title, std::rc::Rc::new(places), true, w, cx);
        }
    }

    /// Where the pointer is in the text in front, if it is not beside it.
    fn offset_in_results(&self, at: gpui::Point<gpui::Pixels>, cx: &gpui::App) -> Option<usize> {
        const BAR: f32 = 14.;
        let Some(Tab::Search(page)) = self.tabs.get(self.active) else {
            return None;
        };
        let state = page.doc.editor.read(cx);
        let area = state.input_bounds();
        let inside = area.contains(&at) && at.x < area.right() - gpui::px(BAR);
        inside.then(|| state.index_for_mouse_position(at).0)
    }

    /// A click can show the file below the line.
    pub(in crate::workbench) fn results_clicked(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selects = |tab: &Tab| {
            let editor = tab.editor();
            editor.is_some_and(|editor| !editor.read(cx).selected_range().is_empty())
        };
        if self.settings.get(opening::SINGLE_CLICK, "") != "peekDefinition"
            || self.tabs.get(self.active).is_some_and(selects)
        {
            return;
        }
        let Some(offset) = self.offset_in_results(at, cx) else {
            return;
        };
        if let Some(place) = self.place_in_results(offset) {
            self.set_cursor_in_results(offset, cx);
            let places = match place {
                Place::File(_, places) => places,
                Place::Line(to) => vec![to],
            };
            self.peek_results(places, w, cx);
        }
    }

    /// A double click leads to the file, unless it only selects the word.
    pub(in crate::workbench) fn results_double_clicked(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(offset) = self.offset_in_results(at, cx) else {
            return;
        };
        let beside = match self.settings.get(opening::DOUBLE_CLICK, "").as_str() {
            Some("selectWord") => return,
            choice => choice == Some("openLocationToSide"),
        };
        let place = self.place_in_results(offset);
        self.set_cursor_in_results(offset, cx);
        match place {
            Some(Place::File(_, places)) => self.peek_results(places, w, cx),
            Some(Place::Line(to)) => {
                self.open_place(&to, (to.start, to.start), beside, w, cx);
            }
            None => {}
        }
    }

    fn set_cursor_in_results(&self, offset: usize, cx: &mut Context<Self>) {
        if let Some(Tab::Search(page)) = self.tabs.get(self.active) {
            page.doc.editor.update(cx, |state, cx| {
                state.set_selected_range(offset..offset, cx);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(names: &[&str]) -> workspace::Project {
        let folder = |name: &&str| {
            let mut project = workspace::Project::single(std::env::temp_dir().join(name));
            project.folders[0].name = (*name).to_owned();
            project
        };
        let mut folders = names.iter().map(folder);
        let mut project = folders.next().unwrap();
        project
            .folders
            .extend(folders.flat_map(|other| other.folders));
        project
    }

    const TEXT: &str = "3 results - 2 files\n\nweb • a b.txt:\n   9  😀 before\n  10: hit\n  11  after\n\nlib/b.rs:\n  2: ⟪ 300 characters skipped ⟫éhit⟪ 7 characters skipped ⟫hit\n";

    fn find(part: &str, project: &workspace::Project, own: Option<&Path>) -> Option<Place> {
        at(TEXT, TEXT.find(part).unwrap(), project, own)
    }

    #[test]
    fn lines_lead_to_their_files() {
        let (web, lib) = (project(&["web", "api"]), project(&["web"]));
        let base = std::env::temp_dir().join("web");
        let a = base.join("a b.txt");
        assert_eq!(
            find("web •", &web, None),
            Some(Place::File(a.clone(), vec![target(&a, 9, 0)]))
        );
        // Emoji count twice, as in every other position.
        let line = |line, column| Some(Place::Line(target(&a, line, column)));
        assert_eq!(find("before", &web, None), line(8, 3));
        assert_eq!(find("   9  ", &web, None), line(8, 0));
        assert_eq!(find("it\n", &web, None), line(9, 1));
        assert_eq!(find("results", &web, None), None);

        // Which folder is meant follows only from the place of the file.
        assert_eq!(find("lib/", &web, None), None);
        let own = base.join("saved.code-search");
        let b = base.join("lib/b.rs");
        let all = vec![target(&b, 1, 0), target(&b, 1, 300), target(&b, 1, 311)];
        assert_eq!(
            find("lib/", &web, Some(&own)),
            Some(Place::File(b.clone(), all.clone()))
        );
        assert_eq!(find("lib/", &lib, None), Some(Place::File(b.clone(), all)));
        let line = |column| Some(Place::Line(target(&b, 1, column)));
        assert_eq!(find("éhit", &lib, None), line(300));
        assert_eq!(find("hit⟪", &lib, None), line(301));
        assert_eq!(find("characters", &lib, None), None);
    }

    #[test]
    fn other_lines_mean_nothing() {
        for line in ["", "12: a", "  a: b", "  12 b", "  12:b", " : "] {
            assert!(numbered(line).is_none(), "{line}");
        }
        let line = numbered("  7: ").unwrap();
        assert_eq!((line.prefix, line.number, line.matched), (5, 6, true));
        assert_eq!(
            [file("a:"), file(" a:"), file("a"), file(":")],
            [Some("a"), None, None, None]
        );
    }
}
