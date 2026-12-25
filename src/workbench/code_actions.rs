//! Quick fixes, refactorings and other code actions: their commands, and the
//! lightbulb that tells that there are some.
use super::*;
use gpui::{App, EntityId};
use gpui_kit::component::input::RopeExt;
use std::ops::Range;

pub(super) const FIX: &str = "editor.action.quickFix";
pub(super) const AUTO: &str = "editor.action.autoFix";
pub(super) const ANY: &str = "editor.action.codeAction";
pub(super) const REFACTOR: &str = "editor.action.refactor";
pub(super) const SOURCE: &str = "editor.action.sourceAction";
pub(super) const IMPORTS: &str = "editor.action.organizeImports";
pub(super) const ALL: &str = "editor.action.fixAll";

pub(super) const FIX_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-."
} else {
    "ctrl-."
};
pub(super) const AUTO_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-alt-."
} else {
    "alt-shift-."
};

/// How long the cursor rests before the lightbulb looks for actions.
const REST: Duration = Duration::from_millis(250);

pub fn handles(id: &str) -> bool {
    matches!(id, FIX | AUTO | ANY | REFACTOR | SOURCE | IMPORTS | ALL)
}

/// The kind that an extension must name before a command does anything. The
/// other commands ask all extensions, because the kinds are only a hint.
fn kind(id: &str) -> Option<&'static str> {
    Some(match id {
        AUTO => "quickfix",
        IMPORTS => "source.organizeImports",
        ALL => "source.fixAll",
        _ => return None,
    })
}

/// Whether an extension offers actions of this kind.
fn supports(kinds: &str, wanted: &str) -> bool {
    kinds.split_whitespace().any(|kind| {
        let rest = kind.strip_prefix(wanted);
        rest.is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
    })
}

/// What the lightbulb was last about.
#[derive(Clone, PartialEq)]
struct Seen {
    editor: EntityId,
    version: u64,
    selection: Range<usize>,
    problems: u64,
    features: u64,
    mode: Mode,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    /// Only beside a word or another piece of code.
    Code,
    Everywhere,
}

/// Actions that the user can choose at the cursor.
pub(super) struct Bulb {
    pub editor: Entity<EditorState>,
    pub at: usize,
    /// There is a fix that is right for sure.
    pub preferred: bool,
}

#[derive(Default)]
pub(super) struct CodeActions {
    pub features: host::EditorFeatures,
    /// The ways that lead from the active editor to other places.
    pub places: Vec<String>,
    pub bulb: Option<Bulb>,
    changes: u64,
    session: u64,
    seen: Option<Seen>,
    _timer: Option<Task<()>>,
    #[cfg(feature = "smoke")]
    pub place: std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>,
}

impl CodeActions {
    /// What conditions of key bindings can ask.
    pub fn context(&self) -> [(&'static str, String); 3] {
        let features = &self.features;
        let has = |on: bool| on.to_string();
        [
            (
                "editorHasHoverProvider",
                has(features.editor_has_hover_provider),
            ),
            (
                "editorHasCodeActionsProvider",
                has(features.editor_has_code_actions_provider),
            ),
            (
                "supportedCodeAction",
                features.supported_code_action.clone(),
            ),
        ]
    }

    /// Whether a command can do something in the active editor.
    pub fn allows(&self, id: &str) -> bool {
        self.features.editor_has_code_actions_provider
            && kind(id).is_none_or(|kind| supports(&self.features.supported_code_action, kind))
    }
}

/// Whether to look for actions at a cursor. Between spaces there is nothing
/// that they could be about.
fn beside_code(line: &str, column: usize) -> bool {
    let Some((before, after)) = line.split_at_checked(column) else {
        return false;
    };
    let is_code = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
    is_code(before.chars().next_back()) || is_code(after.chars().next())
}

/// Where the lightbulb goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Spot {
    pub row: usize,
    /// How many letters are before it.
    pub column: usize,
    pub gutter: bool,
}

/// The lines around a cursor, and how wide things are.
pub(super) struct Around<'a> {
    pub row: usize,
    pub column: usize,
    pub count: usize,
    pub line: &'a dyn Fn(usize) -> String,
    pub folded: &'a dyn Fn(usize) -> bool,
    /// The gutter shows something else on this line.
    pub taken: bool,
    pub space: f32,
    pub tab: usize,
}

