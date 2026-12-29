//! Pictures, sound and videos in editors: which files open that way, their tabs
//! and their commands. A viewer or a player does the rest.
use super::*;
use crate::glob::Glob;
use crate::workbench::locale::say;
use pair::Pair;
use player::Player;
use serde::{Deserialize, Serialize};
use viewer::{Source, Viewer};
use zoom::{Scale, View};

pub(super) mod browse;
pub(super) mod carousel;
mod codecs;
pub(super) mod colors;
pub(super) mod compare;
pub(super) mod decode;
pub(super) mod pair;
pub(super) mod player;
pub(super) mod search;
#[cfg(target_os = "macos")]
#[path = "media/image_io.rs"]
mod system;
#[cfg(windows)]
mod system;
mod tiles;
pub(super) mod viewer;
pub(super) mod zoom;

/// The names of the editors for extensions and settings.
pub(super) const IMAGE: &str = "imagePreview.previewEditor";
/// Why another editor is asked for when the picture is there already.
pub(super) const SHOWN: &str = "The file is shown as a picture.";
const VIDEO: &str = "vscode.videoPreview";
const AUDIO: &str = "vscode.audioPreview";
const PDF: &str = "vscode.pdfPreview";
const ASSOCIATIONS: &str = "workbench.editorAssociations";
const EXTENSIONS: [&str; 10] = [
    "jpg", "jpe", "jpeg", "png", "bmp", "gif", "ico", "webp", "avif", "svg",
];

pub(super) const ZOOM_IN: &str = "imagePreview.zoomIn";
pub(super) const ZOOM_OUT: &str = "imagePreview.zoomOut";
pub(super) const ZOOM_LEVEL: &str = "imagePreview.selectZoomLevel";
pub(super) const COPY: &str = "imagePreview.copyImage";
pub(super) const AS_TEXT: &str = "imagePreview.reopenAsText";
pub(super) const AS_PREVIEW: &str = "imagePreview.reopenAsPreview";

pub(super) fn handles(id: &str) -> bool {
    id.starts_with("imagePreview.")
}

fn has_extension(path: &Path, names: &[&str]) -> bool {
    let extension = path.extension().and_then(|text| text.to_str());
    extension.is_some_and(|text| names.iter().any(|name| name.eq_ignore_ascii_case(text)))
}

fn is_image(path: &Path) -> bool {
    has_extension(path, &EXTENSIONS)
}

/// What a tab shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) enum Kind {
    #[default]
    Picture,
    Audio,
    Video,
    Pdf,
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Picture => IMAGE,
            Self::Audio => AUDIO,
            Self::Video => VIDEO,
            Self::Pdf => PDF,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Picture => say("Image Preview"),
            Self::Audio => say("Audio Preview"),
            Self::Video => say("Video Preview"),
            Self::Pdf => "PDF Preview",
        }
    }

    pub fn named(id: &str) -> Option<Self> {
        let mut all = [Self::Picture, Self::Audio, Self::Video, Self::Pdf].into_iter();
        all.find(|kind| kind.id() == id)
    }

    pub fn of(path: &Path) -> Option<Self> {
        match path {
            _ if is_image(path) => Some(Self::Picture),
            _ if has_extension(path, &["mp4", "webm"]) => Some(Self::Video),
            _ if has_extension(path, &["mp3", "wav", "ogg", "oga"]) => Some(Self::Audio),
            _ if has_extension(path, &["pdf"]) => Some(Self::Pdf),
            _ => None,
        }
    }
}

pub(super) fn is_drawing(path: &Path) -> bool {
    has_extension(path, &["svg"])
}

/// Whether a pattern for the name or the path of a file fits.
pub(super) fn fits(pattern: &str, path: &Path) -> bool {
    let glob = Glob::new(pattern, true);
    if !pattern.contains('/') {
        let name = path.file_name().unwrap_or_default();
        return glob.is_match(&name.to_string_lossy());
    }
    // The scheme of the address counts, and a drive has a slash in front.
    let path = path.to_string_lossy().replace('\\', "/");
    let slash = if path.starts_with('/') { "" } else { "/" };
    glob.is_match(&format!("file:{slash}{path}"))
}

