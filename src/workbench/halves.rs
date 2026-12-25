//! An editor can be split inside its tab. The writable editor is always the
//! half with the keyboard. The other half shows the same text at another
//! place, or the default settings beside a file with settings.
use super::*;
use gpui::{App, Bounds, Pixels, Point};
use linked::{Position, view_id};
use profiles::Part;
use serde::{Deserialize, Serialize};
use std::{cell::Cell, rc::Rc};

pub(super) const SPLIT: &str = "workbench.action.splitEditorInGroup";
pub(super) const JOIN: &str = "workbench.action.joinEditorInGroup";
pub(super) const TOGGLE: &str = "workbench.action.toggleSplitEditorInGroup";
pub(super) const LAYOUT: &str = "workbench.action.toggleSplitEditorInGroupLayout";
pub(super) const FIRST: &str = "workbench.action.focusFirstSideEditor";
pub(super) const SECOND: &str = "workbench.action.focusSecondSideEditor";
pub(super) const OTHER: &str = "workbench.action.focusOtherSideEditor";

/// Whether the halves are beside each other or one above the other.
pub(super) const DIRECTION: &str = "workbench.editor.splitInGroupLayout";
pub(super) const SPLIT_JSON: &str = "workbench.settings.useSplitJSON";
pub(super) const SHOW_DEFAULTS: &str = "workbench.settings.openDefaultSettings";
pub(super) const SHOW_DEFAULT_KEYS: &str = "workbench.settings.openDefaultKeybindings";

/// The language of the default settings.
pub(super) const JSON: &str = "jsonc";

/// The smallest half, as the smallest group.
const LEAST: [f32; 2] = [220., 70.];

pub(super) fn handles(id: &str) -> bool {
    matches!(id, SPLIT | JOIN | TOGGLE | LAYOUT | FIRST | SECOND | OTHER)
}

/// Both commands have the same keys, and only one of them can do something.
pub(crate) fn key_context(id: &str) -> Option<&'static str> {
    match id {
        SPLIT => Some("!SplitInGroup"),
        JOIN => Some("SplitInGroup"),
        _ => None,
    }
}

pub(super) struct Half {
    /// The `view_id` of the tab.
    pub tab: u64,
    /// The editor of the tab is the second one.
    pub second: bool,
    /// How much of the room the first one has.
    pub share: f32,
    pub other: Other,
    /// Where both are in the window.
    pub area: Rc<Cell<Bounds<Pixels>>>,
}

pub(super) enum Other {
    View(Box<linked::View>),
    Defaults(Defaults),
}

/// The default settings. Unlike the other view of a file, this really has the
/// keyboard when it is chosen.
pub(super) struct Defaults {
    pub editor: Entity<EditorState>,
    in_front: bool,
    outdated: bool,
    pub version: u64,
}

/// What the session keeps of the half without the keyboard.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Saved {
    second: bool,
    share: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    defaults: bool,
    #[serde(default)]
    selection: (Pos, Pos),
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    secondary: Vec<(Pos, Pos)>,
}

impl Other {
    pub fn editor(&self) -> &Entity<EditorState> {
        match self {
            Self::View(view) => &view.editor,
            Self::Defaults(defaults) => &defaults.editor,
        }
    }
}

/// The share of the first half after a drag to a place. Both stay usable, or
/// become equal when there is no room for that.
fn share(at: f32, length: f32, least: f32) -> f32 {
    if length <= 2. * least {
        return 0.5;
    }
    at.clamp(least, length - least) / length
}

impl Workbench {
    pub(super) fn half(&self, ix: usize) -> Option<&Half> {
        let id = view_id(self.tabs.get(ix)?)?;
        self.halves.iter().find(|half| half.tab == id)
    }

    /// The `view_id` of the tab that has this editor beside its own.
    pub(super) fn tab_beside(&self, editor: gpui::EntityId) -> Option<u64> {
        let mut halves = self.halves.iter();
        let half = halves.find(|half| half.other.editor().entity_id() == editor)?;
        Some(half.tab)
    }

    /// The same text in the half without the keyboard.
    pub(super) fn mirrored(&self, ix: usize) -> Option<&linked::View> {
        match &self.half(ix)?.other {
            Other::View(view) => Some(view),
            Other::Defaults(_) => None,
        }
    }

    /// The other half with its file and its language.
    pub(super) fn other_half(
        &self,
        ix: usize,
    ) -> Option<(&Entity<EditorState>, Option<&Path>, &str)> {
        Some(match &self.half(ix)?.other {
            Other::View(view) => (&view.editor, view.path.as_deref(), &view.language),
            Other::Defaults(defaults) => (&defaults.editor, None, JSON),
        })
    }

