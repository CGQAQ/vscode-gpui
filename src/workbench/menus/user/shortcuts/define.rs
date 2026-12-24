//! Records a shortcut over keybindings.json and writes a rule for it.
use super::*;
use crate::workbench::view::roles::Spoken;
use gpui::{Div, Role, div, px, rgb};

pub(in crate::workbench) const DEFINE: &str = "editor.action.defineKeybinding";

const KEYS: &str = "cmd-k cmd-k";

pub(in crate::workbench) struct Define {
    editor: Entity<EditorState>,
    focus: FocusHandle,
    keys: Vec<KeybindingKeystroke>,
    notice: String,
    _blur: Subscription,
}

impl Workbench {
    /// Whether an editor shows the keyboard shortcuts of the user.
    pub(in crate::workbench) fn edits_shortcuts(&self, path: Option<&Path>) -> bool {
        let Some(path) = path.filter(|p| p.file_name().is_some_and(|n| n == "keybindings.json"))
        else {
            return false;
        };
        let own = self.profiles.file(profiles::Part::Keys);
        own.is_ok_and(|own| own == path || workspace::canonicalize(&own).is_ok_and(|p| p == path))
    }

    fn shortcut_editor(&self) -> Option<&Document> {
        (self.tabs.get(self.active).and_then(Tab::doc))
            .filter(|doc| self.edits_shortcuts(doc.path.as_deref()))
    }

    pub(in crate::workbench) fn document_context(&self, doc: &Document) -> gpui::KeyContext {
        let context = gpui::KeyContext::parse(self.editor_context(&doc.editor));
        let mut context = context.unwrap_or_default();
        if self.edits_shortcuts(doc.path.as_deref()) {
            context.add("KeyFile");
        }
        context
    }

    pub(in crate::workbench) fn can_define_shortcut(&self) -> bool {
        self.shortcut_editor().is_some()
    }

    pub(in crate::workbench) fn define_shortcut(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.shortcut_editor().map(|doc| doc.editor.clone()) else {
            return;
        };
        editor.update(cx, scrolling::nearest);
        let focus = cx.focus_handle();
        let blur = cx.on_blur(&focus, w, |app, _, cx| {
            app.contributions.define = None;
            cx.notify();
        });
        w.focus(&focus, cx);
        self.contributions.define = Some(Define {
            editor,
            focus,
            keys: vec![],
            notice: String::new(),
            _blur: blur,
        });
        cx.notify();
    }

    /// Take every key while a shortcut is recorded.
    pub(super) fn define_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let os = cx.platform_info().os;
        let Some(define) = &mut self.contributions.define else {
            return false;
        };
        if !define.focus.is_focused(w) {
            return false;
        }
        cx.notify();
        define.notice.clear();
        let plain = !key.modifiers.modified();
        match key.key.as_str() {
            "enter" if plain => {
                let define = self.contributions.define.take().unwrap();
                self.insert_shortcut(define, w, cx);
            }
            "escape" if plain && define.keys.is_empty() => {
                w.focus(&define.editor.focus_handle(cx), cx);
                self.contributions.define = None;
            }
            "escape" if plain => define.keys.clear(),
            _ if key.is_modifier_key() => {}
            _ => match recorded(key, false, os) {
                Ok(stroke) => {
                    if define.keys.len() == 2 {
                        define.keys.clear();
                    }
                    define.keys.push(stroke);
                }
                Err(error) => define.notice = error.to_string(),
            },
        }
        true
    }

    fn insert_shortcut(&mut self, define: Define, w: &mut Window, cx: &mut Context<Self>) {
        w.focus(&define.editor.focus_handle(cx), cx);
        let Some(doc) = self.shortcut_editor() else {
            return;
        };
        if define.keys.is_empty() || doc.editor != define.editor || doc.readonly.is_some() {
            return;
        }
        let key = defaults::json_keys(&define.keys, cx.platform_info().os);
        let cursor = doc.editor.read(cx).cursor();
        let (text, stops) = insert::rule(&doc.text, cursor, &key, doc.indent);
        self.insert_suggestion(text, None, stops, w, cx);
    }

    /// What floats over keybindings.json: the recorder or the button for it.
    pub(in crate::workbench) fn define_overlay(
        &self,
        doc: &Document,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.edits_shortcuts(doc.path.as_deref()) || doc.readonly.is_some() {
            return None;
        }
        let p = theme::palette(cx);
        let os = cx.platform_info().os;
        let layer = div().absolute().flex();
        let Some(define) = (self.contributions.define.as_ref()).filter(|d| d.editor == doc.editor)
        else {
            let keys = self.palette_shortcut(DEFINE, KEYS, cx);
            let title = if keys.is_empty() {
                "Define Keybinding".to_owned()
            } else {
                format!("Define Keybinding ({keys})")
            };
            return Some(
                layer.right(px(28.)).bottom(px(18.)).child(
                    div()
                        .id("define-keybinding")
                        .named(Role::Button, title.clone())
                        .occlude()
                        .cursor_pointer()
                        .px(px(12.))
                        .py(px(4.))
                        .rounded(px(4.))
                        .text_size(px(12.))
                        .filled(p)
                        .hover(move |s| s.bg(rgb(p.button_hover)))
                        .child(title)
                        .on_click(cx.listener(|app, _, w, cx| {
                            cx.stop_propagation();
                            app.define_shortcut(w, cx);
                        })),
                ),
            );
        };
        let mut output = view::row().justify_center();
        for (i, key) in define.keys.iter().enumerate() {
            if i > 0 {
                output = output.child("chord to");
            }
            output = output.child(view::keycaps(std::slice::from_ref(key), cx));
        }
        let text = defaults::json_keys(&define.keys, os);
        Some(
            layer.inset_0().items_center().justify_center().child(
                div()
                    .id("define-keys")
                    .named(Role::Dialog, "Press the keys, then Enter")
                    .track_focus(&define.focus)
                    .occlude()
                    .w(px(422.))
                    .min_h(px(110.))
                    .p(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .rounded(px(6.))
                    .shadow_lg()
                    .border_1()
                    .border_color(rgb(p.input_border))
                    .bg(rgb(p.picker))
                    .text_color(rgb(p.text))
                    .text_size(px(13.))
                    .text_center()
                    .child("Press desired key combination and then press ENTER.")
                    .child(
                        div()
                            .h(px(26.))
                            .px(px(6.))
                            .py(px(3.))
                            .border_1()
                            .border_color(rgb(p.accent))
                            .bg(rgb(p.input))
                            .child(text),
                    )
                    .child(output)
                    .when(!define.notice.is_empty(), |s| {
                        s.child(div().text_color(rgb(p.dim)).child(define.notice.clone()))
                    }),
            ),
        )
    }
}
