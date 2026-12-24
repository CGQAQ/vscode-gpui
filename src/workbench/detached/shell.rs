//! A window with editors of the main one: its tabs, and what its keys do.
//! It keeps copies of what it draws. Drawing must not read the owner, since
//! GPUI would then take this window for the owner's.
use super::*;
use gpui::FocusHandle;
use window::EditorWindow;

pub(in crate::workbench) struct Shell {
    pub owner: WeakEntity<Workbench>,
    pub id: u64,
    pub tabs: Vec<Item>,
    pub shown: Option<u64>,
    pub compact: bool,
    /// Text files that could be here, for the list of an empty window.
    pub files: Vec<File>,
    /// Whether the list covers the editor.
    pub choosing: bool,
    pub focus: FocusHandle,
    /// The zoom of the main window.
    pub zoom: f64,
    pub fit: frame::Fit,
    pub border: frame::border::Border,
    pub ways: frame::screen::Ways,
    pub edge: frame::border::Edge,
    /// Whether the app draws the menus.
    pub menus: bool,
    /// What the title of the window tells.
    told: Option<(u64, String, bool, Option<PathBuf>)>,
}

/// A tab.
#[derive(Clone, PartialEq)]
pub(in crate::workbench) struct Item {
    pub id: u64,
    pub title: SharedString,
    pub dirty: bool,
    /// Whether its tab in the main window waits for it.
    pub moved: bool,
    pub view: Entity<EditorWindow>,
}

#[derive(Clone, PartialEq)]
pub(in crate::workbench) struct File {
    pub source: WeakEntity<EditorState>,
    pub name: SharedString,
    pub folder: SharedString,
}

/// Tells the main window where this one is now.
pub(super) fn follow(
    owner: WeakEntity<Workbench>,
    id: u64,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |w, cx| {
        let placement = Placement::capture(w, cx);
        let _ = owner.update(cx, |app, _| {
            if let Some(peer) = app.detached.peer_mut(id) {
                peer.placement = placement;
            }
        });
        w.refresh();
    }
}

