//! Pictures in editors: which files open as pictures, their tabs and their
//! commands. A viewer does the rest.
use super::*;
use globset::GlobBuilder;
use pair::Pair;
use viewer::{Source, Viewer};
use zoom::{Scale, View};

pub(super) mod browse;
pub(super) mod carousel;
pub(super) mod compare;
pub(super) mod decode;
pub(super) mod pair;
#[cfg(windows)]
mod system;
mod tiles;
pub(super) mod viewer;
pub(super) mod zoom;

/// The name of the editor for extensions and settings.
pub(super) const IMAGE: &str = "imagePreview.previewEditor";
/// Why another editor is asked for when the picture is there already.
pub(super) const SHOWN: &str = "The file is shown as a picture.";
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

fn is_drawing(path: &Path) -> bool {
    has_extension(path, &["svg"])
}

/// The editor that the settings name for a file. The longest pattern wins.
fn associated(rules: &serde_json::Map<String, Value>, path: &Path) -> Option<String> {
    let whole = path.to_string_lossy().replace('\\', "/");
    let name = whole.rsplit('/').next().unwrap_or_default();
    let mut found: Vec<_> = (rules.iter())
        .filter_map(|(pattern, id)| Some((pattern, id.as_str()?)))
        .filter(|(pattern, _)| {
            let target = if pattern.contains('/') { &whole } else { name };
            pattern.len() <= 4096
                && GlobBuilder::new(pattern)
                    .literal_separator(true)
                    .case_insensitive(true)
                    .build()
                    .is_ok_and(|glob| glob.compile_matcher().is_match(target))
        })
        .collect();
    found.sort_by_key(|(pattern, _)| std::cmp::Reverse(pattern.len()));
    found.first().map(|(_, id)| (*id).to_owned())
}

pub(super) struct Page {
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    pub viewer: Entity<Viewer>,
    /// Where the viewer is scrolled to.
    hold: viewer::Hold,
    _follow: [gpui::Subscription; 2],
}

impl Page {
    pub fn view(&self) -> View {
        self.hold.view()
    }

    /// The file has another name now.
    pub fn moved(&mut self, path: PathBuf, cx: &mut gpui::App) {
        self.title = name(&path);
        self.viewer
            .update(cx, |viewer, _| viewer.moved(path.clone()));
        self.path = path;
    }
}

#[derive(Default)]
pub(super) struct State {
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
            Tab::Image(page) => Some(&page.viewer),
            Tab::Images(pair) => pair.sides.read(cx).viewer(),
            _ => None,
        }
    }

    pub(super) fn associated_editor(&self, path: &Path) -> Option<String> {
        associated(&self.settings.merged(Some(path), ASSOCIATIONS), path)
    }

    /// Whether a file opens as a picture.
    pub(super) fn opens_as_image(&self, path: &Path) -> bool {
        match self.associated_editor(path).as_deref() {
            Some("default") => false,
            Some(IMAGE) => path.is_file(),
            _ => is_image(path) && path.is_file(),
        }
    }

    pub(super) fn add_image(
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
            cx.subscribe_in(&viewer, w, move |app, _, event, w, cx| {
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
            hold: viewer.read(cx).hold.clone(),
            title: name(&path),
            path,
            viewer,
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

    /// Open a picture. An extension can have another editor for it, which
    /// then takes its place.
    pub(super) fn open_image(
        &mut self,
        path: PathBuf,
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
                let ix = self.add_image(path.clone(), View::default(), w, cx);
                self.replace_unopened(&path, ix)
            }
        };
        let ix = self.place_tab(ix, placement, w, cx);
        if shown.is_none() && self.associated_editor(&path).as_deref() != Some(IMAGE) {
            self.start_script_host(w, cx);
            self.ask_for_editor(&path, true);
        }
        ix
    }

    /// Let the extensions open a file if one of their editors is the usual
    /// one. `shown` tells that the file needs no text editor.
    pub(super) fn ask_for_editor(&self, path: &Path, shown: bool) {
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
        self.send(event);
    }

    /// Whether a second view of a tab can open.
    pub(super) fn can_duplicate(&self, ix: usize) -> bool {
        self.model_index(ix).is_some() || matches!(self.tabs[ix], Tab::Image(_))
    }

    pub(super) fn add_copy(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) -> usize {
        let Tab::Image(page) = &self.tabs[ix] else {
            return self.add_linked_view(ix, w, cx);
        };
        let (path, view) = (page.path.clone(), page.view());
        self.add_image(path, view, w, cx)
    }

    pub(super) fn shows_same(&self, ix: usize, other: usize) -> bool {
        match (&self.tabs[ix], &self.tabs[other]) {
            (Tab::Image(page), Tab::Image(other)) => page.path == other.path,
            _ => self.model_index(ix).is_some() && self.model_index(ix) == self.model_index(other),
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
        let path = page.path.clone();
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
    pub(super) fn show_as_image(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let active = self.tabs.get(self.active);
        let Some(tab) = active.filter(|tab| tab.path() == Some(path)) else {
            self.open_image(path.to_owned(), Default::default(), w, cx);
            return;
        };
        if matches!(tab, Tab::Image(_)) {
            return;
        }
        if tab.dirty() && self.sibling_view(self.active).is_none() {
            let text = "Save or discard changes before switching editors.";
            return self.message("warn", text, cx);
        }
        self.add_image(path.to_owned(), View::default(), w, cx);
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
                return self.show_as_image(&path.unwrap_or_default(), w, cx);
            }
            _ => {}
        }
        let viewer = match self.tabs.get(self.active) {
            // The palette and the status bar leave this tab out, but the
            // commands work.
            Some(Tab::Carousel(page)) => Some(page.carousel.read(cx).viewer()),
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
    pub(super) fn prompt_image_copy(&self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Image(page)) = self.tabs.get(self.active) else {
            return;
        };
        let source = page.path.clone();
        let folder = source.parent().unwrap_or(&self.workspace.root);
        let name = source.file_name().and_then(|name| name.to_str());
        let prompt = cx.prompt_for_new_path(folder, name);
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(Ok(Some(target))) = prompt.await {
                let _ = this.update_in(cx, |app, w, cx| app.copy_image(source, target, w, cx));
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
        if workspace::canonicalize(&target).is_ok_and(|target| target == source) {
            return;
        }
        let copy = {
            let target = target.clone();
            cx.background_spawn(async move { std::fs::copy(source, target) })
        };
        cx.spawn_in(w, async move |this, cx| {
            let done = copy.await;
            let _ = this.update_in(cx, |app, w, cx| match done {
                Ok(_) => {
                    app.workspace.refresh();
                    app.open_file(&target, None, w, cx);
                }
                Err(error) => app.message("error", error.to_string(), cx),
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
