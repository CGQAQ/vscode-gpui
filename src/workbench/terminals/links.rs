//! Where the links of terminals lead, and the list of all of them.
use super::{
    commands::{Kind, Menu, Row},
    *,
};
use crate::{
    remote,
    terminal::{Listed, Place, Target},
};
use regex::Regex;
use std::sync::LazyLock;

/// The most rows that a list gets.
const MOST: usize = 2000;

const SCHEMES: &str = "terminal.integrated.allowedLinkSchemes";

/// The groups of the list, in their order.
const GROUPS: [&str; 4] = ["Url", "File", "Folder", "Workspace Search"];

fn group(target: &Target) -> usize {
    match target {
        Target::Address(_) | Target::Anchor(_) => 0,
        Target::File(..) => 1,
        Target::Folder(_) => 2,
        Target::Word(..) => 3,
    }
}

fn number(place: &Place) -> String {
    let range = |from: u32, to: Option<u32>| match to {
        Some(to) => format!(":{from}-{to}"),
        None => format!(":{from}"),
    };
    let column = place.column.map(|column| range(column, place.end_column));
    range(place.line, place.end_line) + &column.unwrap_or_default()
}

/// The rows for links, every one once, and the link of each row.
fn rows(links: Vec<Listed>, short: impl Fn(&Path) -> String) -> (Vec<Row>, Vec<Listed>) {
    let mut groups: [Vec<(String, String, Listed)>; 4] = Default::default();
    let mut seen = std::collections::HashSet::new();
    for link in links {
        let group = group(&link.target);
        let (title, detail) = match &link.target {
            Target::File(path, place) => {
                let place = place.as_ref().map(number).unwrap_or_default();
                let folder = path.parent().map(&short).unwrap_or_default();
                (name(path) + &place, folder)
            }
            Target::Folder(path) => (name(path), path.parent().map(&short).unwrap_or_default()),
            Target::Anchor(address) if *address != link.text => {
                (link.text.clone(), address.clone())
            }
            Target::Word(text, _) if text.chars().count() < 2 => continue,
            _ => (link.text.clone(), String::new()),
        };
        if groups[group].len() < MOST && seen.insert((group, title.clone(), detail.clone())) {
            groups[group].push((title, detail, link));
        }
    }
    // Words that are links of another kind need no search.
    let (words, others) = groups.split_last_mut().unwrap();
    let others: std::collections::HashSet<_> = others
        .iter()
        .flatten()
        .map(|(_, _, link)| link.text.as_str())
        .collect();
    words.retain(|(title, _, _)| !others.contains(title.as_str()));
    let (mut rows, mut all) = (vec![], vec![]);
    for (links, name) in groups.into_iter().zip(GROUPS) {
        let mut group = Some(name.to_owned());
        for (title, detail, link) in links {
            rows.push(Row {
                title,
                detail,
                group: group.take(),
                text: String::new(),
                other: None,
            });
            all.push(link);
        }
    }
    (rows, all)
}

const SLASHES: [char; 2] = ['/', '\\'];

/// A path without the parts that lead nowhere, such as `./` and `a/../`.
fn normal(path: &str) -> String {
    if path.starts_with("\\\\") {
        return path.to_owned();
    }
    let slashes = if cfg!(windows) { &SLASHES[..] } else { &['/'] };
    let slash = path.chars().find(|ch| slashes.contains(ch));
    let Some(slash) = slash.map(String::from) else {
        return path.to_owned();
    };
    let mut parts: Vec<&str> = vec![];
    let is_drive = |part: &str| cfg!(windows) && part.len() == 2 && part.ends_with(':');
    let whole = path.starts_with(slashes);
    for part in path.split(slashes) {
        match (part, parts.last()) {
            ("" | ".", _) => {}
            ("..", Some(last)) if is_drive(last) => {}
            ("..", Some(last)) if *last != ".." => {
                parts.pop();
            }
            ("..", None) if whole => {}
            _ => parts.push(part),
        }
    }
    let ends = match parts[..] {
        [] => false,
        [drive] if is_drive(drive) => true,
        _ => path.ends_with(slashes),
    };
    let root = if whole { &*slash } else { "" };
    let end = if ends { &*slash } else { "" };
    format!("{root}{}{end}", parts.join(&slash))
}

/// A path without `file://` and without the dots that lead out of a folder.
fn inside(text: &str) -> &str {
    let mut text = text.strip_prefix("file://").unwrap_or(text);
    while let Some(rest) =
        (text.strip_prefix('.')).and_then(|rest| rest.trim_start_matches('.').strip_prefix(SLASHES))
    {
        text = rest;
    }
    // Nobody wants to visit another computer with a click on its name.
    let other = text.starts_with("\\\\") || text.starts_with("//");
    if other && !text.starts_with(r"\\?\") {
        text = text.trim_start_matches(SLASHES);
    }
    text
}

