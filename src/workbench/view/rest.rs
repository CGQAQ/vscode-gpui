//! What is closed opens if a drag waits there: the editor of a tab, a folder
//! of a tree, or a view behind its icon.
use super::carry::Carry;
use super::file_drop::{self, FileDrag, Origin};
use super::group_drag::GroupDrag;
use super::tab_drag::TabDrag;
use super::terminal_drag::TerminalDrag;
use super::tree_drag::TreeDrag;
use super::*;
use gpui::{DragMoveEvent, ExternalPaths, Task};
use std::time::Duration;

const TAB: Duration = Duration::from_millis(1500);
const FOLDER: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) enum Held {
    Tab(String),
    /// A folder of Explorer.
    Folder(PathBuf),
    /// A row of a tree of an extension.
    Row(String, String),
}

#[derive(Default)]
pub(in crate::workbench) struct Rest(Option<(Held, Task<()>)>);

impl Workbench {
    /// Something is dragged, and the mouse is or is not over this.
    pub(super) fn rest_on(&mut self, held: &Held, here: bool, w: &Window, cx: &mut Context<Self>) {
        let known = self.rest.0.as_ref().is_some_and(|(known, _)| known == held);
        if known == here {
            return;
        }
        self.rest.0 = here.then(|| {
            let wait = match held {
                Held::Tab(_) => TAB,
                Held::Folder(_) | Held::Row(..) => FOLDER,
            };
            let waits = held.clone();
            let open = cx.spawn_in(w, async move |app, cx| {
                cx.background_executor().timer(wait).await;
                // A list can have scrolled since the mouse last moved.
                let _ = cx.update(|w, cx| {
                    if cx.has_active_drag() {
                        file_drop::repeat_move(w, cx);
                    }
                });
                let _ = app.update_here(cx, |app, w, cx| {
                    let still = app.rest.0.as_ref().is_some_and(|(held, _)| *held == waits);
                    if still && cx.has_active_drag() {
                        app.open_held(waits, w, cx);
                    }
                });
            });
            (held.clone(), open)
        });
    }

    fn open_held(&mut self, held: Held, w: &mut Window, cx: &mut Context<Self>) {
        match held {
            Held::Tab(id) => {
                let Some(ix) = self.tabs.iter().position(|tab| tab.tab_id() == id) else {
                    return;
                };
                let group = self.groups.group_of(ix);
                if let Some(group) = group.filter(|&at| self.groups.selected(at) != Some(ix)) {
                    let place = host::Placement {
                        column: Some(group as i32),
                        preserve_focus: true,
                        ..Default::default()
                    };
                    self.place_tab(ix, place, w, cx);
                }
            }
            Held::Folder(path) => {
                self.workspace.expand(&path);
                cx.notify();
            }
            Held::Row(id, handle) => {
                let trees = self.trees.iter().map(|(tree, _)| tree);
                if let Some(tree) = trees.into_iter().find(|tree| tree.id == id) {
                    self.send(json!({"type":"treeAction", "action":"unfold", "id":id,
                        "handle":handle, "version":tree.version}));
                }
            }
        }
    }

    /// A tab opens for everything that can be dragged.
    pub(super) fn opens_late(
        &self,
        tab: Stateful<Div>,
        held: Held,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        fn rests<T: 'static>(
            tab: Stateful<Div>,
            held: &Held,
            cx: &mut Context<Workbench>,
        ) -> Stateful<Div> {
            let held = held.clone();
            tab.on_drag_move(cx.listener(move |app, event: &DragMoveEvent<T>, w, cx| {
                let here = event.bounds.contains(&event.event.position);
                app.rest_on(&held, here, w, cx);
            }))
        }
        let tab = rests::<TabDrag>(tab, &held, cx);
        let tab = rests::<GroupDrag>(tab, &held, cx);
        let tab = rests::<TerminalDrag>(tab, &held, cx);
        let tab = rests::<FileDrag>(tab, &held, cx);
        let tab = rests::<ExternalPaths>(tab, &held, cx);
        let tab = rests::<TreeDrag>(tab, &held, cx);
        rests::<Carry>(tab, &held, cx)
    }

    /// A closed folder opens for files that can go there.
    pub(super) fn folder_rests(
        &self,
        row: Stateful<Div>,
        folder: &Path,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if !cx.has_active_drag() {
            return row;
        }
        let [own, other] = [(); 2].map(|_| Held::Folder(folder.to_owned()));
        let folder = folder.to_owned();
        let owner = cx.entity_id();
        row.on_drag_move(
            cx.listener(move |app, event: &DragMoveEvent<FileDrag>, w, cx| {
                let drag = event.drag(cx);
                // Nothing moves into itself.
                let fits = drag.owner == owner
                    && drag.origin == Origin::Explorer
                    && !drag.paths().iter().any(|path| folder.starts_with(path));
                let here = fits && event.bounds.contains(&event.event.position);
                app.rest_on(&own, here, w, cx);
            }),
        )
        .on_drag_move(cx.listener(
            move |app, event: &DragMoveEvent<ExternalPaths>, w, cx| {
                let here = event.bounds.contains(&event.event.position);
                app.rest_on(&other, here, w, cx);
            },
        ))
    }

    /// The icon or the name of a container shows its views for everything
    /// that can be dragged.
    pub(super) fn container_rests(
        &self,
        item: Stateful<Div>,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        fn rests<T: 'static>(
            item: Stateful<Div>,
            id: &str,
            cx: &mut Context<Workbench>,
        ) -> Stateful<Div> {
            let id = id.to_owned();
            item.on_drag_move(cx.listener(move |app, event: &DragMoveEvent<T>, w, cx| {
                let inside = event.bounds.contains(&event.event.position);
                app.hover_container(&id, inside, w, cx);
            }))
        }
        let item = rests::<Carry>(item, id, cx);
        let item = rests::<TabDrag>(item, id, cx);
        let item = rests::<GroupDrag>(item, id, cx);
        let item = rests::<TerminalDrag>(item, id, cx);
        let item = rests::<FileDrag>(item, id, cx);
        let item = rests::<TreeDrag>(item, id, cx);
        rests::<ExternalPaths>(item, id, cx).on_drag_move(file_drop::external_move)
    }
}
