//! Two pages of an extension side by side, one for each version of a file. Each
//! one is a tab inside of the comparison, so everything knows it that knows
//! the page of a file.
use super::{choice::Side, *};
use crate::{
    disk,
    workbench::media::{
        Kind,
        compare::{Versions, compared_path},
        pair::Origin,
    },
};
use gpui::{AnyElement, IntoElement, ParentElement, Styled, rgb};
use std::cell::Cell;

const ASSOCIATIONS: [&str; 2] = [
    "workbench.diffEditorAssociations",
    "workbench.editorAssociations",
];

/// The files of a comparison. A version is missing if a file is new or was
/// deleted.
#[derive(Clone)]
pub(in crate::workbench) struct Compared {
    pub title: String,
    pub addresses: [String; 2],
    pub present: [bool; 2],
}

impl Compared {
    pub fn both(title: String, addresses: [String; 2]) -> Self {
        let present = [true; 2];
        Self {
            title,
            addresses,
            present,
        }
    }
}

enum Seat {
    Missing,
    /// The extension makes the page.
    Waiting,
    /// The id of the page.
    Page(String),
    /// The page of the other side shows this one, too.
    Inside,
    Failed(String),
}

/// What a comparison knows about its pages.
pub(in crate::workbench) struct Pages {
    view_type: String,
    seats: [Seat; 2],
    /// The files elsewhere whose text the pages show.
    files: Vec<disk::Loaded>,
    /// The side that was used last.
    used: Cell<usize>,
}

impl Pages {
    pub fn new(view_type: String, present: [bool; 2]) -> Self {
        Self {
            view_type,
            seats: present.map(|there| if there { Seat::Waiting } else { Seat::Missing }),
            files: vec![],
            used: Cell::new(usize::from(present[1])),
        }
    }

    fn page(&self, side: usize) -> Option<&str> {
        match &self.seats[side] {
            Seat::Page(id) => Some(id),
            _ => None,
        }
    }

    fn side_of(&self, id: &str) -> Option<usize> {
        (0..2).find(|&side| self.page(side) == Some(id))
    }

    /// Why sides can't be shown.
    #[cfg(feature = "smoke")]
    pub fn failed(&self) -> Vec<&str> {
        let failed = self.seats.iter().filter_map(|seat| match seat {
            Seat::Failed(error) => Some(error.as_str()),
            _ => None,
        });
        failed.collect()
    }

    pub fn view_type(&self) -> &str {
        &self.view_type
    }

    pub fn present(&self) -> [bool; 2] {
        let there = |seat: &Seat| !matches!(seat, Seat::Missing);
        self.seats.each_ref().map(there)
    }
}

/// Whether files can't be compared because one of them is no text.
pub(in crate::workbench) fn is_binary(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| cause.is::<document::NotText>())
}

/// The editors of extensions for the comparisons of a file.
#[derive(Clone, Default)]
pub(in crate::workbench) struct Editors {
    pub usual: Option<String>,
    /// If there is no text to compare.
    pub binary: Option<String>,
}

impl Tab {
    /// The pages of an extension that this compares.
    pub(in crate::workbench) fn pages(&self) -> Option<&Pages> {
        match self {
            Self::Images(pair) => pair.pages.as_ref(),
            _ => None,
        }
    }

    fn pages_mut(&mut self) -> Option<&mut Pages> {
        match self {
            Self::Images(pair) => pair.pages.as_mut(),
            _ => None,
        }
    }
}

impl Workbench {
    /// The editor of an extension that compares these files. `binary` says
    /// that there is no text to compare.
    pub(in crate::workbench) fn page_editor(
        &self,
        compared: &Compared,
        binary: bool,
    ) -> Option<String> {
        self.host.as_ref()?;
        let choose = |side: usize| {
            let path = compared_path(&compared.addresses[side]);
            let rules = ASSOCIATIONS.map(|key| self.settings.merged(Some(&path), key));
            let side = Side {
                path: &path,
                rules: rules.each_ref(),
                binary,
                media: Kind::of(&path).is_some_and(|kind| kind != Kind::Pdf),
            };
            side.editor(&self.editor_types).map(str::to_owned)
        };
        let modified = compared.present[1];
        let editor = choose(usize::from(modified))?;
        // Both sides need the same one.
        let differs = !binary && modified && compared.present[0] && choose(0)? != editor;
        (!differs).then_some(editor)
    }