impl Around<'_> {
    fn indent(&self) -> usize {
        let line = (self.line)(self.row);
        let mut width = 0;
        for c in line.chars() {
            match c {
                ' ' => width += 1,
                '\t' => width += self.tab - width % self.tab,
                _ => return width,
            }
        }
        // A line of spaces has no indentation.
        0
    }

    /// The place that covers no code: before indented code, on a line next to
    /// it that is empty there, or beside the line numbers.
    pub fn spot(&self) -> Option<Spot> {
        const ROOM: f32 = 22.;
        let spot = |row, column, gutter| Spot {
            row,
            column,
            gutter,
        };
        let row = self.row;
        if self.space * self.indent() as f32 > ROOM {
            return Some(spot(row, 0, false));
        }
        let free = |row: usize| {
            let line = (self.line)(row);
            line.chars().nth(1).is_none() || line.starts_with(char::is_whitespace)
        };
        let last = row + 1 >= self.count;
        let gutter = Some(spot(row, 0, true));
        let next = if row > 0 && !(self.folded)(row - 1) {
            let (before, after) = (free(row - 1), !last && free(row + 1));
            if !before && !after && !self.taken {
                return gutter;
            }
            if before || last {
                row - 1
            } else if after || free(row) {
                row + 1
            } else {
                row
            }
        } else if row == 0 && (last || !free(row + 1) && !free(row)) {
            if !self.taken {
                return gutter;
            }
            row
        } else if !last && !(self.folded)(row + 1) {
            row + 1
        } else if (self.column + 1) as f32 * self.space < ROOM {
            return None;
        } else {
            row
        };
        // One letter, such as a brace, stays readable.
        let line = (self.line)(next);
        let mut letters = line.chars();
        let single =
            letters.next().is_some_and(|c| !c.is_whitespace()) && letters.all(char::is_whitespace);
        Some(spot(next, usize::from(single), false))
    }
}

impl Workbench {
    /// Runs a command for code actions. Tells whether it is one.
    pub(super) fn code_action(&mut self, id: &str, args: &Value, cx: &mut Context<Self>) -> bool {
        if !handles(id) {
            return false;
        }
        if id != FIX && !self.code_actions.allows(id) || self.active_readonly().is_some() {
            return true;
        }
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        let Some((doc, path)) = doc
            .and_then(|doc| Some((doc, doc.key()?)))
            .filter(|_| self.host.is_some())
        else {
            let text = "Open a document and load a language extension first.";
            self.message("info", text, cx);
            return true;
        };
        if !self.can_edit(doc, cx) {
            return true;
        }
        let (anchor, position) = doc.current_selection(cx);
        let line = position.line;
        let nearby: Vec<_> = (self.problems.iter())
            .filter(|problem| problem.path == path && problem.applies_to_version(doc.version))
            .filter(|problem| problem.line == line && problem.end_line == line)
            .map(|problem| Pos {
                line,
                character: problem.end_character,
            })
            .collect();
        self.send(json!({
            "type":"language", "feature":"codeAction", "command":id, "args":args, "path":path,
            "version":doc.version, "position":position, "anchor":anchor, "nearby":nearby,
        }));
        true
    }

    pub(super) fn set_editor_features(
        &mut self,
        features: host::EditorFeatures,
        cx: &mut Context<Self>,
    ) {
        self.code_actions.features = features;
        self.code_actions.changes += 1;
        cx.notify();
    }

    fn lightbulb_place(&self, w: &Window, cx: &App) -> Option<Seen> {
        let doc = self.tabs.get(self.active)?.text()?;
        let path = doc.key()?;
        let place = doc.place().or(Some(path));
        let mode = self
            .settings
            .at(place, "editor.lightbulb.enabled", doc.language());
        let mode = match mode {
            Value::Bool(false) => return None,
            Value::String(mode) if mode == "off" => return None,
            Value::String(mode) if mode == "on" => Mode::Everywhere,
            _ => Mode::Code,
        };
        if !self.can_edit(doc, cx) || !self.code_actions.allows(FIX) {
            return None;
        }
        let editor = doc.editor.read(cx);
        if !doc.editor.focus_handle(cx).is_focused(w) {
            // What was there before stays while the user is elsewhere.
            let seen = self.code_actions.seen.clone();
            return seen.filter(|seen| seen.editor == doc.editor.entity_id());
        }
        Some(Seen {
            editor: doc.editor.entity_id(),
            version: doc.version,
            selection: editor.selected_range(),
            problems: self.problem_view.generation,
            features: self.code_actions.changes,
            mode,
        })
    }