    /// The default settings, when they had the keyboard last.
    pub(super) fn defaults_in_front(&self, ix: usize) -> Option<&Entity<EditorState>> {
        match &self.half(ix)?.other {
            Other::Defaults(defaults) if defaults.in_front => Some(&defaults.editor),
            _ => None,
        }
    }

    pub(super) fn stacks_halves(&self) -> bool {
        self.settings.get(DIRECTION, "") == "vertical"
    }

    fn can_halve(&self, ix: usize) -> bool {
        matches!(self.tabs.get(ix), Some(Tab::Doc(_) | Tab::Linked(_)))
            && !self.groups.is_inner(ix)
            && self.half(ix).is_none()
            && (self.text_of(ix)).is_some_and(|doc| self.merge_for(doc).is_none())
    }

    fn is_halved(&self, ix: usize) -> bool {
        self.half(ix).is_some()
    }

    pub(super) fn offers_halves(&self, id: &str) -> bool {
        let is_split = self.is_halved(self.active);
        match id {
            SPLIT => self.can_halve(self.active),
            JOIN | LAYOUT => is_split,
            TOGGLE => is_split || self.can_halve(self.active),
            _ => is_split || self.active_comparison().is_some(),
        }
    }

    pub(super) fn halves_facts(&self, ix: usize) -> [(&'static str, bool); 2] {
        [
            ("activeEditorCanSplitInGroup", self.can_halve(ix)),
            ("sideBySideEditorActive", self.is_halved(ix)),
        ]
    }

    pub(super) fn halves_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.offers_halves(id) {
            return;
        }
        let ix = self.active;
        let is_split = self.half(ix).is_some();
        match id {
            LAYOUT => {
                let next = match self.stacks_halves() {
                    true => "horizontal",
                    false => "vertical",
                };
                let workspace = self.settings.workspace.get(DIRECTION).is_some();
                self.set_preference(workspace, DIRECTION, json!(next), cx);
            }
            SPLIT | TOGGLE if !is_split => {
                self.sync_linked(w, cx);
                let view = self.linked_view(ix, w, cx);
                self.add_half(ix, Other::View(Box::new(view)));
                self.sync_diagnostics(cx);
                self.keep_preview(ix, cx);
            }
            JOIN | TOGGLE => {
                let id = view_id(&self.tabs[ix]);
                self.halves.retain(|half| Some(half.tab) != id);
                self.focus_editor(w, cx);
            }
            _ if !is_split => {
                let side = match id {
                    FIRST => diff::commands::SECONDARY,
                    SECOND => diff::commands::PRIMARY,
                    _ => diff::commands::OTHER,
                };
                self.comparison_command(side, None, w, cx);
            }
            _ => self.focus_half(ix, id, w, cx),
        }
        cx.notify();
    }

    fn add_half(&mut self, ix: usize, other: Other) {
        let Some(tab) = view_id(&self.tabs[ix]) else {
            return;
        };
        self.halves.retain(|half| half.tab != tab);
        self.halves.push(Half {
            tab,
            second: true,
            share: 0.5,
            other,
            area: Default::default(),
        });
    }

    fn focus_half(&mut self, ix: usize, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(half) = self.half(ix) else { return };
        let second = half.second != self.defaults_in_front(ix).is_some();
        let wanted = match id {
            FIRST => false,
            SECOND => true,
            _ => !second,
        };
        if wanted != second {
            self.choose_other_half(ix, w, cx);
        }
        self.focus_editor(w, cx);
    }

    /// The other half gets the keyboard. The writable editor goes there and
    /// takes its place, so that the text has one history.
    fn choose_other_half(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.sync_linked(w, cx);
        let id = view_id(&self.tabs[ix]);
        let Some(half) = self.halves.iter_mut().find(|half| Some(half.tab) == id) else {
            return;
        };
        match &mut half.other {
            Other::Defaults(defaults) => defaults.in_front = !defaults.in_front,
            Other::View(view) => {
                let Tab::Doc(doc) = &mut self.tabs[ix] else {
                    return;
                };
                let old = Position::capture(doc.editor.read(cx));
                let next = view.position(cx);
                self.folding.exchange(&doc.editor, &view.editor);
                linked::exchange_folds(&doc.editor, &view.editor, cx);
                doc.editor.update(cx, |state, cx| next.restore(state, cx));
                view.editor.update(cx, |state, cx| old.restore(state, cx));
                half.second = !half.second;
                doc.snippet = None;
                let goal = self.tabs[ix].tab_id();
                self.cursor_goals.remove(&goal);
            }
        }
        cx.notify();
    }

