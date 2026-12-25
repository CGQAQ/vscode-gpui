//! What the area of a text takes from the keyboard and the mouse, for an
//! editor in a tab and for one inside of a comparison.
use super::*;
use gpui::AnyElement;
use gpui_kit::component::input::{Copy, Cut, Paste};

impl Workbench {
    pub(super) fn text_area(
        &self,
        editor: &Entity<EditorState>,
        doc: &Document,
        linked: bool,
        text: AnyElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let target = editor.entity_id();
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .key_context(self.document_context(doc))
            .capture_action(cx.listener(move |app, _: &Copy, window, cx| {
                app.copy_from_editor(target, false, window, cx);
            }))
            .capture_action(cx.listener(move |app, _: &Cut, window, cx| {
                if app.extension_cut(target, window, cx) {
                    cx.stop_propagation();
                } else {
                    app.copy_from_editor(target, true, window, cx);
                }
            }))
            .capture_action(cx.listener(move |app, _: &Paste, window, cx| {
                if app.automatic_paste(target, window, cx) || app.take_paste(target, window, cx) {
                    cx.stop_propagation();
                } else {
                    cx.propagate();
                }
            }))
            .on_drag_move(file_drop::external_move)
            .on_drop(
                cx.listener(move |app, drag: &file_drop::FileDrag, window, cx| {
                    if drag.owner == cx.entity_id()
                        && file_drop::valid_paths(drag.paths())
                        && drag.paths().iter().all(|path| !path.is_dir())
                    {
                        app.file_drop(target, &drag.files(), window, cx);
                    }
                }),
            )
            .on_drop(
                cx.listener(move |app, drag: &gpui::ExternalPaths, window, cx| {
                    let files = file_drop::Files::from_outside(drag.paths());
                    app.file_drop(target, &files, window, cx);
                }),
            )
            .map(|el| match linked {
                true => {
                    let editor = editor.clone();
                    el.capture_any_mouse_down(cx.listener(move |app, event, w, cx| {
                        app.press_beside(&editor, event, w, cx);
                    }))
                }
                false => el.capture_any_mouse_down(cx.listener(Self::editor_mouse_down)),
            })
            .overflow_hidden()
            .child(text)
            .children(self.lens_layer(editor, doc, cx))
            .children(self.define_overlay(editor, doc, cx))
            .children(self.line_hint_layer(editor))
    }

    /// The modified text of a comparison in its editor.
    pub(in crate::workbench) fn right_text(
        &self,
        editor: &Entity<EditorState>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ix = (self.tabs.iter()).position(|tab| tab.editor() == Some(editor))?;
        let doc = self.text_of(ix)?;
        let linked = matches!(self.tabs[ix], Tab::Linked(_));
        let readonly = linked || doc.readonly.is_some();
        let path = doc.path.as_deref();
        let text = self
            .source_editor_content(editor, path, doc.language(), Some(doc), readonly, cx)
            .into_any_element();
        let text = self
            .text_area(editor, doc, linked, text, cx)
            .size_full()
            .into_any_element();
        let area = self.with_finder(editor, (width, 0.), div().size_full().child(text), cx);
        Some(area.size_full().into_any_element())
    }
}