impl Shell {
    pub(super) fn new(
        owner: WeakEntity<Workbench>,
        id: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        sites::settle(owner.clone(), w, cx);
        let weak = cx.weak_entity();
        w.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |view, cx| view.close(cx)).unwrap_or(true)
        });
        let moved = follow(owner.clone(), id);
        cx.observe_window_bounds(w, move |_, w, cx| moved(w, cx))
            .detach();
        cx.observe_window_activation(w, |view, w, cx| {
            let (id, active) = (view.id, w.is_window_active());
            let _ = view.owner.update_here(cx, |app, main, cx| {
                let windows = &mut app.detached.windows;
                let Some(index) = windows.iter().position(|peer| peer.id == id) else {
                    return;
                };
                windows[index].active = active;
                if active {
                    windows[index..].rotate_left(1);
                }
                app.report_focus(main);
                if !active {
                    let links = app.detached.editors(id);
                    for link in links.map(|link| link.id).collect::<Vec<_>>() {
                        app.window_auto_save(link, saving::Reason::Window, main, cx);
                    }
                }
            });
        })
        .detach();
        if let Some(entity) = owner.upgrade() {
            cx.observe_here(&entity, w, |view, entity, w, cx| {
                entity.update(cx, |app, cx| view.sync(app, w, cx));
            })
            .detach();
        }
        cx.observe_global::<theme::Active>(|_, cx| cx.notify())
            .detach();
        // Platform teardown can also occur outside on_window_should_close.
        cx.on_release(|view, cx| {
            let (owner, id) = (view.owner.clone(), view.id);
            cx.defer(move |cx| {
                let _ = owner.update_here(cx, |app, w, cx| {
                    if app.detached.peer(id).is_some()
                        && !app.close_editor_window(id, false, false, w, cx)
                    {
                        // The OS already destroyed the IME surface.
                        // Keep the last committed edit and drop preedit.
                        app.detached.drop_window(id, false, cx);
                        app.focus_editor(w, cx);
                        cx.notify();
                    }
                });
            });
        })
        .detach();
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        w.set_window_title(frame::APP);
        Self {
            owner,
            id,
            tabs: vec![],
            shown: None,
            compact: false,
            files: vec![],
            choosing: false,
            focus,
            zoom: 0.,
            fit: Default::default(),
            border: Default::default(),
            ways: Default::default(),
            edge: Default::default(),
            menus: false,
            told: None,
        }
    }

    pub fn item(&self) -> Option<&Item> {
        self.tabs.iter().find(|tab| Some(tab.id) == self.shown)
    }

    /// Follow the main window.
    fn sync(&mut self, app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>) {
        // A copy has nothing to show without its document.
        let gone = (app.detached.editors(self.id)).filter(|link| {
            let model = app.editor_index(&link.source);
            !model.is_some_and(|ix| matches!(app.tabs[ix], Tab::Doc(_)))
        });
        for id in gone.map(|link| link.id).collect::<Vec<_>>() {
            app.detached.drop_link(id, true, cx);
        }
        let Some(peer) = app.detached.peer(self.id) else {
            return;
        };
        let tabs: Vec<_> = (app.detached.editors(self.id))
            .filter_map(|link| {
                let ix = app.editor_index(&link.source)?;
                Some(Item {
                    id: link.id,
                    title: app.tab_name(ix).into(),
                    dirty: app.tabs[ix].dirty(),
                    moved: link.view_id.is_some(),
                    view: link.view.clone(),
                })
            })
            .collect();
        let (shown, compact, zoom) = (peer.shown, peer.compact, app.frame.zoom());
        if self.shown != shown {
            self.choosing = false;
            match shown.and_then(|id| app.detached.get(id)) {
                Some(link) => w.focus(&link.input.focus_handle(cx), cx),
                None => w.focus(&self.focus, cx),
            }
        }
        let files = if self.choosing || tabs.is_empty() {
            app.files_for_window(self.id)
        } else {
            vec![]
        };
        let (border, menus) = (app.frame.border, app.frame.menus);
        if (self.shown, self.compact, self.zoom) != (shown, compact, zoom)
            || (self.border, self.menus) != (border, menus)
            || self.ways != app.frame.ways
            || self.tabs != tabs
            || self.files != files
        {
            (self.shown, self.compact, self.zoom) = (shown, compact, zoom);
            (self.border, self.menus) = (border, menus);
            self.ways = app.frame.ways;
            self.tabs = tabs;
            self.files = files;
            w.refresh();
        }
        self.tell(app, w, cx);
    }

    /// Name the window after its editor.
    fn tell(&mut self, app: &Workbench, w: &mut Window, cx: &App) {
        let link = self.shown.and_then(|id| app.detached.get(id));
        let ix = link.and_then(|link| app.editor_index(&link.source));
        let doc = ix.and_then(|ix| app.tabs[ix].doc());
        let told = doc.zip(self.shown).map(|(doc, id)| {
            let locked = if doc.readonly.is_some() { "locked" } else { "" };
            let title = format!("{}{locked}", doc.title);
            (id, title, doc.dirty(), doc.path.clone())
        });
        if self.told == told {
            return;
        }
        match ix {
            Some(ix) => w.set_window_title(&app.window_title(ix, w, cx)),
            None => w.set_window_title(frame::APP),
        }
        w.set_document_path(doc.and_then(|doc| doc.path.as_deref()));
        w.set_window_edited(doc.is_some_and(Document::dirty));
        self.told = told;
    }

    fn close(&self, cx: &mut Context<Self>) -> bool {
        self.owner
            .update_here(cx, |app, w, cx| {
                app.close_editor_window(self.id, true, false, w, cx)
            })
            .unwrap_or_else(|_| self.owner.upgrade().is_none())
    }

    /// Give an editor back to the main window, or close a copy.
    pub fn leave(&self, link: u64, cx: &mut Context<Self>) {
        let focus = self.tabs.len() == 1;
        let _ = self
            .owner
            .update_here(cx, |app, w, cx| app.reattach(link, focus, w, cx));
    }

    pub fn show(&self, link: u64, cx: &mut Context<Self>) {
        let _ = self
            .owner
            .update(cx, |app, cx| app.show_editor(self.id, link, cx));
    }

    /// Show the list of files, or the editor again.
    pub fn choose(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.choosing = !self.choosing;
        match self.item().filter(|_| !self.choosing) {
            Some(tab) => {
                let view = tab.view.clone();
                view.update(cx, |view, cx| view.focus(w, cx));
            }
            None => w.focus(&self.focus, cx),
        }
        let _ = self.owner.update(cx, |app, cx| {
            self.files = app.files_for_window(self.id);
            cx.notify();
        });
        cx.notify();
    }

    pub fn add(&mut self, source: &WeakEntity<EditorState>, cx: &mut Context<Self>) {
        self.choosing = false;
        let Some(source) = source.upgrade() else {
            return;
        };
        let (owner, id) = (self.owner.clone(), self.id);
        // The main window reaches into this one, which is busy right now.
        cx.defer(move |cx| {
            let _ = owner.update_here(cx, |app, w, cx| app.add_to_window(id, &source, w, cx));
        });
    }

    pub fn command(&mut self, cmd: &Cmd, w: &mut Window, cx: &mut Context<Self>) {
        match cmd.0 {
            "close" | RETURN if self.shown.is_some() => self.leave(self.shown.unwrap(), cx),
            "close" | windows::CLOSE => {
                if self.close(cx) {
                    w.remove_window();
                }
            }
            frame::FULL_SCREEN => frame::screen::toggle(self.ways.own_space, w),
            id if frame::on_top::handles(id) => {
                let done = follow(self.owner.clone(), self.id);
                if let Err(error) = frame::on_top::command(id, w, cx, done) {
                    let text = format!("{error:#}");
                    let _ = (self.owner).update(cx, |app, cx| app.message("error", text, cx));
                }
            }
            id if frame::handles(id) => {
                let _ = self
                    .owner
                    .update_here(cx, |app, main, cx| app.frame_command(id, main, cx));
                cx.notify();
            }
            window_focus::FOCUS => crate::workbench::front::bring(w, cx),
            window_focus::MAIN => {
                let _ = (self.owner)
                    .update_here(cx, |_, main, cx| crate::workbench::front::bring(main, cx));
            }
            window_focus::BLUR => w.focus(&self.focus, cx),
            id if windows::handles(id) => {
                let _ = self
                    .owner
                    .update_here(cx, |app, main, cx| app.windows_command(id, main, cx));
            }
            id if handles(id) || matches!(id, "new" | "open" | "next" | "previous") => {
                let (owner, peer) = (self.owner.clone(), self.id);
                cx.defer(move |cx| {
                    let _ = owner.update_here(cx, |app, w, cx| app.peer_command(peer, id, w, cx));
                });
            }
            _ => cx.propagate(),
        }
    }
}