    /// Whether an editor already is the one with the keyboard in its tab.
    pub(super) fn is_current_half(&self, tab: u64, editor: gpui::EntityId) -> bool {
        let Some(ix) = self.tabs.iter().position(|one| view_id(one) == Some(tab)) else {
            return true;
        };
        self.is_active(ix)
            && (self.defaults_in_front(ix)).is_some_and(|own| own.entity_id() == editor)
    }

    /// The mouse chose the other half of a tab.
    pub(super) fn take_half(&mut self, tab: u64, w: &mut Window, cx: &mut Context<Self>) {
        let place = |app: &Self| (app.tabs.iter()).position(|one| view_id(one) == Some(tab));
        let Some(ix) = place(self) else { return };
        let in_front = self.defaults_in_front(ix).is_some();
        if !self.is_active(ix) || matches!(self.tabs[ix], Tab::Linked(_)) {
            self.activate(ix, w, cx);
        }
        let Some(ix) = place(self) else { return };
        if !in_front {
            self.choose_other_half(ix, w, cx);
        }
        self.focus_editor(w, cx);
    }

    /// The tab and the side of a view without the keyboard.
    pub(super) fn half_of(&self, editor: &Entity<EditorState>) -> Option<(u64, bool)> {
        let mut halves = self.halves.iter();
        let half = halves.find(|half| half.other.editor() == editor)?;
        Some((half.tab, !half.second))
    }

    /// Go to one side of a tab.
    pub(super) fn enter_half(
        &mut self,
        tab: u64,
        second: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut halves = self.halves.iter();
        if halves.any(|half| half.tab == tab && half.second != second) {
            return self.take_half(tab, w, cx);
        }
        if let Some(ix) = (self.tabs.iter()).position(|one| view_id(one) == Some(tab)) {
            self.activate(ix, w, cx);
        }
    }

    pub(super) fn drag_halves(&mut self, tab: u64, at: Point<Pixels>) {
        let axis = usize::from(self.stacks_halves());
        let Some(half) = self.halves.iter_mut().find(|half| half.tab == tab) else {
            return;
        };
        let area = half.area.get();
        let at = [at.x - area.left(), at.y - area.top()][axis];
        let length = [area.size.width, area.size.height][axis];
        half.share = share(at.into(), length.into(), LEAST[axis]);
    }

    pub(super) fn even_halves(&mut self, tab: u64) {
        if let Some(half) = self.halves.iter_mut().find(|half| half.tab == tab) {
            half.share = 0.5;
        }
    }

    pub(super) fn half_id(&self, ix: usize) -> u64 {
        self.half(ix).map_or(0, |half| half.tab)
    }

    /// Know the selections of the other half for the session.
    pub(super) fn half_moved(&mut self, editor: &Entity<EditorState>, cx: &App) {
        let views = self
            .halves
            .iter_mut()
            .filter_map(|half| match &mut half.other {
                Other::View(view) => Some(view),
                Other::Defaults(_) => None,
            });
        for view in views.filter(|view| view.editor == *editor) {
            (view.selection, view.secondary) = document::selections(editor.read(cx));
        }
    }

    /// Commands for the text would change the settings beside the defaults.
    pub(super) fn defaults_refuse(&self, id: &str) -> bool {
        self.defaults_in_front(self.active).is_some() && quick_diff::acts_on_text(id)
    }

    /// Give the other halves the text of their documents, and drop those of
    /// tabs that are closed.
    pub(super) fn sync_halves(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.halves.is_empty() {
            return;
        }
        let mut halves = std::mem::take(&mut self.halves);
        halves.retain_mut(|half| {
            let mut tabs = self.tabs.iter();
            let Some(ix) = tabs.position(|tab| view_id(tab) == Some(half.tab)) else {
                return false;
            };
            match &mut half.other {
                Other::View(view) => {
                    let Some(doc) = (self.model_index(ix)).and_then(|ix| self.tabs[ix].doc())
                    else {
                        return false;
                    };
                    if let Some((editor, edits, ranges)) = view.follow(doc, cx) {
                        let (text, version) = (doc.text.clone(), doc.version);
                        self.colors_edited(editor.entity_id(), &edits);
                        self.folds_edited(editor.entity_id(), &edits);
                        let keep = tracked::Keep::Top;
                        self.edit_text(&editor, &edits, &text, ranges, keep, w, cx);
                        self.decorations.follow(&editor, &edits, version, cx);
                    }
                }
                Other::Defaults(defaults) => {
                    let own = self.tabs[ix].editor();
                    if own.is_some_and(|editor| editor.focus_handle(cx).is_focused(w)) {
                        defaults.in_front = false;
                    }
                    if std::mem::take(&mut defaults.outdated) {
                        let text = self.default_settings();
                        defaults.version += 1;
                        defaults.editor.update(cx, |state, cx| {
                            let y = state.scroll_y_f64();
                            state.set_value(text, w, cx);
                            state.set_scroll_y_f64(y, cx);
                        });
                    }
                }
            }
            true
        });
        self.halves = halves;
    }