    /// Looks for actions a moment after the cursor or something else changed.
    pub(super) fn sync_lightbulb(&mut self, w: &Window, cx: &mut Context<Self>) {
        let place = self.lightbulb_place(w, cx);
        let actions = &mut self.code_actions;
        if place == actions.seen {
            return;
        }
        let same = |seen: &Seen| (actions.seen.as_ref()).is_some_and(|s| s.editor == seen.editor);
        if !place.as_ref().is_some_and(same) {
            actions.bulb = None;
        }
        actions._timer = place.is_some().then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(REST).await;
                let _ = this.update(cx, Self::ask_lightbulb);
            })
        });
        actions.seen = place;
    }

    fn ask_lightbulb(&mut self, cx: &mut Context<Self>) {
        let Some(seen) = &self.code_actions.seen else {
            return;
        };
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        let Some(doc) = doc.filter(|doc| doc.editor.entity_id() == seen.editor) else {
            return;
        };
        let text = doc.editor.read(cx).text();
        let Range { start, end } = seen.selection.clone();
        // The text can be another one since then, such as after Format Document.
        let current = seen.version == doc.version && end <= text.len();
        let beside = || {
            let at = text.offset_to_point(start);
            beside_code(&text.slice_line(at.row).to_string(), at.column)
        };
        if !current || (start == end && seen.mode != Mode::Everywhere && !beside()) {
            self.code_actions.bulb = None;
            return cx.notify();
        }
        let session = self.code_actions.session + 1;
        self.send(json!({
            "type":"codeActions", "purpose":"lightbulb", "session":session, "path":doc.key(),
            "version":doc.version, "start":Pos::at(text, start), "end":Pos::at(text, end),
        }));
        self.code_actions.session = session;
    }

    pub(super) fn code_actions_found(&mut self, found: host::CodeActions, cx: &mut Context<Self>) {
        if found.purpose == "hover" {
            return self.fixes_found(&found, cx);
        }
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        let doc = doc.filter(|doc| doc.key() == Some(&found.path) && doc.version == found.version);
        let Some(doc) = doc.filter(|_| found.session == self.code_actions.session) else {
            return;
        };
        self.code_actions.bulb = (found.count > 0).then(|| Bulb {
            editor: doc.editor.clone(),
            at: doc.editor.read(cx).cursor(),
            preferred: found.preferred,
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_needs_actions_of_its_kind() {
        let kinds = "quickfix refactor.extract source.organizeImports sourcery";
        assert!(supports(kinds, "refactor"));
        assert!(supports(kinds, "source.organizeImports"));
        assert!(supports(kinds, "source"));
        assert!(!supports(kinds, "source.fixAll"));
        assert!(!supports("sourcery", "source"));
        let mut actions = CodeActions::default();
        assert!(!actions.allows(FIX));
        actions.features.editor_has_code_actions_provider = true;
        actions.features.supported_code_action = "quickfix".into();
        assert!(actions.allows(FIX) && actions.allows(AUTO) && actions.allows(ANY));
        assert!(!actions.allows(ALL) && !actions.allows(IMPORTS));
        // Many extensions don't say which kinds they have.
        actions.features.supported_code_action.clear();
        assert!(actions.allows(REFACTOR) && actions.allows(SOURCE) && !actions.allows(AUTO));
        actions.features.supported_code_action = "quickfix".into();
        let context = actions.context().map(|(_, value)| value);
        assert_eq!(context, ["false", "true", "quickfix"]);
    }

    #[test]
    fn the_lightbulb_needs_code_beside_the_cursor() {
        assert!(!beside_code("", 0));
        assert!(!beside_code("  a", 0));
        assert!(!beside_code("  a", 1));
        assert!(beside_code("  a", 2));
        assert!(beside_code("  a", 3));
        assert!(!beside_code("a  ", 3));
        assert!(beside_code("a  ", 1));
        // The text became shorter, or has another letter there.
        assert!(!beside_code("new", 14));
        assert!(!beside_code("né", 2));
    }

    fn spot(text: &str, row: usize, column: usize, taken: bool) -> Option<Spot> {
        let lines: Vec<_> = text.split('\n').collect();
        Around {
            row,
            column,
            count: lines.len(),
            line: &|row| lines[row].to_owned(),
            folded: &|_| false,
            taken,
            space: 8.,
            tab: 4,
        }
        .spot()
    }

    #[test]
    fn the_lightbulb_covers_no_code() {
        let at = |row, column, gutter| {
            Some(Spot {
                row,
                column,
                gutter,
            })
        };
        // There is enough indentation on the line itself.
        assert_eq!(spot("aa\n    bb\ncc", 1, 5, false), at(1, 0, false));
        assert_eq!(spot("aa\n\tbb\ncc", 1, 5, false), at(1, 0, false));
        // The line above or below is free.
        assert_eq!(spot("aa\n  bb\ncc dd", 2, 0, false), at(1, 0, false));
        assert_eq!(spot("aa\nbb\n\ncc", 1, 0, false), at(2, 0, false));
        assert_eq!(spot("}\nbb\ncc", 1, 0, false), at(0, 1, false));
        // Nothing is free but the gutter.
        assert_eq!(spot("aa\nbb\ncc", 1, 0, false), at(1, 0, true));
        assert_eq!(spot("aa", 0, 0, false), at(0, 0, true));
        assert_eq!(spot("aa\nbb", 0, 0, false), at(0, 0, true));
        assert_eq!(spot("aa\n\nbb", 0, 0, false), at(1, 0, false));
        // The last line uses the one above it.
        assert_eq!(spot("aa\nbb", 1, 0, true), at(0, 0, false));
        assert_eq!(spot("aa\nbb", 0, 0, true), at(0, 0, false));
    }
}
