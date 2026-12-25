//! Files can be dragged from an Explorer row or the platform file manager.
//! Only an explicit Shift-drop asks extension providers for document edits.
use super::*;
use gpui_kit::component::input::InputHitArea;

pub(super) struct FileDrag {
    pub owner: gpui::EntityId,
    paths: std::cell::OnceCell<Vec<PathBuf>>,
    /// The symbol of the file that comes from Outline.
    pub part: Option<Part>,
}

/// Where a symbol starts and ends.
pub(super) type Part = (Pos, Pos);

impl FileDrag {
    pub fn paths(&self) -> &[PathBuf] {
        self.paths.get().map_or(&[], Vec::as_slice)
    }
}

struct Preview {
    label: String,
    copies: bool,
    inserts: bool,
}

const ENABLED: &str = "editor.dropIntoEditor.enabled";
const PREFERENCES: &str = "editor.dropIntoEditor.preferences";

// Resolve the selected paths once, at drag start. Rendering a scrolled tree
// must not walk all rows or clone thousands of selected paths every frame.
pub(super) fn source(row: Stateful<Div>, path: PathBuf, cx: &Context<Workbench>) -> Stateful<Div> {
    let entity = cx.weak_entity();
    let drag = FileDrag {
        owner: cx.entity_id(),
        paths: Default::default(),
        part: None,
    };
    row.on_drag(drag, move |item, _, _, cx| {
        let paths = item.paths.get_or_init(|| {
            if let Some(view) = entity.upgrade() {
                let app = view.read(cx);
                if app.explorer.selection.contains(&path) {
                    return app.explorer.selection.targets(&app.workspace, true);
                }
            }
            vec![path.clone()]
        });
        let label = if paths.len() == 1 {
            name(&paths[0])
        } else {
            format!("{} items", paths.len())
        };
        let inserts = entity
            .upgrade()
            .is_none_or(|view| view.read(cx).drops_into_text());
        cx.new(|_| Preview {
            label,
            copies: true,
            inserts,
        })
    })
}

/// A symbol that an editor can show, with the file that it is in.
pub(super) fn symbol(
    row: Stateful<Div>,
    path: &Path,
    title: &str,
    part: Part,
    cx: &Context<Workbench>,
) -> Stateful<Div> {
    let entity = cx.weak_entity();
    let drag = FileDrag {
        owner: cx.entity_id(),
        paths: vec![path.to_owned()].into(),
        part: Some(part),
    };
    let label = title.to_owned();
    row.on_drag(drag, move |_, _, _, cx| {
        let app = entity.upgrade();
        let inserts = app.is_none_or(|app| app.read(cx).drops_into_text());
        cx.new(|_| Preview {
            label: label.clone(),
            copies: false,
            inserts,
        })
    })
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        let copies = self.copies.then_some(match cfg!(target_os = "macos") {
            true => "Option to copy",
            false => "Ctrl to copy",
        });
        let inserts = self.inserts.then_some("Shift to insert");
        let hints: Vec<_> = copies.into_iter().chain(inserts).collect();
        div()
            .max_w(px(300.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(3.))
            .raised(colors)
            .bg(theme::line(cx, "editorGroup.dropIntoPromptBackground"))
            .text_color(theme::line(cx, "editorGroup.dropIntoPromptForeground"))
            .border_1()
            .border_color(theme::line(cx, "editorGroup.dropIntoPromptBorder"))
            .text_size(px(12.))
            .child(div().truncate().child(self.label.clone()))
            .when(!hints.is_empty(), |s| {
                s.child(label(hints.join(" · ")).text_color(rgb(colors.dim)))
            })
    }
}

pub(super) fn folder_target(
    row: Stateful<Div>,
    folder: PathBuf,
    cx: &Context<Workbench>,
) -> Stateful<Div> {
    let back = theme::line(cx, "list.dropBackground");
    let edge = theme::line(cx, "contrastActiveBorder");
    let mark = move |s: gpui::StyleRefinement| s.bg(back).border_1().border_color(edge);
    let owner = cx.entity_id();
    let target = folder.clone();
    row.drag_over::<FileDrag>(move |s, drag, _, _| match drag.part {
        Some(_) => s,
        None => mark(s),
    })
    .drag_over::<gpui::ExternalPaths>(move |s, _, _, _| mark(s))
    .on_drop(cx.listener(move |app, drag: &FileDrag, window, cx| {
        if drag.owner == owner && drag.part.is_none() {
            app.drop_into(drag.paths(), &folder, window, cx);
        }
    }))
    .on_drop(
        cx.listener(move |app, drag: &gpui::ExternalPaths, window, cx| {
            app.drop_outside(drag.paths(), &target, window, cx);
        }),
    )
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
    /// Whether Shift inserts dropped files into the text of some editor.
    pub(super) fn drops_into_text(&self) -> bool {
        self.settings.get(ENABLED, "") != false
    }

    pub(super) fn file_drop(
        &mut self,
        target: gpui::EntityId,
        paths: &[PathBuf],
        part: Option<Part>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The pointer may have been at an edge before Shift was down. The mark
        // of a split there would catch the next drop.
        self.drop_target = None;
        if !valid_paths(paths) {
            self.message("warn", "Drop up to 64 files with valid local paths.", cx);
            return;
        }
        // The same file can be open in several groups.
        let found = self.tabs.iter().position(|tab| {
            (matches!(tab, Tab::Linked(_)) || tab.open_text().is_some())
                && (tab.text_editor()).is_some_and(|editor| editor.entity_id() == target)
        });
        let Some((ix, doc)) = found.and_then(|ix| Some((ix, self.text_of(ix)?))) else {
            return;
        };
        if !self.groups.visible(ix) {
            return;
        }
        let option = |key| self.settings.at(doc.path.as_deref(), key, doc.language());
        let preferences = option(PREFERENCES).clone();
        let chooses = self.offers_choices(true, doc.path.as_deref(), doc.language());
        if !window.modifiers().shift || option(ENABLED) == false {
            if ix != self.active {
                self.activate(ix, window, cx);
            }
            self.let_in(paths.to_vec(), window, cx, move |app, paths, window, cx| {
                for path in paths {
                    app.open_file(&path, part.map(|part| part.0), window, cx);
                    app.select_part(&path, part, cx);
                }
            });
            return;
        }
        let (Some(path), Some(editor)) =
            (doc.key().map(Path::to_owned), self.tabs[ix].text_editor())
        else {
            return;
        };
        let state = editor.read(cx);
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
        self.activate(ix, window, cx);
        if self.host.is_some() || self.start_host(window, cx) {
            // As VS Code writes a place behind an address.
            let part = part.map(|(start, end)| {
                let [from, to] =
                    [start, end].map(|at| format!("{},{}", at.line + 1, at.character + 1));
                format!("{from}-{to}")
            });
            self.send(json!({"type":"dropFiles", "path":path, "version":version,
                "position":position, "paths":paths, "part":part, "chooses":chooses,
                "preferences":preferences}));
        }
    }

    /// A symbol that was dropped is selected in its file.
    pub(super) fn select_part(&mut self, path: &Path, part: Option<Part>, cx: &mut Context<Self>) {
        let path = workspace::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        let shown = self.text_of(self.active).and_then(|doc| doc.key());
        let Some((start, end)) = part.filter(|_| shown == Some(&path)) else {
            return;
        };
        self.jump(start, end, cx);
        if let Some(editor) = self.tabs.get(self.active).and_then(Tab::editor) {
            Self::reveal_editor(editor, start, start, 2, cx);
        }
    }
}