/// The editor that the settings name for a file. The longest pattern wins.
pub(super) fn associated(rules: &serde_json::Map<String, Value>, path: &Path) -> Option<String> {
    let mut found: Vec<_> = (rules.iter())
        .filter_map(|(pattern, id)| Some((pattern, id.as_str()?)))
        .filter(|(pattern, _)| fits(pattern, path))
        .collect();
    found.sort_by_key(|(pattern, _)| std::cmp::Reverse(pattern.len()));
    found.first().map(|(_, id)| (*id).to_owned())
}

pub(super) enum Shown {
    /// The viewer, and where it is scrolled to.
    Picture(Entity<Viewer>, viewer::Hold),
    Player(Entity<Player>),
}

pub(super) struct Page {
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    pub kind: Kind,
    pub shown: Shown,
    _follow: [gpui::Subscription; 2],
}

impl Page {
    pub fn view(&self) -> View {
        match &self.shown {
            Shown::Picture(_, hold) => hold.view(),
            Shown::Player(_) => View::default(),
        }
    }

    pub fn focus(&self, cx: &gpui::App) -> gpui::FocusHandle {
        match &self.shown {
            Shown::Picture(viewer, _) => viewer.focus_handle(cx),
            Shown::Player(player) => player.focus_handle(cx),
        }
    }

    pub fn element(&self) -> gpui::AnyElement {
        match &self.shown {
            Shown::Picture(viewer, _) => viewer.clone().into_any_element(),
            Shown::Player(player) => player.clone().into_any_element(),
        }
    }

    /// The file has another name now.
    pub fn moved(&mut self, path: PathBuf, cx: &mut gpui::App) {
        self.title = name(&path);
        self.path.clone_from(&path);
        match &self.shown {
            Shown::Picture(viewer, _) => viewer.update(cx, |viewer, _| viewer.moved(path)),
            Shown::Player(player) => {
                player.update(cx, |player, cx| player.go_to(path, cx));
            }
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    /// Whether a link waits for an answer.
    asks: bool,
    /// The text that was last looked for in a PDF file.
    query: String,
    last: u64,
}

/// Choose the size of a picture.
pub(super) struct Menu(gpui::WeakEntity<Viewer>, Scale);

impl Menu {
    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        for (index, scale) in zoom::CHOICES.into_iter().enumerate() {
            add(index, &scale.label(), "");
        }
    }

    pub fn current(&self) -> Option<usize> {
        zoom::CHOICES.iter().position(|scale| *scale == self.1)
    }

    pub fn submit(&self, item: Option<usize>, cx: &mut gpui::App) {
        if let Some(scale) = item.and_then(|index| zoom::CHOICES.get(index)) {
            let _ = (self.0).update(cx, |viewer, cx| viewer.choose(*scale, cx));
        }
    }
}

impl Tab {
    /// The name that settings and extensions have for the editor of a file.
    pub(super) fn custom_editor(&self) -> Option<&str> {
        match self {
            Self::Image(page) => Some(page.kind.id()),
            Self::Custom(editor) => editor.pane.view_type.as_deref(),
            _ => None,
        }
    }

    pub(super) fn player<'a>(&'a self, cx: &'a gpui::App) -> Option<&'a Entity<Player>> {
        match self {
            Self::Image(page) => match &page.shown {
                Shown::Player(player) => Some(player),
                Shown::Picture(..) => None,
            },
            Self::Images(pair) => pair.sides.read(cx).player(),
            Self::Carousel(page) => page.carousel.read(cx).player(),
            _ => None,
        }
    }
}

impl Workbench {
    pub(super) fn image_index(&self, path: &Path) -> Option<usize> {
        let shows = |ix: usize| matches!(&self.tabs[ix], Tab::Image(page) if page.path == path);
        if self.active < self.tabs.len() && shows(self.active) {
            return Some(self.active);
        }
        (0..self.tabs.len()).find(|&ix| shows(ix))
    }

