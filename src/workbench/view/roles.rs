//! What a screen reader finds in the window. GPUI tells it about an element
//! only if that has both an id and a role. A plain text has neither, but
//! `gpui::text!` gives it both.
use super::*;
use crate::workbench::{locale::say, reading, source_control::changes};
use gpui::{
    Role,
    accesskit::{Node, NodeId},
};
use std::hash::{Hash, Hasher};

/// The parts of a row in one line, the most important first.
pub(in crate::workbench) fn words<T: AsRef<str>>(parts: impl IntoIterator<Item = T>) -> String {
    let line = |part: T| {
        let words: Vec<_> = part.as_ref().split_whitespace().collect();
        words.join(" ")
    };
    let lines: Vec<_> = parts.into_iter().map(line).collect();
    let lines = lines.into_iter().filter(|line| !line.is_empty());
    lines.collect::<Vec<_>>().join(", ")
}

/// "1 problem", "2 problems"
pub(in crate::workbench) fn counted(count: usize, name: &str) -> String {
    match count {
        1 => format!("1 {name}"),
        2.. => format!("{count} {name}s"),
        0 => String::new(),
    }
}

/// A text of the app in its language. Others stay as they are.
fn known(text: impl Into<SharedString>) -> SharedString {
    let text = text.into();
    match say(&text) {
        same if same == text.as_ref() => text,
        other => other.to_owned().into(),
    }
}

/// A text that is read by itself. Only one of its kind can be in an element.
pub(in crate::workbench) fn said(text: impl Into<SharedString>) -> Stateful<Div> {
    let text = known(text);
    (div().id(text.clone()).role(Role::Paragraph))
        .aria_label(text.clone())
        .child(text)
}

/// The title of a part of a page. Screen readers can jump from one to the next.
pub(in crate::workbench) fn title(text: impl Into<SharedString>) -> Stateful<Div> {
    let text = known(text);
    (div().id(text.clone()).role(Role::Heading))
        .aria_label(text.clone())
        .child(text)
}

/// What a screen reader says for it.
pub(in crate::workbench) fn name_of(item: &Stateful<Div>) -> String {
    use gpui::Element as _;
    let mut node = Node::new(Role::Unknown);
    item.write_a11y_info(&mut node);
    node.label().unwrap_or_default().to_owned()
}

/// Workflows stop here when the keyboard can reach something without a name.
#[cfg(feature = "smoke")]
pub(in crate::workbench) fn check_name(id: &str, item: &Stateful<Div>) {
    use gpui::Element as _;
    let named = item.a11y_role().is_some() && !name_of(item).trim().is_empty();
    assert!(named, "{id} has no role or no name for a screen reader");
}

/// The row with the cursor, if the list itself doesn't have the keyboard.
pub(in crate::workbench) struct Current {
    pub role: Role,
    pub name: String,
    pub index: usize,
    pub depth: usize,
    pub open: Option<bool>,
}

impl Current {
    fn node(&self) -> Node {
        let mut node = Node::new(self.role);
        node.set_label(self.name.clone());
        node.set_level(self.depth);
        node.set_position_in_set(self.index);
        node.set_selected(true);
        if let Some(open) = self.open {
            node.set_expanded(open);
        }
        node
    }

    /// Another row must be another node, or the reader stays quiet.
    fn key(&self) -> u64 {
        let mut hasher = std::hash::DefaultHasher::new();
        (self.index, &self.name).hash(&mut hasher);
        hasher.finish()
    }
}

pub(in crate::workbench) trait Spoken: Sized {
    /// What it is, and its name in the language of the app.
    fn named(self, role: Role, name: impl Into<SharedString>) -> Self;

    /// Something that can be on or off.
    fn ticked(self, role: Role, name: impl Into<SharedString>, on: bool) -> Self;

    /// A list with this many rows, all of which count, also those out of sight.
    fn rows(self, name: impl Into<SharedString>, count: usize) -> Self;

    /// What a row of `list_row` is about.
    fn says(self, name: impl Into<SharedString>) -> Self;

    /// The place of a row in a tree.
    fn branch(self, depth: usize, open: Option<bool>) -> Self;

    /// The reader follows the cursor of a list that has the keyboard. While a
    /// whole side bar has it, none of the lists in there has a cursor.
    fn follows(self, here: bool, app: &Workbench) -> Self;