    /// Extensions brought other settings.
    pub(super) fn outdate_defaults(&mut self) {
        for half in &mut self.halves {
            if let Other::Defaults(defaults) = &mut half.other {
                defaults.outdated = true;
            }
        }
    }

    fn defaults(&self, w: &mut Window, cx: &mut Context<Self>) -> Other {
        let text = self.default_settings();
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(w, cx)
                .language(document::highlighter(JSON))
                .indent_guides(false)
                .searchable(false)
                .default_value(text);
            state.set_readonly(true, cx);
            state
        });
        bound::born(&editor, w, cx);
        Other::Defaults(Defaults {
            editor,
            in_front: false,
            outdated: false,
            version: 0,
        })
    }

    /// A file with settings can show the defaults beside it. Called when it
    /// opens in a tab.
    pub(super) fn show_defaults_beside(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let wanted = [SPLIT_JSON, SHOW_DEFAULTS];
        if !wanted.iter().any(|key| self.settings.get(key, "") == true)
            || !self.can_halve(ix)
            || !(self.tabs[ix].path()).is_some_and(|path| self.is_settings_file(path))
        {
            return;
        }
        let defaults = self.defaults(w, cx);
        self.add_half(ix, defaults);
        cx.notify();
    }

    fn is_settings_file(&self, path: &Path) -> bool {
        let user = self.profiles.file(Part::Settings);
        let folders = self.workspace.project.folders.iter();
        user.is_ok_and(|user| user == path)
            || (folders.map(|folder| folder.path.join(".vscode/settings.json")))
                .any(|file| file == path)
    }

    pub(super) fn saved_half(&self, ix: usize) -> Option<Saved> {
        let half = self.half(ix)?;
        let mut saved = Saved {
            second: half.second,
            share: half.share,
            defaults: true,
            ..Default::default()
        };
        if let Other::View(view) = &half.other {
            saved.defaults = false;
            saved.selection = view.selection;
            saved.secondary = view.secondary.clone();
        }
        Some(saved)
    }

    pub(super) fn restore_half(
        &mut self,
        ix: usize,
        saved: &Saved,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_halve(ix) {
            return;
        }
        let other = if saved.defaults {
            self.defaults(w, cx)
        } else {
            let mut view = self.linked_view(ix, w, cx);
            multi_cursor::set(&view.editor, saved.selection, &saved.secondary, cx);
            (view.selection, view.secondary) = document::selections(view.editor.read(cx));
            Other::View(Box::new(view))
        };
        self.add_half(ix, other);
        if let Some(half) = self.halves.last_mut() {
            half.second = saved.second;
            half.share = saved.share.clamp(0.05, 0.95);
        }
    }

    /// A copy of an editor in another group is split as well.
    pub(super) fn copy_half(
        &mut self,
        source: usize,
        copy: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(saved) = self.saved_half(source) else {
            return;
        };
        self.restore_half(copy, &saved, w, cx);
        let (Some(from), Some(to)) = (self.half(source), self.half(copy)) else {
            return;
        };
        let place = Position::capture(from.other.editor().read(cx));
        let to = to.other.editor().clone();
        to.update(cx, |state, cx| place.restore(state, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_halves_stay_usable() {
        assert_eq!(share(500., 1000., 220.), 0.5);
        assert_eq!(share(-10., 1000., 220.), 0.22);
        assert_eq!(share(990., 1000., 220.), 0.78);
        assert_eq!(share(10., 400., 220.), 0.5);
    }

    #[test]
    fn one_key_splits_and_joins() {
        for id in [SPLIT, JOIN, TOGGLE, LAYOUT, FIRST, SECOND, OTHER] {
            assert!(handles(id));
            let row = COMMANDS.iter().find(|row| row.0 == id).unwrap();
            assert_eq!(!row.2.is_empty(), key_context(id).is_some(), "{id}");
            assert!(row.1.starts_with("View: "));
        }
    }

    #[test]
    fn the_session_keeps_the_place_of_the_other_half() {
        let at = Pos {
            line: 3,
            character: 4,
        };
        let saved = Saved {
            second: true,
            share: 0.25,
            selection: (at, at),
            ..Default::default()
        };
        let text = serde_json::to_value(&saved).unwrap();
        assert!(text.get("defaults").is_none());
        assert_eq!(serde_json::from_value::<Saved>(text).unwrap(), saved);
        let old = json!({"second": false, "share": 0.5, "defaults": true});
        assert!(serde_json::from_value::<Saved>(old).unwrap().defaults);
    }
}