    /// The picture that commands and the status bar are about. In a
    /// comparison this is the side that was used last.
    pub(super) fn active_viewer<'a>(&'a self, cx: &'a gpui::App) -> Option<&'a Entity<Viewer>> {
        match self.tabs.get(self.active)? {
            Tab::Image(page) => match &page.shown {
                Shown::Picture(viewer, _) => Some(viewer),
                Shown::Player(_) => None,
            },
            Tab::Images(pair) => pair.sides.read(cx).viewer(),
            _ => None,
        }
    }

    /// The size of the file that the active tab plays.
    pub(super) fn played_bytes(&self, cx: &gpui::App) -> Option<u64> {
        let tab = self.tabs.get(self.active);
        let plays = |tab: &&Tab| match tab {
            Tab::Image(page) => page.kind != Kind::Pdf,
            Tab::Images(_) => true,
            _ => false,
        };
        let tab = tab.filter(plays)?;
        tab.player(cx)?.read(cx).bytes()
    }

    pub(super) fn associated_editor(&self, path: &Path) -> Option<String> {
        associated(&self.settings.merged(Some(path), ASSOCIATIONS), path)
    }

    /// Whether a file opens as a picture, or as sound or a video.
    pub(super) fn opens_as_media(&self, path: &Path) -> Option<Kind> {
        let is_file = |path| crate::disk::metadata(path).is_ok_and(|meta| meta.file);
        self.media_kind(path).filter(|_| is_file(path))
    }

    /// The same for a file that nobody has looked at.
    pub(super) fn media_kind(&self, path: &Path) -> Option<Kind> {
        match self.associated_editor(path).as_deref() {
            Some("default") => None,
            id => id.and_then(Kind::named).or_else(|| Kind::of(path)),
        }
    }

    /// Pictures, sounds and videos on another computer that has changed them.
    pub(super) fn look_at_pictures(
        &mut self,
        which: impl Fn(&Path) -> bool,
        cx: &mut Context<Self>,
    ) {
        let which = |path: &Path| crate::remote::is(path) && which(path);
        let (mut viewers, mut players) = (vec![], vec![]);
        for tab in &self.tabs {
            match tab {
                Tab::Image(page) => match &page.shown {
                    Shown::Picture(viewer, _) => viewers.push(viewer.clone()),
                    Shown::Player(player) => players.push(player.clone()),
                },
                Tab::Images(pair) => {
                    let sides = pair.sides.read(cx);
                    viewers.extend(sides.viewers().into_iter().flatten().cloned());
                    players.extend(sides.players().into_iter().flatten().cloned());
                }
                Tab::Carousel(page) => {
                    let carousel = page.carousel.read(cx);
                    viewers.extend(carousel.viewer().cloned());
                    players.extend(carousel.player().cloned());
                }
                _ => {}
            }
        }
        for viewer in viewers {
            if viewer.read(cx).file().is_some_and(which) {
                viewer.update(cx, |viewer, cx| viewer.read_again(cx));
            }
        }
        for player in players {
            if which(player.read(cx).path()) {
                player.update(cx, |player, cx| player.look_again(cx));
            }
        }
    }

    /// Add a tab for a file.
    pub(super) fn add_media(
        &mut self,
        path: PathBuf,
        kind: Kind,
        view: View,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        if kind == Kind::Picture {
            return self.add_image(path, view, w, cx);
        }
        self.media.last += 1;
        let id = self.media.last;
        let options = self.player_options(&path, kind, true);
        let player = cx.new(|cx| Player::new(path.clone(), options, cx));
        let follow = [
            cx.observe(&player, |app, _, cx| {
                app.filter_pdf(cx);
                cx.notify();
            }),
            cx.subscribe_here(&player, w, move |app, _, event, w, cx| {
                let shows = |tab: &Tab| matches!(tab, Tab::Image(page) if page.id == id);
                if let Some(ix) = app.tabs.iter().position(shows) {
                    app.player_event(ix, event, w, cx);
                }
            }),
        ];
        self.tabs.push(Tab::Image(Box::new(Page {
            id,
            title: name(&path),
            path,
            kind,
            shown: Shown::Player(player),
            _follow: follow,
        })));
        self.tabs.len() - 1
    }

    pub(super) fn player_options(&self, path: &Path, kind: Kind, grows: bool) -> player::Options {
        let on = |key: &str| self.settings.at(Some(path), key, "") == true;
        player::Options {
            kind,
            starts: on("mediaPreview.video.autoPlay"),
            repeats: on("mediaPreview.video.loop"),
            whole: false,
            grows,
        }
    }

