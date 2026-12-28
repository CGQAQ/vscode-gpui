//! Files can be dragged from an Explorer row or the platform file manager.
//! Only an explicit Shift-drop asks extension providers for document edits.
use super::held_keys::held_keys;
use super::tree_drag::TreeDrag;
use super::*;
use gpui_kit::component::input::InputHitArea;

pub(in crate::workbench) struct FileDrag {
    pub owner: gpui::EntityId,
    pub origin: Origin,
    held: std::cell::OnceCell<Files>,
    /// It is a row of a tree of an extension.
    pub(super) tree: Option<TreeDrag>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Origin {
    /// Explorer moves its files.
    Explorer,
    /// Folders of the workspace change only their order.
    Roots,
    /// Other lists only show where a file is.
    Elsewhere,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Files {
    pub paths: Vec<PathBuf>,
    /// The place in the only file that gets selected.
    pub part: Option<Part>,
    /// They come from another program.
    outside: bool,
}

/// Where a symbol or a match starts and ends.
pub(in crate::workbench) type Part = (Pos, Pos);

/// What a row of a list stands for.
pub(super) type Place = (PathBuf, Option<Part>);

/// Where dropped files go.
#[derive(Clone, Copy)]
pub(super) enum Spot {
    /// Into a group, or into a new one at this side of it.
    Beside(usize, Option<editor_layout::Direction>),
    /// Between the tabs of a group.
    Tabs(usize, usize),
}

impl Files {
    /// Several rows can be about the same file, which opens once then.
    fn of(places: Vec<Place>) -> Self {
        let part = match &places[..] {
            [(_, part)] => *part,
            _ => None,
        };
        let mut paths: Vec<PathBuf> = vec![];
        for (path, _) in places {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        Self {
            paths,
            part,
            outside: false,
        }
    }

    /// Files from another program.
    pub fn from_outside(paths: &[PathBuf]) -> Self {
        Self {
            paths: paths.to_vec(),
            part: None,
            outside: true,
        }
    }

    /// The keys that say what to do with them.
    pub(super) fn keys(&self, w: &Window) -> gpui::Modifiers {
        match self.outside {
            true => held_keys(w),
            false => w.modifiers(),
        }
    }

    fn title(&self) -> String {
        match &self.paths[..] {
            [path] => name(path),
            paths => format!("{} items", paths.len()),
        }
    }
}

impl FileDrag {
    fn new(origin: Origin, cx: &Context<Workbench>) -> Self {
        Self {
            owner: cx.entity_id(),
            origin,
            held: Default::default(),
            tree: None,
        }
    }

    pub fn files(&self) -> Files {
        self.held.get().cloned().unwrap_or_default()
    }

    pub fn paths(&self) -> &[PathBuf] {
        self.held.get().map_or(&[], |files| &files.paths)
    }
}

struct Preview {
    label: String,
    copies: bool,
}

pub(super) const ENABLED: &str = "editor.dropIntoEditor.enabled";
pub(super) const PREFERENCES: &str = "editor.dropIntoEditor.preferences";

// Resolve the selected paths once, at drag start. Rendering a scrolled tree
// must not walk all rows or clone thousands of selected paths every frame.
pub(super) fn source(
    row: Stateful<Div>,
    path: PathBuf,
    is_root: bool,
    cx: &Context<Workbench>,
) -> Stateful<Div> {
    let origin = match is_root {
        true => Origin::Roots,
        false => Origin::Explorer,
    };
    drag(row, origin, cx, move |app| {
        let selection = &app.explorer.selection;
        if !selection.contains(&path) {
            return vec![(path.clone(), None)];
        }
        let project = &app.workspace.project;
        let mut paths = selection.chosen(&app.workspace, true);
        // The folders of a workspace never go with their files.
        paths.retain(|path| project.is_root(path) == is_root);
        paths.into_iter().map(|path| (path, None)).collect()
    })
}

/// A row of a list that isn't about moving files. `places` has what goes with
/// it, and is asked when the drag begins.
pub(super) fn listed(
    row: Stateful<Div>,
    cx: &Context<Workbench>,
    places: impl Fn(&Workbench) -> Vec<Place> + 'static,
) -> Stateful<Div> {
    drag(row, Origin::Elsewhere, cx, places)
}

fn drag(
    row: Stateful<Div>,
    origin: Origin,
    cx: &Context<Workbench>,
    places: impl Fn(&Workbench) -> Vec<Place> + 'static,
) -> Stateful<Div> {
    let entity = cx.weak_entity();
    row.on_drag(FileDrag::new(origin, cx), move |item, offset, w, cx| {
        let files = item.held.get_or_init(|| {
            let app = entity.upgrade();
            let places = app.map(|app| places(app.read(cx)));
            Files::of(places.unwrap_or_default())
        });
        let label = files.title();
        let copies = origin == Origin::Explorer;
        let name = cx.new(|_| Preview { label, copies });
        cx.new(|_| carry::Ghost::new(name, offset, w))
    })
    .external_drag_payload(system_drag::payload)
}

/// A row of a tree of an extension with files that an editor can show.
/// `begin` tells the extension about the drag.
pub(super) fn with_tree(
    row: Stateful<Div>,
    tree: TreeDrag,
    cx: &Context<Workbench>,
    begin: impl Fn(
        &TreeDrag,
        gpui::Point<gpui::Pixels>,
        &mut Window,
        &mut gpui::App,
    ) -> Entity<carry::Ghost>
    + 'static,
    files: impl Fn(&Workbench) -> Vec<PathBuf> + 'static,
) -> Stateful<Div> {
    let entity = cx.weak_entity();
    let drag = FileDrag {
        tree: Some(tree),
        ..FileDrag::new(Origin::Elsewhere, cx)
    };
    row.on_drag(drag, move |drag, offset, w, cx| {
        drag.held.get_or_init(|| {
            let app = entity.upgrade();
            let files = app.map(|app| files(app.read(cx))).unwrap_or_default();
            Files::of(files.into_iter().map(|path| (path, None)).collect())
        });
        begin(drag.tree.as_ref().unwrap(), offset, w, cx)
    })
    .external_drag_payload(system_drag::payload)
}

/// A symbol that an editor can show, with the file that it is in.
pub(super) fn symbol(
    row: Stateful<Div>,
    path: &Path,
    title: &str,
    part: Part,
    cx: &Context<Workbench>,
) -> Stateful<Div> {
    let drag = FileDrag::new(Origin::Elsewhere, cx);
    let _ = drag.held.set(Files {
        paths: vec![path.to_owned()],
        part: Some(part),
        outside: false,
    });
    let label = title.to_owned();
    row.on_drag(drag, move |_, offset, w, cx| {
        let label = label.clone();
        let copies = false;
        let name = cx.new(|_| Preview { label, copies });
        cx.new(|_| carry::Ghost::new(name, offset, w))
    })
    .external_drag_payload(system_drag::payload)
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        let hint = self.copies.then_some(match cfg!(target_os = "macos") {
            true => "Option to copy",
            false => "Ctrl to copy",
        });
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
            .children(hint.map(|hint| label(hint).text_color(rgb(colors.dim))))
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
    let target = folder.clone();
    row.drag_over::<FileDrag>(move |s, drag, _, _| match drag.origin {
        Origin::Explorer => mark(s),
        _ => s,
    })
    .drag_over::<gpui::ExternalPaths>(move |s, _, _, _| mark(s))
    .on_drop(cx.listener(move |app, drag: &FileDrag, window, cx| {
        app.move_dropped(drag, &folder, window, cx);
    }))
    .on_drop(
        cx.listener(move |app, drag: &gpui::ExternalPaths, window, cx| {
            app.drop_outside(drag.paths(), &target, window, cx);
        }),
    )
}

const TOO_MANY: &str = "Drop up to 64 files with valid paths.";

// Only native, JSON-representable paths may cross the extension host pipe, and
// addresses of files that aren't on a disk here.
pub(super) fn valid_paths(paths: &[PathBuf]) -> bool {
    (1..=64).contains(&paths.len())
        && paths.iter().all(|path| {
            crate::remote::is(path)
                || path.is_absolute() && path.to_str().is_some_and(|name| !name.contains('\0'))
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
                repeat_move(window, cx);
            }
        });
    }
}

/// A text that takes files: with Shift they are inserted.
pub(in crate::workbench) fn on_text(
    area: Div,
    editor: &Entity<EditorState>,
    cx: &mut Context<Workbench>,
) -> Div {
    let (own, other) = (editor.clone(), editor.clone());
    area.on_drag_move(external_move)
        .on_drop(cx.listener(move |app, drag: &FileDrag, w, cx| {
            if drag.owner == cx.entity_id() {
                app.file_drop(&own, &drag.files(), w, cx);
            }
        }))
        .on_drop(cx.listener(move |app, drag: &gpui::ExternalPaths, w, cx| {
            app.file_drop(&other, &Files::from_outside(drag.paths()), w, cx);
        }))
}

/// Tell everything again where the mouse is.
pub(super) fn repeat_move(window: &mut Window, cx: &mut gpui::App) {
    let moved = MouseMoveEvent {
        position: window.mouse_position(),
        modifiers: window.modifiers(),
        pressed_button: Some(MouseButton::Left),
    };
    window.dispatch_event(gpui::PlatformInput::MouseMove(moved), cx);
}

impl Workbench {
    /// Files of the Explorer go into a folder.
    pub(super) fn move_dropped(
        &mut self,
        drag: &FileDrag,
        folder: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if drag.owner == cx.entity_id() && drag.origin == Origin::Explorer {
            self.drop_into(drag.paths(), folder, w, cx);
        }
    }