    pub(in crate::workbench) fn page_editors(&self, path: &Path) -> Editors {
        let address = crate::address::of(path);
        let compared = Compared {
            title: String::new(),
            addresses: [String::new(), address.unwrap_or_default()],
            present: [false, true],
        };
        Editors {
            usual: self.page_editor(&compared, false),
            binary: self.page_editor(&compared, true),
        }
    }

    /// Show versions in the pages of an editor, or else as pictures.
    pub(in crate::workbench) fn show_versions(
        &mut self,
        versions: Versions,
        editor: Option<String>,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let Some(editor) = editor else {
            return self.show_images(versions, placement, w, cx);
        };
        let compared = Compared {
            title: versions.title,
            addresses: versions.addresses,
            present: versions.sources.map(|source| source.is_some()),
        };
        self.show_custom_pair(compared, editor, versions.origin, placement, w, cx)
    }

    /// Compare a change in Git in the pages of an extension if there is one for it.
    pub(in crate::workbench) fn change_in_pages(
        &mut self,
        change: &source_control::Change,
        binary: bool,
        keeps_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((title, addresses)) = source_control::named(change) else {
            return false;
        };
        let compared = Compared {
            title,
            addresses,
            present: change.addresses().map(|address| address.is_some()),
        };
        let origin = Origin {
            timeline: Some(change.path.clone()),
            git: Some((change.path.clone(), change.staged)),
            ..Default::default()
        };
        let placement = host::Placement {
            preserve_focus: keeps_focus,
            ..Default::default()
        };
        (self.compare_in_pages(&compared, binary, origin, placement, w, cx)).is_some()
    }

    /// Compare files in the pages of an extension if there is one for them.
    pub(in crate::workbench) fn compare_in_pages(
        &mut self,
        compared: &Compared,
        binary: bool,
        origin: Origin,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let editor = self.page_editor(compared, binary)?;
        Some(self.show_custom_pair(compared.clone(), editor, origin, placement, w, cx))
    }

    /// An extension compares files, or VS Code's Git extension does it.
    pub(in crate::workbench) fn open_custom_diff(
        &mut self,
        request: host::CustomDiff,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let compared = Compared::both(request.title, [request.original, request.modified]);
        let origin = Origin {
            provided: true,
            ..Default::default()
        };
        let (id, editor) = (request.request_id, request.view_type);
        self.show_custom_pair(compared, editor, origin, request.placement, w, cx);
        self.reply(id, true, Value::Null);
    }

    pub(in crate::workbench) fn show_custom_pair(
        &mut self,
        compared: Compared,
        editor: String,
        origin: Origin,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let shown = self.tabs.iter().find_map(|tab| match tab {
            Tab::Images(pair) => {
                let same = [&pair.original, &pair.modified] == compared.addresses.each_ref();
                let pages = pair.pages.as_ref().filter(|_| same)?;
                (pages.view_type == editor).then(|| (pair.id, pages.present()))
            }
            _ => None,
        });
        let pages = Pages::new(editor, compared.present);
        let ix = if let Some((id, present)) = shown {
            let fresh = present != compared.present;
            if fresh {
                self.release_pages(id, w, cx);
            }
            let ix = self.pair_index(id).expect("the comparison stays");
            if let Tab::Images(pair) = &mut self.tabs[ix] {
                (pair.title, pair.origin) = (compared.title, origin);
                if fresh {
                    pair.pages = Some(pages);
                }
            }
            ix
        } else {
            let versions = Versions {
                title: compared.title,
                addresses: compared.addresses,
                sources: [None, None],
                origin,
            };
            self.add_pair(versions, Some(pages), Default::default(), w, cx)
        };
        let id = self.tabs[ix].tab_id();
        let ix = self.place_tab(ix, placement, w, cx);
        self.sync_tabs();
        self.ask_for_pages(id, w, cx);
        ix
    }