    /// For an element that has the keyboard for a list beside it.
    fn reads(self, row: Option<Current>) -> Self;

    /// One of several views or editors of which one is shown.
    fn tab(self, name: impl Into<SharedString>, shown: bool) -> Self;

    /// The line below a link, which can be there all the time.
    fn link_line(self, cx: &gpui::App) -> Self;

    /// A text that does something.
    fn link(self, name: impl Into<SharedString>, cx: &gpui::App) -> Self;
}

impl Spoken for Stateful<Div> {
    fn named(self, role: Role, name: impl Into<SharedString>) -> Self {
        let name = known(name);
        #[cfg(feature = "smoke")]
        let own = match role {
            Role::Button => crate::workbench::smoke::marked(self, &name),
            _ => self,
        };
        #[cfg(not(feature = "smoke"))]
        let own = self;
        own.role(role).aria_label(name)
    }

    fn ticked(self, role: Role, name: impl Into<SharedString>, on: bool) -> Self {
        self.named(role, name).aria_toggled(on.into())
    }

    fn rows(self, name: impl Into<SharedString>, count: usize) -> Self {
        self.named(Role::Tree, name).aria_size_of_set(count)
    }

    fn says(self, name: impl Into<SharedString>) -> Self {
        self.aria_label(name)
    }

    fn branch(self, depth: usize, open: Option<bool>) -> Self {
        self.aria_level(depth)
            .when_some(open, |s, open| s.aria_expanded(open))
    }

    fn follows(self, here: bool, app: &Workbench) -> Self {
        let here = here && !app.reading.in_part() && !app.lists.pins.drawing;
        self.when(here, |s| s.aria_active_descendant())
    }

    fn reads(self, row: Option<Current>) -> Self {
        let Some(row) = row else {
            return self;
        };
        self.a11y_synthetic_children(move |nodes| {
            let id: NodeId = nodes.synthetic_node_id(row.key());
            if nodes.push_child(id, row.node()) {
                nodes.parent_node().set_active_descendant(id);
            }
        })
    }

    fn tab(self, name: impl Into<SharedString>, shown: bool) -> Self {
        self.named(Role::Tab, name).aria_selected(shown)
    }

    fn link_line(self, cx: &gpui::App) -> Self {
        match reading::underlines(cx) {
            true => self.underline(),
            false => self.hover(|s| s.underline()),
        }
    }

    fn link(self, name: impl Into<SharedString>, cx: &gpui::App) -> Self {
        self.named(Role::Link, name).link_line(cx)
    }
}

impl Workbench {
    /// What a tab or an editor is called, with what its look says.
    pub(super) fn editor_words(&self, group: usize, ix: usize) -> String {
        let tab = &self.tabs[ix];
        let mut parts = vec![self.tab_name(ix)];
        parts.extend(tab.dirty().then(|| "modified".to_owned()));
        parts.extend((self.groups.preview(group) == Some(ix)).then(|| "preview".to_owned()));
        parts.extend(self.groups.is_pinned(ix).then(|| "pinned".to_owned()));
        parts.extend(self.groups.split().then(|| group_words(group)));
        words(parts)
    }

    /// The name of an editor's text. A setting can have another one.
    pub(super) fn text_words(
        &self,
        state: &Entity<EditorState>,
        path: Option<&Path>,
        language: &str,
    ) -> Option<String> {
        let own = self.settings.at(path, reading::LABEL, language);
        let own = own.as_str().map(|name| words([name]));
        if let Some(own) = own.filter(|name| !name.is_empty()) {
            return Some(own);
        }
        let special = self.merge_words(state).or_else(|| self.piece_words(state));
        if special.is_some() {
            return special;
        }
        let shows = |tab: &Tab| tab.editor() == Some(state);
        // Others are parts of a view, like the text beside a list of places.
        let Some(ix) = self.tabs.iter().position(shows) else {
            return path.map(name);
        };
        let group = self.groups.group_of(ix).unwrap_or_default();
        Some(self.editor_words(group, ix))
    }

