//! Files can be dragged from an Explorer row or the platform file manager.
//! Only an explicit Shift-drop asks extension providers for document edits.
use super::*;
use gpui_kit::component::input::InputHitArea;

#[derive(Clone)]
pub(super) struct FileDrag {
    pub owner: gpui::EntityId,
    pub path: PathBuf,
}

impl Render for FileDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        div()
            .max_w(px(300.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(3.))
            .shadow_md()
            .bg(rgb(colors.tab))
            .text_color(rgb(colors.tab_text))
            .text_size(px(12.))
            .child(div().truncate().child(name(&self.path)))
            .child(label("Hold Shift to insert").text_color(rgb(colors.dim)))
    }
}

// Only native, JSON-representable paths may cross the extension host pipe.
pub(super) fn valid_paths(paths: &[PathBuf]) -> bool {
    (1..=64).contains(&paths.len())
        && paths.iter().all(|path| {
            path.is_absolute() && path.to_str().is_some_and(|name| !name.contains('\0'))
        })
}

// GPUI converts platform drags to mouse events after updating its input
// modality. After typing, hitboxes otherwise stay in keyboard mode and
// suppress the drop. Re-dispatch the pointer move once after that event.
pub(super) fn external_move(
    event: &gpui::DragMoveEvent<gpui::ExternalPaths>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    if window.last_input_was_keyboard() && event.bounds.contains(&event.event.position) {
        window.defer(cx, |window, cx| {
            if cx.has_active_drag() && window.last_input_was_keyboard() {
                window.dispatch_event(
                    gpui::PlatformInput::MouseMove(MouseMoveEvent {
                        position: window.mouse_position(),
                        modifiers: window.modifiers(),
                        pressed_button: Some(MouseButton::Left),
                    }),
                    cx,
                );
            }
        });
    }
}

impl Workbench {
    pub(super) fn file_drop(
        &mut self,
        target: gpui::EntityId,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !valid_paths(paths) {
            self.message("warn", "Drop up to 64 files with valid local paths.", cx);
            return;
        }
        let Some(ix) = self
            .tabs
            .iter()
            .position(|tab| matches!(tab, Tab::Doc(doc) if doc.editor.entity_id() == target))
        else {
            return;
        };
        if !self.groups.visible(ix) {
            return;
        }
        if !window.modifiers().shift {
            if ix != self.active {
                self.activate(ix, true, window, cx);
            }
            for path in paths {
                self.open_file(path, None, window, cx);
            }
            return;
        }
        let doc = self.tabs[ix].doc().unwrap();
        let Some(path) = doc.path.clone() else {
            self.message(
                "info",
                "Save this document before inserting dropped files.",
                cx,
            );
            return;
        };
        let state = doc.editor.read(cx);
        if state.is_composing() || !state.is_editable() || state.value() != doc.text {
            return;
        }
        let Some(hit) = state.hit_test(window.mouse_position()) else {
            return;
        };
        let InputHitArea::Text { offset, .. } = hit.area else {
            return;
        };
        if hit.spacer {
            return;
        }
        let position = Pos::at(state.text(), offset);
        let version = doc.version;
        if !self.require_trust(cx) {
            return;
        }
        self.activate(ix, true, window, cx);
        if self.host.is_some() || self.start_host(window, cx) {
            self.send(json!({"type":"dropFiles", "path":path, "version":version,
                "position":position, "paths":paths}));
        }
    }
}