/// What a click on a word looks for. Programs write more than names into one
/// word, such as `./src/a.rb:12:in`.
fn wanted(text: &str, line: &str) -> String {
    static TIME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("(?-u::\\d{2}:\\d{2}[+-]\\d{2}:\\d{2}\\.[a-z]+)").unwrap());
    // A colon and words behind a name are no part of it.
    static WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r":[^\\/0-9][^0-9]*$").unwrap());
    let short = text.strip_prefix("file:///").unwrap_or(text);
    let mut found = inside(&normal(inside(short))).to_owned();
    if !TIME.is_match(text)
        && let Some((path, place)) = Place::in_line(line, text)
    {
        let place = Place {
            end_line: None,
            end_column: None,
            ..place
        };
        found = path + &number(&place);
    }
    let found = WORDS.replace(&found, "");
    found.strip_suffix('.').unwrap_or(&found).to_owned()
}

/// The one file that ends like a word, or nothing if there are several.
fn only(files: Vec<PathBuf>, wanted: &str) -> Option<PathBuf> {
    let wanted = Path::new(wanted);
    let mut found = files.into_iter().filter(|path| path.ends_with(wanted));
    found.next().filter(|_| found.next().is_none())
}

impl Workbench {
    pub(super) fn open_link_target(
        &mut self,
        id: Id,
        target: Target,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            Target::File(path, place) => self.open_printed(&path, place, w, cx),
            Target::Folder(path) => {
                let path = workspace::canonicalize(&path).unwrap_or(path);
                if self.workspace.project.folder(&path).is_none() {
                    let project = workspace::Project::open(vec![path]);
                    return self.open_project(project, windows::Place::New, w, cx);
                }
                self.show_side(Sidebar::Explorer, w, cx);
                self.expanded = true;
                self.show_in_tree(&path, true);
                w.focus(&self.explorer.focus, cx);
            }
            Target::Address(link) => {
                if !self.opens_port(&link, w, cx) {
                    self.open_page(&link, sites::From::Elsewhere, false, w, cx);
                }
            }
            Target::Anchor(link) => self.open_hidden(id, link, w, cx),
            Target::Word(text, line) => self.open_word(id, &text, &line, w, cx),
        }
    }

    fn open_printed(
        &mut self,
        path: &Path,
        place: Option<Place>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pos = |line: u32, column: Option<u32>| {
            let column = column.unwrap_or(1).max(1);
            Pos {
                line: line.max(1) as usize - 1,
                character: column as usize - 1,
            }
        };
        let start = place.map(|place| pos(place.line, place.column));
        if self.is_away(path) {
            let file = path.to_owned();
            let placement = host::Placement {
                preview: Some(true),
                preserve_focus: true,
                ..Default::default()
            };
            self.loads_for(path, &placement, w, cx, move |app, _, w, cx| {
                app.open_printed(&file, place, w, cx);
            });
            return;
        }
        if !self.open_file(path, start, w, cx) {
            return;
        }
        if let (Some(place), Some(start)) = (place, start)
            && (place.end_line.is_some() || place.end_column.is_some())
        {
            let column = place.end_column.or(place.column);
            let end = pos(place.end_line.unwrap_or(place.line), column);
            self.set_selection(self.active, start, end.max(start), cx);
        }
    }

    /// An address that a program put behind other text.
    fn open_hidden(&mut self, id: Id, link: String, w: &mut Window, cx: &mut Context<Self>) {
        let Some((scheme, _)) = link.split_once(':') else {
            return self.message("warn", format!("No scheme in the link {link}"), cx);
        };
        let allowed = self.settings.get(SCHEMES, "");
        let usual = || crate::terminal::SCHEMES.map(Value::from).to_vec();
        let mut allowed = allowed.as_array().cloned().unwrap_or_else(usual);
        if allowed.iter().any(|known| known == scheme) {
            return self.open_allowed(id, link, w, cx);
        }
        let scheme = scheme.to_owned();
        let question = format!(
            "Opening URIs can be insecure, do you want to allow opening links with the scheme {scheme}?"
        );
        // Nobody could answer in a desktop check.
        if services::smoke_test() {
            return self.message("warn", question, cx);
        }
        let yes = format!("Allow {scheme}");
        let answers = ["Cancel", yes.as_str()];
        let prompt = w.ask(
            gpui::PromptLevel::Warning,
            &question,
            Some(&link),
            &answers,
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(prompt.await, Ok(1)) {
                return;
            }
            let _ = this.update_here(cx, |app, w, cx| {
                allowed.push(scheme.into());
                if let Err(error) = app.write_preference(false, SCHEMES, allowed.into(), cx) {
                    app.message("warn", format!("Could not save the choice. {error:#}"), cx);
                }
                app.open_allowed(id, link, w, cx);
            });
        })
        .detach();
    }

    fn open_allowed(&mut self, id: Id, link: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.opens_port(&link, w, cx) {
            return;
        }
        if !link.starts_with("file:") {
            // The user has allowed the other kinds of links before.
            return match url::Url::parse(&link) {
                Ok(url) if !matches!(url.scheme(), "http" | "https") => self.leave_for(&url, cx),
                _ => self.open_page(&link, sites::From::Elsewhere, false, w, cx),
            };
        }
        let Some(pane) = self.terminals.panes.get(&id) else {
            return;
        };
        let (root, address) = (pane.folder.clone(), link.clone());
        let look = cx.background_spawn(async move { Target::of_address(&address, &root) });
        cx.spawn_in(w, async move |this, cx| {
            let target = look.await;
            let _ = this.update_here(cx, |app, w, cx| match target {
                Some(target) => app.open_link_target(id, target, w, cx),
                None => app.message("warn", format!("There is no file for {link}"), cx),
            });
        })
        .detach();
    }

    /// Open the file that a word names, or look for it.
    fn open_word(
        &mut self,
        id: Id,
        text: &str,
        line: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut text = wanted(text, line);
        for folder in &self.workspace.project.folders {
            let slashes = ['/', '\\'];
            let rest = text.strip_prefix(&name(&folder.path));
            if let Some(rest) = rest.and_then(|rest| rest.strip_prefix(slashes)) {
                text = rest.to_owned();
                break;
            }
        }
        let folder = self.terminals.panes.get(&id).and_then(|pane| {
            let term = pane.terminal.read(cx);
            term.about().folder
        });
        let (path, place) = Place::split(&text);
        let path = path.to_owned();
        let word = path.clone();
        let project = self.workspace.project.clone();
        let far = project.authority().is_some();
        let excludes = self.workspace.excludes.clone();
        let look = cx.background_spawn(async move {
            if path.is_empty() {
                return None;
            }
            let here = folder.and_then(|folder| Target::of_path(&path, &folder));
            if here.is_some() || far {
                return here;
            }
            let files = workspace::list_files(&project, &excludes);
            only(files, inside(&path)).map(|path| Target::File(path, None))
        });
        cx.spawn_in(w, async move |this, cx| {
            let mut found = look.await;
            if far && found.is_none() && !word.is_empty() {
                let files = Self::names_there(&this, false, cx)
                    .await
                    .unwrap_or_default();
                found = only(files.paths, inside(&word)).map(|path| Target::File(path, None));
            }
            let _ = this.update_here(cx, |app, w, cx| match found {
                Some(Target::File(path, _)) => app.open_printed(&path, place, w, cx),
                Some(target) => app.open_link_target(id, target, w, cx),
                None => app.quick_open(inside(&text), w, cx),
            });
        })
        .detach();
    }

    /// The commands for the links of the current terminal.
    pub(super) fn find_terminal_link(
        &mut self,
        id: Id,
        command: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.terminals.panes.get(&id) else {
            return;
        };
        let term = pane.terminal.clone();
        let links = term.read(cx).all_links(cx);
        let kind = match command {
            "openUrlLink" => Some(0),
            "openFileLink" => Some(1),
            _ => None,
        };
        cx.spawn_in(w, async move |this, cx| {
            let links = links.await;
            let _ = this.update_here(cx, |app, w, cx| {
                if !app.terminals.panes.contains_key(&id) {
                    return;
                }
                let Some(kind) = kind else {
                    return app.list_links(id, links, w, cx);
                };
                let mut links = links.into_iter();
                match links.find(|link| group(&link.target) == kind) {
                    Some(link) => app.open_link_target(id, link.target, w, cx),
                    None => {
                        let what = if kind == 0 { "address" } else { "file" };
                        app.message("info", format!("The terminal has no link to a {what}."), cx);
                    }
                }
            });
        })
        .detach();
    }

    fn list_links(&mut self, id: Id, links: Vec<Listed>, w: &mut Window, cx: &mut Context<Self>) {
        let project = &self.workspace.project;
        let short = |path: &Path| match project.folder(path) {
            Some(folder) => {
                let inner = path.strip_prefix(&folder.path).unwrap_or(path);
                inner.to_string_lossy().into_owned()
            }
            None => remote::label(path),
        };
        let (rows, links) = rows(links, short);
        if rows.is_empty() {
            return self.message("info", "The terminal has no links.", cx);
        }
        let term = self.terminals.panes[&id].terminal.read(cx);
        let view = Some(term.place());
        let menu = Menu {
            id,
            others: vec![],
            kind: Kind::Link,
            rows,
            links,
            view,
        };
        self.pick(Picker::Terminal(Box::new(menu)), w, cx);
        self.choice_focused(cx);
    }

    /// Show the link of the marked row in its terminal.
    pub(in crate::workbench) fn preview_terminal_link(&mut self, cx: &mut Context<Self>) {
        let Some(Picker::Terminal(menu)) = &self.picker else {
            return;
        };
        let row = self.choices.get(self.selected).map(|row| row.index);
        let link = row.and_then(|ix| menu.links.get(ix));
        if let Some(link) = link
            && let Some(pane) = self.terminals.panes.get(&menu.id)
        {
            let range = link.range.clone();
            pane.terminal
                .update(cx, |term, cx| term.show_link(range, cx));
        }
    }

    /// The terminal goes back to where it was before the list.
    pub(in crate::workbench) fn end_link_list(&mut self, menu: &Menu, cx: &mut Context<Self>) {
        if let Some(view) = menu.view
            && let Some(pane) = self.terminals.panes.get(&menu.id)
        {
            pane.terminal
                .update(cx, |term, cx| term.return_to(view, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_on_a_word_looks_for_the_same_as_in_vs_code() {
        type Row = (String, Vec<(String, String)>);
        for (line, words) in crate::terminal::conform::examples::<Row>("words") {
            for (word, expected) in words {
                assert_eq!(wanted(&word, &line), expected, "{word:?} in {line:?}");
            }
        }
    }

    fn listed(text: &str, target: Target) -> Listed {
        Listed {
            text: text.into(),
            target,
            range: (0, 0)..(0, 1),
        }
    }

    #[test]
    fn every_link_is_in_one_group_once() {
        let place = Place {
            line: 3,
            column: Some(4),
            end_line: Some(5),
            ..Default::default()
        };
        let word = |text: &str| listed(text, Target::Word(text.into(), text.into()));
        let file = || listed("src/a.rs", Target::File("/w/src/a.rs".into(), Some(place)));
        let links = vec![
            word("src/a.rs"),
            word("x"),
            word("two"),
            file(),
            listed("here", Target::Anchor("https://a.b".into())),
            file(),
            listed("src", Target::Folder("/w/src".into())),
            word("two"),
        ];
        let (rows, links) = rows(links, |path| path.to_string_lossy().replace('\\', "/"));
        let row = |row: &Row| (row.group.clone(), row.title.clone(), row.detail.clone());
        let expected = [
            ("Url", "here", "https://a.b"),
            ("File", "a.rs:3-5:4", "/w/src"),
            ("Folder", "src", "/w"),
            ("Workspace Search", "two", ""),
        ];
        let expected = expected.map(|(a, b, c)| (Some(a.into()), b.into(), c.into()));
        assert_eq!(rows.iter().map(row).collect::<Vec<_>>(), expected);
        assert_eq!(links[3].text, "two");
    }

    #[test]
    fn words_lose_what_is_no_part_of_a_name() {
        for (text, line, found) in [
            ("a.rs", "a.rs", "a.rs"),
            ("../../src/a.rs", "", "src/a.rs"),
            ("file:///x/a.rs", "", "x/a.rs"),
            ("a.rb:12:in", "", "a.rb:12"),
            ("Test.tsx:12.", "", "Test.tsx:12"),
            ("foo", "\"foo\", line 10, column 2", "foo:10:2"),
            ("C:/a/b", "", "C:/a/b"),
            ("../a.rs", "../a.rs(3,4)", "../a.rs:3:4"),
            ("./x/../y//a.rs/", "", "y/a.rs/"),
            ("/../a.rs", "", "/a.rs"),
            ("a:10:20+01:00.x", "a:10:20+01:00.x", "a:10:20+01:00.x"),
            ("a.ts:in>/b/c", "", "a.ts"),
            ("\\\\server\\x", "", "server\\x"),
            (".gitignore", "", ".gitignore"),
        ] {
            assert_eq!(wanted(text, line), found, "{text}");
        }
    }

    #[test]
    fn only_one_file_can_be_meant() {
        let files = || {
            ["/w/src/a.rs", "/w/b/a.rs", "/w/b/c.rs"]
                .map(PathBuf::from)
                .into()
        };
        assert_eq!(only(files(), "a.rs"), None);
        assert_eq!(only(files(), "src/a.rs"), Some("/w/src/a.rs".into()));
        assert_eq!(only(files(), "c.rs"), Some("/w/b/c.rs".into()));
        assert_eq!(only(files(), ".rs"), None);
    }
}
