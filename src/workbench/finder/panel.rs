//! The find widget over the text of Output. It has the commands and keys of
//! the one in an editor, but belongs to no group.
use super::*;

/// Groups count from zero.
pub(super) const OUTPUT: u64 = u64::MAX;
pub(in crate::workbench) const CONTEXT: &str = "OutputText";
/// Output has a size of its own.
pub(in crate::workbench) const LINE: f32 = 18.;

impl Workbench {
    pub(super) fn output_place(&self) -> Option<(&Entity<EditorState>, Rules)> {
        let editor = self.channels.editor.as_ref()?;
        let mut rules = Rules::read(&self.settings, None, "log", LINE);
        rules.top = 0.;
        Some((editor, rules))
    }

    /// Whether the keyboard is in the text of Output or in the widget over it.
    pub(super) fn finds_in_output(&self, w: &Window, cx: &App) -> bool {
        let editor = self.channels.editor.as_ref();
        editor.is_some_and(|editor| editor.focus_handle(cx).is_focused(w))
            || (self.output_finder()).is_some_and(|finder| finder.read(cx).focused(w, cx).is_some())
    }

    pub(in crate::workbench) fn output_finder(&self) -> Option<&Entity<Finder>> {
        self.finders.with_id(OUTPUT)
    }

    /// Free rows above the text, so that the widget need not cover it.
    pub(in crate::workbench) fn fit_output(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.channels.editor.clone() else {
            return;
        };
        let finder = self.output_finder().map(|finder| finder.read(cx));
        let room = finder.map_or(0, |finder| finder.rows_above(cx));
        let id = editor.entity_id();
        let old = self.finders.output_room.replace((id, room));
        // Another channel has another editor.
        let old = old.filter(|(known, _)| *known == id).map_or(0, |old| old.1);
        if old != room {
            make_room(&editor, old, room, cx);
            let rows = lenses::rows_on_top(room);
            editor.update(cx, |state, cx| state.set_spacer_provider(rows, cx));
        }
    }
}
