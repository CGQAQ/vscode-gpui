//! What text editors show besides their text. Every window that has editors
//! brings this up to date before it is drawn, and shows what is open over its
//! own editors.
use super::*;
use crate::workbench::bound;
use gpui::AnyElement;

impl Workbench {
    /// Let everything around the texts follow them.
    pub(super) fn sync_editors(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let leads = self.leads(w, cx);
        self.wake_browsers(w, cx);
        self.sync_linked(w, cx);
        self.tell_chosen_cell();
        self.sync_right_sides(w, cx);
        self.sync_finders(cx);
        self.sync_merges(cx);
        self.sync_highlight_peers(cx);
        self.sync_brackets(w, cx);
        self.sync_large_files(w, cx);
        self.sync_lookalikes(cx);
        self.sync_control_letters(cx);
        self.sync_line_ends(w, cx);
        self.sync_book_outlines(cx);
        self.sync_crumbs(w, cx);
        self.sync_search_marks(cx);
        self.sync_walked_problem(cx);
        self.sync_gutters(cx);
        if self.is_over(self.quick_diff_host(), w) {
            self.sync_quick_diff(w, cx);
        }
        let point = self.debug.widget.as_ref();
        if self.is_over(point.map(|widget| &widget.editor), w) {
            self.sync_point_widget(w, cx);
        }
        self.sync_folding(w, cx);
        self.sync_cell_points(cx);
        self.sync_new_points(cx);
        self.sync_compared_texts(w, cx);
        self.sync_covered(cx);
        if leads {
            self.sync_diff_viewer(w, cx);
            self.sync_conditions(w, cx);
        }
        self.sync_menus(w, cx);
        self.sync_sticky(cx);
        self.sync_lenses(cx);
        self.sync_symbols(cx);
        if self.is_over(self.peek_editor(), w) {
            self.sync_peek(w, cx);
        }
        self.sync_editor_spacers(cx);
        self.sync_right_spaces(cx);
        self.sync_document_links(cx);
        self.sync_blame(false, cx);
        self.sync_group_titles(cx);
        self.follow_scrolling(cx);
        self.sync_detection(cx);
        self.sync_language_windows();
        self.sync_over_editors(leads, w, cx);
    }

    fn sync_over_editors(&mut self, leads: bool, w: &mut Window, cx: &mut Context<Self>) {
        let here = |editor: Option<&Entity<EditorState>>| match editor {
            Some(editor) => self.draws(editor, w),
            None => leads,
        };
        let hover = here(self.hovers.editor());
        let color = here(self.colors.standalone.as_ref().map(|open| &open.editor));
        let actions = here(self.action_list.open.as_ref().map(|open| &open.editor));
        let read = match self.accessible_view() {
            Some(view) => bound::is_born_in(view.editor.entity_id(), w),
            None => leads,
        };
        if hover {
            self.sync_hover(w, cx);
        }
        if color {
            self.sync_color_picker(w, cx);
        }
        if actions {
            self.sync_actions(w, cx);
        }
        if leads {
            self.sync_lightbulb(w, cx);
            self.sync_signals(w, cx);
        }
        if read {
            self.sync_accessible_view(w, cx);
        }
    }

    /// Whether a window has the editor below something. The main window looks
    /// after what lost its editor.
    fn is_over(&self, editor: Option<&Entity<EditorState>>, w: &Window) -> bool {
        match editor {
            Some(editor) => self.draws(editor, w),
            None => !self.auxiliary.has(w),
        }
    }

    /// The toolbar of a suggestion in the text, and the accessible view.
    pub(super) fn below_questions(
        &self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut parts = vec![];
        let toolbar = self.inline.toolbar().map(|(editor, ..)| editor);
        if self.inline.toolbar_visible() && toolbar.is_some_and(|editor| self.draws(&editor, w)) {
            parts.extend(self.inline_toolbar(cx).map(IntoElement::into_any_element));
        }
        let view = self.accessible_view();
        if view.is_some_and(|view| bound::is_born_in(view.editor.entity_id(), w)) {
            let panel = self.accessible_panel(w, cx);
            parts.extend(panel.map(IntoElement::into_any_element));
        }
        parts
    }

    /// Suggestions, hints, the hover, colors and actions of the editors here.
    pub(super) fn over_editors(&self, w: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts = vec![];
        let suggests = self.completion.menu().is_some() || self.signatures.visible.is_some();
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        let doc = doc.filter(|doc| suggests && self.draws(&doc.editor, w));
        if let Some(doc) = doc {
            let editor = doc.editor.clone();
            parts.push(self.editor_overlays(editor, cx).into_any_element());
        }
        let is_here = |editor: Option<&Entity<EditorState>>| {
            editor.is_some_and(|editor| self.draws(editor, w))
        };
        if !self.accessible.reads_hover() && is_here(self.hovers.editor()) {
            let hover = self.hover_overlay(cx);
            parts.extend(hover.map(IntoElement::into_any_element));
        }
        if is_here(self.colors.standalone.as_ref().map(|open| &open.editor)) {
            let color = self.color_overlay(cx);
            parts.extend(color.map(IntoElement::into_any_element));
        }
        if is_here(self.action_list.open.as_ref().map(|open| &open.editor)) {
            let actions = self.action_overlay(cx);
            parts.extend(actions.map(IntoElement::into_any_element));
        }
        parts
    }
}