    /// Each side that has no page yet gets one from the extension. The page of
    /// a text needs the text, so files of other computers come first.
    pub(in crate::workbench) fn ask_for_pages(
        &mut self,
        tab: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let files = self.waiting_sides(&tab).into_iter().flatten().flatten();
        let files = files.filter_map(|address| crate::remote::parse(&address));
        let files: Vec<_> = files
            .filter(|path| self.index(path).is_none())
            .map(|path| {
                let limit = self.most_bytes(&path);
                cx.background_spawn(disk::load(path, limit))
            })
            .collect();
        if files.is_empty() {
            return self.want_pages(&tab);
        }
        cx.spawn_in(w, async move |this, cx| {
            let mut loaded = vec![];
            for file in files {
                loaded.push(file.await);
            }
            let _ = this.update_here(cx, |app, _, _| {
                let ix = app.tabs.iter().position(|other| other.tab_id() == tab);
                if let Some(pages) = ix.and_then(|ix| app.tabs[ix].pages_mut()) {
                    pages.files = loaded;
                    app.want_pages(&tab);
                }
            });
        })
        .detach();
    }

    /// The addresses of the sides that have no page yet.
    fn waiting_sides(&self, tab: &str) -> Option<[Option<String>; 2]> {
        let pair = self.tabs.iter().find(|other| other.tab_id() == tab)?;
        let Tab::Images(pair) = pair else { return None };
        let pages = pair.pages.as_ref()?;
        let waits = |side: usize| matches!(pages.seats[side], Seat::Waiting);
        Some([
            waits(0).then(|| pair.original.clone()),
            waits(1).then(|| pair.modified.clone()),
        ])
    }

    fn want_pages(&self, tab: &str) {
        if let Some([original, modified]) = self.waiting_sides(tab)
            && (original.is_some() || modified.is_some())
            && let Some(pages) =
                (self.tabs.iter().find(|other| other.tab_id() == tab)).and_then(Tab::pages)
        {
            self.send(
                json!({"type":"compareCustom", "id":tab, "viewType":pages.view_type,
                "original":original, "modified":modified}),
            );
        }
    }

    /// Another extension host is there.
    pub(in crate::workbench) fn ask_for_all_pages(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tabs = self.tabs.iter().filter(|tab| tab.pages().is_some());
        for tab in tabs.map(Tab::tab_id).collect::<Vec<_>>() {
            self.ask_for_pages(tab, w, cx);
        }
    }

    fn pair_index(&self, id: u64) -> Option<usize> {
        let mut tabs = self.tabs.iter();
        tabs.position(|tab| matches!(tab, Tab::Images(pair) if pair.id == id))
    }