    /// Whether these can't be opened.
    pub(super) fn cannot_take(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) -> bool {
        let refused = !valid_paths(paths);
        // Some rows of lists have no file.
        if refused && !paths.is_empty() {
            self.message("warn", TOO_MANY, cx);
        }
        refused
    }

    /// Whether Shift inserts dropped files into the text of some editor.
    pub(super) fn drops_into_text(&self) -> bool {
        self.settings.get(ENABLED, "") != false
    }

    pub(super) fn file_drop(
        &mut self,
        editor: &Entity<EditorState>,
        files: &Files,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The pointer may have been at an edge before Shift was down. The mark
        // of a split there would catch the next drop.
        self.drop_target = None;
        let Files {
            ref paths, part, ..
        } = *files;
        if self.cannot_take(paths, cx) {
            return;
        }
        // The same file can be open in several groups.
        let found = self.tabs.iter().position(|tab| match tab.book() {
            Some(book) => book.cell_with(editor).is_some(),
            None => {
                (matches!(tab, Tab::Linked(_)) || tab.open_text().is_some())
                    && tab.text_editor() == Some(editor)
            }
        });
        let Some((ix, doc)) = found.and_then(|ix| {
            let is_cell = self.tabs[ix].book().is_some();
            let text = match is_cell {
                true => self.text_behind(editor.entity_id()),
                false => self.text_of(ix),
            };
            Some((ix, text?))
        }) else {
            return;
        };
        if !self.groups.visible(ix) {
            return;
        }
        let option = |key| self.settings.at(doc.place(), key, doc.language());
        let preferences = option(PREFERENCES).clone();
        let chooses = self.offers_choices(true, doc.place(), doc.language());
        if !files.keys(window).shift || option(ENABLED) == false {
            if ix != self.active {
                self.activate(ix, window, cx);
            }
            let group = self.groups.focused();
            return self.open_files(files.clone(), Spot::Beside(group, None), window, cx);
        }
        let Some(path) = doc.key().map(Path::to_owned) else {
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
        if !self.require_trust_in_folder(cx) {
            return;
        }
        if self.go_into_cell(editor, window, cx).is_none() {
            self.activate(ix, window, cx);
        }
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

    /// An Explorer without a folder takes folders and files.
    pub(super) fn takes_folders(&self, view: Div, cx: &mut Context<Self>) -> Div {
        let back = theme::line(cx, "list.dropBackground");
        view.on_drag_move(external_move)
            .drag_over::<gpui::ExternalPaths>(move |s, _, _, _| s.bg(back))
            .on_drop(cx.listener(|app, drag: &gpui::ExternalPaths, w, cx| {
                let files = Files::from_outside(drag.paths());
                if !app.cannot_take(&files.paths, cx) {
                    let group = app.open_group();
                    app.open_files(files, Spot::Beside(group, None), w, cx);
                }
            }))
    }

    /// Open what was dropped, and show the first file. Folders from another
    /// program open as well, but not between tabs.
    pub(super) fn open_files(
        &mut self,
        files: Files,
        spot: Spot,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Files {
            paths,
            part,
            outside,
        } = files;
        if outside && matches!(spot, Spot::Beside(..)) && self.open_dropped(&paths, w, cx) {
            return;
        }
        let paths: Vec<_> = paths
            .into_iter()
            .filter(|path| self.shows_file(path))
            .collect();
        if paths.is_empty() {
            return;
        }
        self.let_in(paths, w, cx, move |app, paths, w, cx| {
            let (Spot::Beside(group, _) | Spot::Tabs(group, _)) = spot;
            let id = app.groups.id(group);
            app.with_files(&paths.clone(), w, cx, move |app, went_on, w, cx| {
                // The group can have another place by now, or be gone.
                let group = app.groups.with_id(id);
                let group = group.unwrap_or_else(|| app.groups.focused());
                app.open_at(&paths, part, (spot, group), went_on, w, cx);
            });
        });
    }

    /// Files that are here open in this group. If the user has gone on to
    /// another file, that one stays in front.
    fn open_at(
        &mut self,
        paths: &[PathBuf],
        part: Option<Part>,
        (spot, group): (Spot, usize),
        went_on: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (group, behind) = match spot {
            Spot::Beside(_, side) => (self.group_beside(group, side).0, None),
            Spot::Tabs(_, slot) => {
                let tabs = self.groups.indices(group).iter().skip(slot);
                let behind = tabs.map(|&ix| self.tabs[ix].tab_id());
                (group, Some(behind.collect::<Vec<_>>()))
            }
        };
        let mut opened = vec![];
        for path in paths {
            let placement = host::Placement {
                column: Some(group as i32),
                preview: Some(false),
                background: went_on,
                ..Default::default()
            };
            let place = part.map(|part| part.0);
            let ix = self.open_file_as(path, place, true, placement, w, cx);
            self.select_part(path, part, cx);
            let ix = ix.filter(|&ix| self.groups.group_of(ix) == Some(group));
            opened.extend(ix.map(|ix| self.tabs[ix].tab_id()));
        }
        if let Some(behind) = behind {
            self.put_before(&opened, &behind, group);
        }
        let first = opened.first().filter(|_| !went_on);
        let first = first.and_then(|id| self.tabs.iter().position(|tab| tab.tab_id() == *id));
        if let Some(ix) = first {
            self.activate(ix, w, cx);
        }
    }

    /// Put tabs before the first of `behind` that isn't one of them.
    fn put_before(&mut self, opened: &[String], behind: &[String], group: usize) {
        let next = behind.iter().find(|id| !opened.contains(id));
        let place = |app: &Self, id: &String| {
            let mut tabs = app.groups.indices(group).iter();
            tabs.position(|&ix| app.tabs[ix].tab_id() == *id)
        };
        for id in opened {
            let slots = self.groups.indices(group);
            let slot = next.and_then(|id| place(self, id)).unwrap_or(slots.len());
            if let Some(from) = place(self, id) {
                self.groups.insert_at(slots[from], group, slot);
            }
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