    /// What Git or an extension says about a file.
    pub(in crate::workbench) fn state_words(&self, path: &Path) -> String {
        let change = self.git.changes.iter().rev().find(|c| c.path == path);
        let decoration = self.file_decorations.entries.get(path);
        words(
            (change.map(changes::word).into_iter())
                .chain(self.problem_mark(path).map(|mark| mark.words()).as_deref())
                .chain(decoration.and_then(|entry| entry.tooltip.as_deref())),
        )
    }

    pub(super) fn explorer_words(&self, entry: &workspace::tree::Entry) -> String {
        let name = match entry.depth {
            0 if self.workspace.project.multi() => {
                let shown = self.workspace.project.relative(&entry.path);
                shown.to_string_lossy().into_owned()
            }
            _ => {
                let names: Vec<_> = entry.parts().map(|part| name(part)).collect();
                names.join("/")
            }
        };
        let clip = self.explorer.clipboard.as_ref();
        let cut = clip.is_some_and(|clip| entry.parts().any(|part| clip.cut(part)));
        // This looks through all changes, for each row.
        let state = match self.reading.asked() {
            true => self.state_words(&entry.path),
            false => String::new(),
        };
        words([&*name, &*state, if cut { "cut" } else { "" }])
    }

    /// The Explorer keeps the keyboard in its first line.
    pub(super) fn explorer_current(&self) -> Option<Current> {
        if !self.reading.asked() {
            return None;
        }
        let path = self.explorer.selection.cursor.as_ref()?;
        let rows = self.workspace.rows();
        let index = rows.iter().position(|entry| entry.holds(path))?;
        let entry = &rows[index];
        Some(Current {
            role: Role::TreeItem,
            name: self.explorer_words(entry),
            index,
            depth: entry.depth,
            open: entry.branch().then_some(entry.expanded),
        })
    }
}

/// The extension can have a name for a screen reader.
pub(super) fn tree_words(item: &host::TreeRow) -> String {
    let checked = match item.checked {
        Some(true) => "checked",
        Some(false) => "not checked",
        None => "",
    };
    match &item.spoken {
        Some(label) => words([&**label, checked]),
        None => {
            let note = item.description.as_deref().unwrap_or_default();
            words([&*item.label, note, checked])
        }
    }
}

pub(super) fn group_words(group: usize) -> String {
    format!("Editor Group {}", group + 1)
}

pub(super) fn problem_words(problem: &host::Problem) -> String {
    let level = match problem.severity.as_str() {
        "error" => "Error",
        "warn" => "Warning",
        _ => "Info",
    };
    let place = format!(
        "line {}, column {}",
        problem.line + 1,
        problem.character + 1
    );
    let message = format!("{level}: {}", problem.message);
    let source = problem.source.as_deref().unwrap_or_default();
    words([&*message, source, &*place])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_one_line_without_empty_parts() {
        assert_eq!(words(["a.rs", "", " \n", "src/x"]), "a.rs, src/x");
        assert_eq!(words(["one\n  two", "3"]), "one two, 3");
        assert_eq!(words(["", ""]), "");
        assert_eq!(words::<&str>([]), "");
        let counts = [0, 1, 2].map(|count| counted(count, "file"));
        assert_eq!(counts, ["", "1 file", "2 files"]);
    }

    #[test]
    fn a_problem_begins_with_its_level_and_ends_with_its_place() {
        let problem = host::Problem {
            message: "Not\nfound".into(),
            severity: "warn".into(),
            source: Some("rustc".into()),
            line: 4,
            character: 0,
            ..Default::default()
        };
        assert_eq!(
            problem_words(&problem),
            "Warning: Not found, rustc, line 5, column 1"
        );
    }

    #[test]
    fn another_row_is_another_node() {
        let row = |index, name: &str| Current {
            role: Role::TreeItem,
            name: name.into(),
            index,
            depth: 1,
            open: Some(false),
        };
        assert_eq!(row(1, "a").key(), row(1, "a").key());
        assert_ne!(row(1, "a").key(), row(2, "a").key());
        assert_ne!(row(1, "a").key(), row(1, "b").key());
        let node = row(3, "src").node();
        assert_eq!(node.role(), Role::TreeItem);
        assert_eq!(node.label(), Some("src"));
        assert_eq!(node.level(), Some(1));
        assert_eq!(node.position_in_set(), Some(3));
        assert_eq!(node.is_expanded(), Some(false));
    }
}