    /// A page goes into its comparison if that still waits for it.
    pub(super) fn attach_compared(
        &mut self,
        mut page: CustomEditor,
        custom: &host::Custom,
        place: &host::ComparedSide,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pair = self.tabs.iter().position(|tab| tab.tab_id() == place.tab);
        let side = place.side.min(1);
        let waits = |ix: &usize| {
            let pages = self.tabs[*ix].pages();
            pages.is_some_and(|pages| matches!(pages.seats[side], Seat::Waiting))
        };
        let id = page.pane.id.clone();
        let Some(ix) = pair.filter(waits) else {
            return self.send(json!({"type":"dispose","id":id}));
        };
        let text = self.index(&page.path).and_then(|ix| self.tabs[ix].doc());
        let whole = place.whole;
        let mut seat = Seat::Page(id.clone());
        let own = self.tabs.len();
        if custom.binary || page.file().is_none() {
            self.tabs.push(Tab::Custom(Box::new(page)));
        } else if let Some(doc) = text {
            page.owner = Some(doc.editor.clone());
            page.follow(doc);
            self.tabs.push(Tab::Custom(Box::new(page)));
        } else {
            let fallback = self.comparison_encoding(&page.path);
            let pages = self.tabs[ix].pages_mut();
            let files = pages.map(|pages| {
                let is_own = |file: &mut disk::Loaded| file.is_of(&page.path);
                pages.files.extract_if(.., is_own).collect()
            });
            let read = || document::read_as(&page.path, None, fallback);
            match disk::with_all(files.unwrap_or_default(), read) {
                Ok(file) => {
                    let own = self.add_doc(Some(page.path.clone()), file, w, cx);
                    let doc = std::mem::replace(&mut self.tabs[own], Tab::Custom(Box::new(page)));
                    if let Tab::Doc(doc) = doc {
                        self.send(doc.snapshot(false));
                        if let Tab::Custom(page) = &mut self.tabs[own] {
                            page.document = Some(doc);
                        }
                    }
                }
                Err(error) => {
                    self.send(json!({"type":"dispose","id":id}));
                    seat = Seat::Failed(error.to_string());
                }
            }
        }
        if let Some(pages) = self.tabs[ix].pages_mut() {
            pages.seats[side] = seat;
            if whole {
                pages.seats[1 - side] = Seat::Inside;
                pages.used.set(side);
            }
        }
        if self.tabs.len() > own {
            self.groups.put_side(own, ix, side == 1);
        }
        if self.active == ix {
            // Whoever is in a list stays there.
            let focus = w.focused(cx).filter(|focus| *focus != self.focus);
            self.activate(ix, w, cx);
            if let Some(focus) = focus {
                w.focus(&focus, cx);
            }
        } else {
            self.sync_panels();
        }
        self.sync_tabs();
        cx.notify();
    }

    /// The extension could not make a page.
    pub(in crate::workbench) fn compared_failed(
        &mut self,
        tab: &str,
        (side, whole): (usize, bool),
        error: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let side = side.min(1);
        let place = |app: &Self| app.tabs.iter().position(|other| other.tab_id() == tab);
        let Some(pages) = place(self).and_then(|ix| self.tabs[ix].pages()) else {
            return;
        };
        if let Some(own) = pages.page(side).and_then(|id| self.panel_index(id)) {
            self.release_page(own, w, cx);
        }
        let pages = place(self).and_then(|ix| self.tabs[ix].pages_mut());
        if let Some(pages) = pages {
            pages.seats[side] = Seat::Failed(error);
            if whole {
                pages.seats[1 - side] = Seat::Inside;
            }
        }
        cx.notify();
    }

    /// The pages of a comparison go, and the extension makes others.
    pub(in crate::workbench) fn pages_again(
        &mut self,
        tab: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pair = self.tabs.iter().find(|other| other.tab_id() == tab);
        let Some(Tab::Images(pair)) = pair.filter(|tab| tab.pages().is_some()) else {
            return;
        };
        self.renew_pages(pair.id, w, cx);
        self.ask_for_pages(tab.to_owned(), w, cx);
        cx.notify();
    }

    /// The pages of a comparison go, and its sides wait for others.
    fn renew_pages(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        self.release_pages(id, w, cx);
        let pair = self.pair_index(id).and_then(|ix| self.tabs[ix].pages_mut());
        for seat in pair.into_iter().flat_map(|pages| &mut pages.seats) {
            if !matches!(seat, Seat::Missing) {
                *seat = Seat::Waiting;
            }
        }
    }

    /// A page leaves its comparison. Text that is not saved gets a tab of its own.
    fn release_page(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let around = self.tabs[self.groups.outer(ix)].tab_id();
        let was_active = self.active == ix;
        if self.model_index(ix).is_some() && self.unsaved_inside(ix) {
            self.page_to_text(ix, w, cx);
            self.groups.take_outside(ix);
        } else {
            self.discard_tab(ix, w, cx);
            if self.active != NO_EDITOR && self.active > ix {
                self.active -= 1;
            }
        }
        if was_active && let Some(ix) = self.tabs.iter().position(|tab| tab.tab_id() == around) {
            self.active = ix;
        }
    }