    fn player_event(
        &mut self,
        ix: usize,
        event: &player::Event,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            player::Event::Active => self.note_activity(cx),
            player::Event::OpenAsText => self.image_as_text(ix, w, cx),
            player::Event::Large => self.video_button(ix, w, cx),
            player::Event::OpenOutside => {
                let player = self.tabs[ix].player(cx);
                let path = player.map(|player| player.read(cx).path().to_owned());
                if let Some(path) = path.filter(|path| player::opens_outside(path)) {
                    // Desktop checks must not open other programs.
                    #[cfg(feature = "smoke")]
                    if services::smoke_test() {
                        return self.explorer.shown.push(path);
                    }
                    cx.open_with_system(&path);
                }
            }
            player::Event::Link(link) => self.ask_about_link(link, w, cx),
            player::Event::Used => {
                if self.picker.is_some() {
                    let focus = w.focused(cx);
                    self.dismiss(w, cx);
                    if let Some(focus) = focus {
                        w.focus(&focus, cx);
                    }
                }
                if self.active != ix && self.groups.visible(ix) {
                    self.activate(ix, w, cx);
                }
            }
        }
    }

    /// Anyone can write a PDF file, so a link in it opens nothing by itself.
    fn ask_about_link(&mut self, link: &str, w: &mut Window, cx: &mut Context<Self>) {
        let url = url::Url::parse(link).ok();
        let url = url.filter(|url| matches!(url.scheme(), "http" | "https" | "mailto"));
        let Some(url) = url.map(String::from).filter(|_| !self.media.asks) else {
            return;
        };
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            return self.explorer.shown.push(url.into());
        }
        self.media.asks = true;
        if !url.starts_with("mailto:") {
            let opening = self.visit(&url, sites::From::Elsewhere, w, cx);
            cx.spawn(async move |app, cx| {
                opening.await;
                let _ = app.update(cx, |app, _| app.media.asks = false);
            })
            .detach();
            return;
        }
        let answer = w.ask(
            PromptLevel::Info,
            "Do you want Code GPUI to open this address?",
            Some(&url),
            &["Open", "Copy", "Cancel"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |app, cx| {
                app.media.asks = false;
                match answer {
                    Ok(0) => crate::external::open(&url, cx),
                    Ok(1) => {
                        crate::workbench::clipboard::put(gpui::ClipboardItem::new_string(url), cx)
                    }
                    _ => {}
                }
            });
        })
        .detach();
    }

    fn add_image(
        &mut self,
        path: PathBuf,
        view: View,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        self.media.last += 1;
        let viewer = cx.new(|cx| Viewer::open(Source::File(path.clone()), view, cx));
        let id = self.media.last;
        let follow = [
            cx.observe(&viewer, |_, _, cx| cx.notify()),
            cx.subscribe_here(&viewer, w, move |app, _, event, w, cx| {
                if matches!(event, viewer::Event::Used) {
                    return;
                }
                let shows = |tab: &Tab| matches!(tab, Tab::Image(page) if page.id == id);
                if let Some(ix) = app.tabs.iter().position(shows) {
                    app.image_as_text(ix, w, cx);
                }
            }),
        ];
        self.tabs.push(Tab::Image(Box::new(Page {
            id,
            title: name(&path),
            path,
            kind: Kind::Picture,
            shown: Shown::Picture(viewer.clone(), viewer.read(cx).hold.clone()),
            _follow: follow,
        })));
        self.tabs.len() - 1
    }

    /// The tab of a picture in the group that it opens in.
    fn shown_image(&mut self, path: &Path, placement: &host::Placement) -> Option<usize> {
        let shows =
            |app: &Self, ix: usize| matches!(&app.tabs[ix], Tab::Image(page) if page.path == path);
        let within = |app: &Self, group: usize| {
            let mut tabs = app.groups.indices(group).iter().copied();
            tabs.find(|&ix| shows(app, ix))
        };
        if let Some(column) = placement.column.filter(|&col| col >= 0 || col == -2) {
            let side = self
                .settings
                .get("workbench.editor.openSideBySideDirection", "");
            let group = self.groups.existing_column(column, side == "down")?;
            return within(self, group);
        }
        if let Some(ix) = within(self, self.groups.focused()) {
            return Some(ix);
        }
        if placement.reveal || self.settings.get("workbench.editor.revealIfOpen", "") == true {
            let recent = self.groups.editor_order(editor_switch::Order::Recent);
            return recent.into_iter().find(|&ix| shows(self, ix));
        }
        let group = self.open_group();
        within(self, group)
    }

    /// Open a picture, sound or a video. An extension can have another editor
    /// for it, which then takes its place.
    pub(super) fn open_media(
        &mut self,
        path: PathBuf,
        kind: Kind,
        mut placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let shown = self.shown_image(&path, &placement);
        let previews = self
            .settings
            .at(Some(&path), "workbench.editor.enablePreview", "")
            != false;
        if !previews {
            placement.preview = Some(false);
        } else if placement.preview == Some(true) && (shown.is_some() || placement.background) {
            // A single click never demotes a tab that was kept.
            placement.preview = None;
        }
        if placement.preview == Some(false) {
            self.record_recent(recent::Entry::File(path.clone()), cx);
        }
        let ix = match shown {
            Some(ix) => ix,
            None => {
                let ix = self.add_media(path.clone(), kind, View::default(), w, cx);
                self.replace_unopened(&path, ix)
            }
        };
        let ix = self.place_tab(ix, placement, w, cx);
        let wanted = self.associated_editor(&path);
        if shown.is_none() && wanted.as_deref().and_then(Kind::named).is_none() {
            self.start_script_host(w, cx);
            self.ask_for_editor(&path, true, None);
        }
        ix
    }

    /// Let the extensions open a file if one of their editors is the usual
    /// one. `shown` tells that the file needs no text editor. The page takes
    /// the place of the tab `at`.
    pub(super) fn ask_for_editor(&self, path: &Path, shown: bool, at: Option<usize>) {
        if self.host.is_none() {
            return;
        }
        let mut event = json!({"type":"openEditor","path":path,"auto":true});
        if shown {
            event["readError"] = SHOWN.into();
        }
        if let Some(id) = self.associated_editor(path) {
            event["wanted"] = id.into();
        }
        if let Some(ix) = at {
            event["replaces"] = self.tabs[ix].tab_id().into();
        }
        self.send(event);
    }

    /// Whether a second view of a tab can open.
    pub(super) fn can_duplicate(&self, ix: usize) -> bool {
        match self.tabs.get(ix) {
            Some(Tab::Image(_)) => true,
            // One file belongs to one tab.
            Some(Tab::Search(page)) => page.path().is_none(),
            Some(Tab::Custom(page)) => {
                // One side alone is no comparison.
                !page.single && self.host.is_some() && !self.groups.is_inner(ix)
            }
            Some(Tab::Notebook(_) | Tab::Twin(_)) => true,
            _ => self.model_index(ix).is_some(),
        }
    }

    pub(super) fn add_copy(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) -> usize {
        if matches!(self.tabs[ix], Tab::Custom(_)) {
            return self.copy_page(ix, w, cx);
        }
        if self.tabs[ix].book().is_some() {
            return self.add_twin(ix, w, cx);
        }
        if let Some(copy) = self.copy_search_editor(ix, w, cx) {
            return copy;
        }
        let Tab::Image(page) = &self.tabs[ix] else {
            let copy = self.add_linked_view(ix, w, cx);
            self.copy_half(ix, copy, w, cx);
            return copy;
        };
        let (path, kind, view) = (page.path.clone(), page.kind, page.view());
        self.add_media(path, kind, view, w, cx)
    }

    pub(super) fn shows_same(&self, ix: usize, other: usize) -> bool {
        match (&self.tabs[ix], &self.tabs[other]) {
            (Tab::Image(page), Tab::Image(other)) => {
                page.path == other.path && page.kind == other.kind
            }
            _ => self.looks_same(ix, other),
        }
    }

    /// The last tab takes the place of another one, which closes.
    fn replace_tab(&mut self, old: usize, w: &mut Window, cx: &mut Context<Self>) {
        let new = self.tabs.len() - 1;
        let Some(group) = self.groups.group_of(old) else {
            return;
        };
        let slot = self.groups.indices(group).iter().position(|&ix| ix == old);
        let pinned = self.groups.is_pinned(old);
        self.groups.sync(self.tabs.len(), self.active);
        self.groups.set_pinned(new, pinned);
        self.groups.insert_at(new, group, slot.unwrap_or(0));
        self.active = new;
        self.groups.sync(self.tabs.len(), new);
        self.discard_tab(old, w, cx);
        self.activate(new - usize::from(old < new), w, cx);
    }

    /// Show the text of a picture in its place.
    pub(super) fn image_as_text(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Image(page)) = self.tabs.get(ix) else {
            return;
        };
        let (id, path) = (page.id, page.path.clone());
        let group = self.groups.group_of(ix);
        if let Some(text) = self.index(&path) {
            let same = |other: usize| self.model_index(other) == Some(text);
            let beside = (0..self.tabs.len())
                .find(|&other| self.groups.group_of(other) == group && same(other));
            if let Some(other) = beside {
                self.discard_tab(ix, w, cx);
                return self.activate(other - usize::from(ix < other), w, cx);
            }
            if self.model_index(text).is_some() {
                self.add_linked_view(text, w, cx);
                return self.replace_tab(ix, w, cx);
            }
        }
        let limit = self.most_bytes(&path);
        if self.loads_then(&path, limit, w, cx, move |app, w, cx| {
            let shows = |tab: &Tab| matches!(tab, Tab::Image(page) if page.id == id);
            if let Some(ix) = app.tabs.iter().position(shows) {
                app.image_as_text(ix, w, cx);
            }
        }) {
            return;
        }
        match self.read_file(&path) {
            Ok(contents) => {
                self.add_doc(Some(path), contents, w, cx);
                self.replace_tab(ix, w, cx);
                self.start_script_host(w, cx);
            }
            Err(why) => {
                self.discard_tab(ix, w, cx);
                self.cannot_open(path, why, Default::default(), false, w, cx);
            }
        }
    }

    /// Show a file as a picture in place of its text or of another editor.
    /// The same for sound and videos.
    pub(super) fn show_as_media(
        &mut self,
        path: &Path,
        kind: Kind,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = self.tabs.get(self.active);
        let Some(tab) = active.filter(|tab| tab.path() == Some(path)) else {
            self.open_media(path.to_owned(), kind, Default::default(), w, cx);
            return;
        };
        if matches!(tab, Tab::Image(page) if page.kind == kind) {
            return;
        }
        if tab.dirty() && self.sibling_view(self.active).is_none() {
            let text = "Save or discard changes before switching editors.";
            return self.message("warn", text, cx);
        }
        self.add_media(path.to_owned(), kind, View::default(), w, cx);
        self.replace_tab(self.active, w, cx);
    }

    /// Another editor opened a file that was shown as a picture.
    pub(super) fn image_replaced(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.image_index(path) {
            let next = self.discard_tab(ix, w, cx);
            if self.active == ix {
                self.activate(next, w, cx);
            } else {
                self.active -= usize::from(ix < self.active);
                self.sync_tabs();
            }
        }
    }

    /// The command that switches between the text and the picture of the
    /// active drawing.
    pub(super) fn image_switch(&self) -> Option<&'static str> {
        let tab = self.tabs.get(self.active)?;
        if !is_drawing(tab.path()?) {
            return None;
        }
        match tab {
            Tab::Image(_) => Some(AS_TEXT),
            Tab::Doc(_) | Tab::Linked(_) => Some(AS_PREVIEW),
            _ => None,
        }
    }

    pub(super) fn image_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let switch = self.image_switch();
        match id {
            AS_TEXT if switch == Some(AS_TEXT) => return self.image_as_text(self.active, w, cx),
            AS_PREVIEW if switch == Some(AS_PREVIEW) => {
                let path = self.tabs[self.active].path().map(Path::to_owned);
                return self.show_as_media(&path.unwrap_or_default(), Kind::Picture, w, cx);
            }
            _ => {}
        }
        let viewer = match self.tabs.get(self.active) {
            // The palette and the status bar leave this tab out, but the
            // commands work.
            Some(Tab::Carousel(page)) => page.carousel.read(cx).viewer(),
            _ => self.active_viewer(cx),
        };
        let Some(viewer) = viewer.cloned() else {
            return;
        };
        match id {
            ZOOM_IN | ZOOM_OUT => viewer.update(cx, |viewer, cx| viewer.step(id == ZOOM_IN, cx)),
            COPY => viewer.update(cx, |viewer, cx| viewer.copy(cx)),
            ZOOM_LEVEL => {
                let menu = Menu(viewer.downgrade(), viewer.read(cx).scale());
                self.pick(Picker::Zoom(menu), w, cx);
            }
            _ => {}
        }
    }

    /// Whether the command palette lists a command.
    pub(super) fn image_command_listed(&self, id: &str, cx: &gpui::App) -> bool {
        match id {
            ZOOM_IN | ZOOM_OUT | ZOOM_LEVEL => self.active_viewer(cx).is_some(),
            COPY => false,
            AS_TEXT | AS_PREVIEW => self.image_switch() == Some(id),
            _ => true,
        }
    }

    pub(super) fn image_context(
        &self,
        cx: &gpui::App,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let active = self.active_viewer(cx).is_some();
        [("activeImagePreview", active)].into_iter()
    }

    /// Save As makes a copy, since a picture can't be changed here.
    pub(super) fn prompt_image_copy(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Image(page)) = self.tabs.get(self.active) else {
            return;
        };
        let source = page.path.clone();
        let target = self.ask_for_copy(&source, w, cx);
        cx.spawn_in(w, async move |this, cx| {
            if let Some(target) = target.await {
                let _ = this.update_here(cx, |app, w, cx| app.copy_image(source, target, w, cx));
            }
        })
        .detach();
    }

    pub(super) fn copy_image(
        &mut self,
        source: PathBuf,
        target: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if target == source || workspace::canonicalize(&target).is_ok_and(|it| it == source) {
            return;
        }
        let copy = {
            let target = target.clone();
            cx.background_spawn(async move { browse::copy(&source, &target) })
        };
        cx.spawn_in(w, async move |this, cx| {
            let done = copy.await;
            let _ = this.update_here(cx, |app, w, cx| match done {
                Ok(_) => {
                    app.workspace.refresh();
                    app.open_file(&target, None, w, cx);
                }
                Err(error) => app.message("error", format!("{error:#}"), cx),
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_known_by_their_names() {
        for name in ["a.PNG", "b.jpeg", "c.svg", "d.x.webp"] {
            assert!(is_image(Path::new(name)), "{name}");
        }
        for name in ["png", "a.png.txt", "a.tiff", ".gif"] {
            assert!(!is_image(Path::new(name)), "{name}");
        }
        for (name, kind) in [
            ("a.png", Some(Kind::Picture)),
            ("a.MP4", Some(Kind::Video)),
            ("a.webm", Some(Kind::Video)),
            ("a.oga", Some(Kind::Audio)),
            ("a.mp3", Some(Kind::Audio)),
            ("a.flac", None),
            ("a.PDF", Some(Kind::Pdf)),
        ] {
            assert_eq!(Kind::of(Path::new(name)), kind, "{name}");
        }
        assert_eq!(Kind::named("vscode.audioPreview"), Some(Kind::Audio));
        assert_eq!(Kind::named("default"), None);
        assert!(is_drawing(Path::new("a.Svg")) && !is_drawing(Path::new("a.png")));
    }

    #[test]
    fn the_longest_pattern_names_the_editor() {
        let rules = json!({"*.svg": "default", "*.icon.svg": IMAGE, "**/raw/*.svg": "my.raw",
            "*.png": 3, "[": "default"});
        let id = |path: &str| associated(rules.as_object().unwrap(), Path::new(path));
        assert_eq!(id("C:\\a\\b.SVG").as_deref(), Some("default"));
        assert_eq!(id("/a/b.icon.svg").as_deref(), Some(IMAGE));
        assert_eq!(id("/a/raw/b.svg").as_deref(), Some("my.raw"));
        assert_eq!(id("/a/b.png"), None);
    }
}