    fn release_pages(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        while let Some(ix) = self.pair_index(id).and_then(|ix| self.groups.inner(ix)) {
            self.release_page(ix, w, cx);
        }
    }

    /// What is inside of a tab that goes. Changes that are not saved get a tab
    /// of their own.
    pub(in crate::workbench) fn release_inside(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &self.tabs[ix] {
            Tab::Images(pair) if pair.pages.is_some() => self.release_pages(pair.id, w, cx),
            Tab::Diff(_, id) => self.release_right(diff::right::Seat::Tab(*id), w, cx),
            _ => {}
        }
    }

    /// An extension closed a page. Without one side there is no comparison.
    pub(in crate::workbench) fn page_gone(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Tab::Images(pair) = &self.tabs[self.groups.outer(ix)] else {
            return;
        };
        let id = pair.id;
        self.release_pages(id, w, cx);
        if let Some(ix) = self.pair_index(id) {
            self.remove(ix, w, cx);
        }
    }

    /// The extension host is gone, and all pages with it.
    pub(in crate::workbench) fn release_all_pages(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pairs = self.tabs.iter().filter_map(|tab| match tab {
            Tab::Images(pair) if pair.pages.is_some() => Some(pair.id),
            _ => None,
        });
        for id in pairs.collect::<Vec<_>>() {
            self.renew_pages(id, w, cx);
        }
    }

    /// Where the user goes with a tab: to the page that was used last.
    pub(in crate::workbench) fn page_entrance(&self, ix: usize) -> Option<usize> {
        let pages = self.tabs.get(ix)?.pages()?;
        self.panel_index(pages.page(pages.used.get())?)
    }

    /// The user is in one of the pages, wherever they come from.
    pub(in crate::workbench) fn choose_custom_side(&self, ix: usize) {
        let around = self.tabs.get(self.groups.outer(ix)).and_then(Tab::pages);
        if let (Some(pages), Some(pane)) = (around, self.tabs[ix].pane())
            && let Some(side) = pages.side_of(&pane.id)
        {
            pages.used.set(side);
        }
    }

    /// Commands for a file go to the modified side.
    pub(in crate::workbench) fn modified_page(&self, ix: usize) -> usize {
        let outer = self.groups.outer(ix);
        match self.tabs.get(outer).and_then(Tab::pages) {
            Some(_) => self.groups.text_tab(outer),
            None => ix,
        }
    }

    pub(in crate::workbench) fn compared_pages(
        &self,
        pages: &Pages,
        cx: &mut Context<Self>,
    ) -> [Option<AnyElement>; 2] {
        let note = |text: String, more: Option<&String>, cx: &Context<Self>| {
            let colors = theme::palette(cx);
            div()
                .flex()
                .flex_col()
                .size_full()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .p(px(24.))
                .text_center()
                .child(text)
                .children(more.map(|more| div().text_color(rgb(colors.dim)).child(more.clone())))
        };
        [0, 1].map(|side| {
            Some(match &pages.seats[side] {
                Seat::Missing | Seat::Inside => return None,
                Seat::Waiting => div().size_full().into_any_element(),
                Seat::Failed(error) => {
                    let text = format!("An error occurred while loading view: {}", pages.view_type);
                    note(phrase(&text).into_owned(), Some(error), cx).into_any_element()
                }
                Seat::Page(id) => match self.panel_index(id).map(|ix| &self.tabs[ix]) {
                    Some(Tab::Custom(editor)) => editor
                        .view(self.web_page(&editor.pane, cx), cx)
                        .into_any_element(),
                    _ => div().size_full().into_any_element(),
                },
            })
        })
    }

    /// What a workflow can ask: the pages, the old side first.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn pages_in(&self, ix: usize) -> [Option<usize>; 2] {
        let pages = self.tabs[ix].pages().expect("a comparison of pages");
        [0, 1].map(|side| self.panel_index(pages.page(side)?))
    }
}
