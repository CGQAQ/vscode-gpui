//! The page in place of a file that can't be shown as text. It says why, and
//! has buttons for what helps.
use super::*;

/// No text editor opens more than this.
const MOST: u64 = document::MOST as u64;
const LIMIT: &str = "workbench.editorLargeFileConfirmation";
/// Whose text takes a moment.
const BIG: u64 = 10 << 20;
const BINARY: &str = "workbench.editor.defaultBinaryEditor";

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Why {
    Missing {
        /// The name could be the name of a new file.
        create: bool,
    },
    Folder {
        /// It is part of the workspace.
        inside: bool,
    },
    Large {
        size: u64,
        /// The user may open it anyway.
        asks: bool,
    },
    Binary,
    /// Text whose encoding isn't the expected one.
    Encoding,
    /// An extension reads the notebook, or could not read it.
    Notebook(Option<String>),
    Failed(String),
    /// An extension makes a second page for it.
    Opening,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Step {
    Create,
    NewWindow,
    Reveal,
    Anyway,
    Limit,
    Encoding,
    Text,
    Retry,
    Logs,
    /// Forget what is not saved in a notebook.
    Discard,
}

pub(super) struct Page {
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    pub why: Why,
    /// Unsaved changes of a notebook wait for its extension.
    pub draft: bool,
    /// The type of the notebook, as files can have several.
    pub kind: Option<String>,
    /// Where the notebook was when the last session ended.
    pub place: Option<notebook::Place>,
    /// Looks whether a missing file is there again.
    _watch: Option<Task<()>>,
}

impl Page {
    /// Whether nothing could show a notebook with unsaved changes.
    pub fn waits_with_draft(&self) -> bool {
        self.draft && matches!(self.why, Why::Notebook(Some(_)))
    }

    pub fn buttons(&self) -> Vec<(&'static str, Step)> {
        let mut buttons = self.why.buttons();
        if session::is_kept_notebook(&self.path) {
            // This file is not one of the user.
            buttons.retain(|(_, step)| *step != Step::Text);
        }
        if self.waits_with_draft() {
            buttons.push(("Discard Changes", Step::Discard));
        }
        buttons
    }
}

/// An editor of an extension may still open the file.
pub(super) struct Asked {
    why: Why,
    placement: host::Placement,
    /// The editor that the settings name was asked too.
    last: bool,
}

/// Sizes are written as VS Code writes them.
pub(super) fn size_text(bytes: u64) -> String {
    let units = [(1 << 30, "GB"), (1 << 20, "MB"), (1 << 10, "KB")];
    match units.into_iter().find(|(unit, _)| bytes >= *unit) {
        Some((unit, name)) => format!("{:.2}{name}", bytes as f64 / unit as f64),
        None => format!("{bytes}B"),
    }
}

impl Why {
    /// What keeps a file from being read at all. `limit` is in bytes.
    fn before(path: &Path, limit: u64) -> Option<Self> {
        let meta = match crate::disk::metadata(path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let name = path.file_name().and_then(|name| name.to_str());
                let create =
                    name.is_some_and(|name| workspace::operations::validate_name(name).is_ok());
                return Some(Self::Missing { create });
            }
            Err(error) => return Some(Self::Failed(error.to_string())),
        };
        let size = meta.len;
        if meta.folder {
            Some(Self::Folder { inside: false })
        } else if size > MOST {
            Some(Self::Large { size, asks: false })
        } else {
            (size > limit).then_some(Self::Large { size, asks: true })
        }
    }

    /// Why a file that was read is no text.
    fn after(path: &Path, error: &anyhow::Error) -> Self {
        let unreadable = || Self::Failed(format!("{error:#}"));
        if error.downcast_ref::<std::io::Error>().is_some() {
            return unreadable();
        }
        match crate::disk::read(path, MOST) {
            Ok(bytes) if bytes.contains(&0) => Self::Binary,
            Ok(bytes) if std::str::from_utf8(&bytes).is_err() => Self::Encoding,
            _ => unreadable(),
        }
    }

    pub fn text(&self) -> String {
        match self {
            Self::Missing { .. } => {
                "The editor could not be opened because the file was not found.".into()
            }
            Self::Folder { .. } => {
                "The file is not displayed in the text editor because it is a directory.".into()
            }
            Self::Large { size, asks } => {
                let size = size_text(*size);
                let mut text = format!(
                    "The file is not displayed in the text editor because it is very large ({size})."
                );
                if !asks {
                    text.push_str(" The editor can show up to 50 MB.");
                }
                text
            }
            Self::Binary | Self::Encoding => {
                "The file is not displayed in the text editor because it is either binary or uses an unsupported text encoding.".into()
            }
            Self::Notebook(None) => "Opening the notebook…".into(),
            Self::Opening => "Opening…".into(),
            Self::Failed(error) | Self::Notebook(Some(error)) => {
                format!("The editor could not be opened due to an unexpected error: {error}")
            }
        }
    }

    pub fn buttons(&self) -> Vec<(&'static str, Step)> {
        match self {
            Self::Missing { create: true } => vec![("Create File", Step::Create)],
            Self::Missing { .. } => vec![],
            Self::Folder { inside } => {
                let mut buttons = vec![("Open Folder", Step::NewWindow)];
                if *inside {
                    buttons.push(("Reveal Folder", Step::Reveal));
                }
                buttons
            }
            Self::Large { asks: true, .. } => vec![
                ("Open Anyway", Step::Anyway),
                ("Configure Limit", Step::Limit),
            ],
            Self::Large { .. } | Self::Opening => vec![],
            Self::Binary => vec![("Open Anyway", Step::Anyway)],
            Self::Encoding => vec![
                ("Open Anyway", Step::Anyway),
                ("Choose Encoding", Step::Encoding),
            ],
            Self::Notebook(None) => vec![("Open in Text Editor", Step::Text)],
            Self::Notebook(_) => vec![
                ("Open in Text Editor", Step::Text),
                ("Try Again", Step::Retry),
            ],
            Self::Failed(_) => vec![("Try Again", Step::Retry), ("Show Logs", Step::Logs)],
        }
    }

    /// Extensions can have editors for files that aren't text, or that are
    /// too large for the text editor.
    pub fn asks_extensions(&self) -> bool {
        matches!(self, Self::Large { .. } | Self::Binary | Self::Encoding)
    }
}

impl Workbench {
    pub(super) fn unopened_index(&self, path: &Path) -> Option<usize> {
        let shows = |tab: &Tab| matches!(tab, Tab::Unopened(page) if page.path == path);
        // Those keep their place until their extension has made a page.
        let mut tabs = 0..self.tabs.len();
        tabs.find(|&ix| shows(&self.tabs[ix]) && !self.is_waiting_page(ix))
    }

    /// The size from which opening a file has to be confirmed.
    fn large_file(&self, path: &Path) -> u64 {
        let megabytes = self.settings.at(Some(path), LIMIT, "").as_f64();
        (megabytes.unwrap_or(1024.).max(1.) * 1024. * 1024.) as u64
    }

    /// The size of the largest file that opens without a question.
    pub(super) fn most_bytes(&self, path: &Path) -> u64 {
        match self.unopened.anyway.as_deref() == Some(path) {
            true => MOST,
            false => self.large_file(path).min(MOST),
        }
    }

    /// Read a file, or tell why it can't be shown as text.
    pub(super) fn read_file(&self, path: &Path) -> Result<document::FileContents, Why> {
        let limit = self.most_bytes(path);
        if let Some(mut why) = Why::before(path, limit) {
            if let Why::Folder { inside } = &mut why {
                *inside = self.workspace.project.folder(path).is_some();
            }
            return Err(why);
        }
        let fallback = self.settings.default_encoding(Some(path)).encoding;
        document::read_as(path, None, fallback).map_err(|error| Why::after(path, &error))
    }

    /// An extension that has a page for a file reads it by itself. The text of
    /// a big one, which takes a while, would come for nothing.
    pub(super) fn text_can_wait(&self, path: &Path) -> Option<Why> {
        if self.host.is_none() || !self.unopened.knows_types || !self.has_own_editor(path) {
            return None;
        }
        let size = crate::disk::metadata(path).ok()?.len;
        let waits = (BIG..=self.most_bytes(path)).contains(&size);
        waits.then_some(Why::Large { size, asks: true })
    }

    /// Show what keeps `path` from being opened. Extensions are asked first.
    /// The result is the tab, or `NO_EDITOR` while the answer is open.
    pub(super) fn cannot_open(
        &mut self,
        path: PathBuf,
        why: Why,
        placement: host::Placement,
        ask: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        if ask && self.guess_first(&path, &why, &placement) {
            return NO_EDITOR;
        }
        if ask {
            return self.ask_which_editor(path, why, placement, w, cx);
        }
        self.show_unopened(path, why, placement, w, cx)
    }

    /// Extensions may have an editor for the file. Otherwise a page tells `why`
    /// it isn't shown.
    pub(super) fn ask_which_editor(
        &mut self,
        path: PathBuf,
        why: Why,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        if !self.unopened.knows_types && why.asks_extensions() {
            let ix = self.show_unopened(path, why, placement, w, cx);
            self.opened_early(ix);
            return ix;
        }
        if self.host.is_some() && why.asks_extensions() {
            let error = format!("{} • {}", name(&path), why.text());
            let wanted = self.associated_editor(&path);
            self.send(
                json!({"type":"openEditor","path":path,"auto":true,"readError":error,
                "wanted":wanted}),
            );
            let asked = Asked {
                why,
                placement,
                last: false,
            };
            self.unopened.asked.insert(path, asked);
            return NO_EDITOR;
        }
        self.show_unopened(path, why, placement, w, cx)
    }

    /// No editor of an extension opened the file. `text` tells that the user
    /// chose the text editor.
    pub(super) fn no_editor(
        &mut self,
        path: &Path,
        text: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text {
            if let Some(ix) = self.image_index(path) {
                self.image_as_text(ix, w, cx);
            }
            return self.show_as_text(path, w, cx);
        }
        let Some(mut asked) = self.unopened.asked.remove(path) else {
            return;
        };
        if matches!(asked.why, Why::Large { size, .. } if size <= self.most_bytes(path)) {
            self.open_file_as(path, None, false, asked.placement, w, cx);
            return;
        }
        let wanted = self.settings.at(Some(path), BINARY, "").as_str();
        match wanted.unwrap_or_default() {
            "default" if asked.why == Why::Binary => {
                self.show_unopened(path.to_owned(), asked.why, asked.placement, w, cx);
                self.show_as_text(path, w, cx);
            }
            id if !id.is_empty() && asked.why == Why::Binary && !asked.last => {
                let error = asked.why.text();
                self.send(json!({"type":"openEditor","path":path,"viewType":id,
                    "readError":error}));
                asked.last = true;
                self.unopened.asked.insert(path.to_owned(), asked);
            }
            _ => {
                self.show_unopened(path.to_owned(), asked.why, asked.placement, w, cx);
            }
        }
    }

    pub(super) fn show_unopened(
        &mut self,
        path: PathBuf,
        why: Why,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let ix = self.add_unopened(path, why, w, cx);
        self.place_tab(ix, placement, w, cx)
    }

    /// The tab of the page for a file. The caller has to place a new one.
    pub(super) fn add_unopened(
        &mut self,
        path: PathBuf,
        why: Why,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let watch = (matches!(why, Why::Missing { .. }) && !crate::remote::is(&path))
            .then(|| watch(path.clone(), w, cx));
        if let Some(ix) = self.unopened_index(&path) {
            if let Tab::Unopened(page) = &mut self.tabs[ix] {
                page.why = why;
                page._watch = watch;
            }
            ix
        } else {
            self.unopened.last += 1;
            let draft = self.title_of_draft(&path);
            self.tabs.push(Tab::Unopened(Box::new(Page {
                id: self.unopened.last,
                draft: draft.is_some(),
                title: draft.unwrap_or_else(|| name(&path)),
                path,
                why,
                kind: None,
                place: None,
                _watch: watch,
            })));
            self.tabs.len() - 1
        }
    }

    /// Remember a file that opens before the window knows the editors of the
    /// extensions. One of them can be for it.
    pub(super) fn opened_early(&mut self, ix: usize) -> bool {
        let early = !self.unopened.knows_types;
        if early && let Some(tab) = self.tabs.get(ix) {
            self.unopened.early.push(tab.tab_id());
        }
        early
    }

    /// Which of its types the notebook of a page has.
    pub(super) fn unopened_as(&mut self, ix: usize, kind: Option<String>) {
        if let Tab::Unopened(page) = &mut self.tabs[ix]
            && kind.is_some()
        {
            page.kind = kind;
        }
    }

    pub(super) fn unopened_kind(&self, path: &Path) -> Option<&str> {
        match &self.tabs[self.unopened_index(path)?] {
            Tab::Unopened(page) => page.kind.as_deref(),
            _ => None,
        }
    }

    /// One more page that waits for the same notebook, in another group.
    pub(super) fn add_waiting_page(&mut self, path: &Path) -> Option<usize> {
        // Files that only exist for a session have another name in this one.
        let same = |page: &Page| {
            page.path == path
                || session::is_kept_notebook(path) && page.path.file_name() == path.file_name()
        };
        let page = self.tabs.iter().find_map(|tab| match tab {
            Tab::Unopened(page) if matches!(page.why, Why::Notebook(_)) && same(page) => Some(page),
            _ => None,
        })?;
        self.unopened.last += 1;
        let page = Page {
            id: self.unopened.last,
            path: page.path.clone(),
            title: page.title.clone(),
            why: Why::Notebook(None),
            draft: page.draft,
            kind: page.kind.clone(),
            place: None,
            _watch: None,
        };
        self.tabs.push(Tab::Unopened(Box::new(page)));
        Some(self.tabs.len() - 1)
    }

    /// The extension could not make the second page.
    pub(super) fn copy_failed(&mut self, id: &str, error: String, cx: &mut Context<Self>) {
        if let Some(Tab::Unopened(page)) = self.tabs.iter_mut().find(|tab| tab.tab_id() == id) {
            page.why = Why::Failed(error);
            cx.notify();
        }
    }

    /// Where the file opens that extensions were asked about.
    pub(super) fn asked_placement(&self, path: &Path) -> Option<host::Placement> {
        let asked = self.unopened.asked.get(path)?;
        Some(asked.placement.clone())
    }

    /// An editor opened the file.
    pub(super) fn unopened_answered(&mut self, path: &Path) {
        self.unopened.asked.remove(path);
    }

    /// The page of a file gives its place to the editor at the end of the
    /// tabs.
    pub(super) fn replace_unopened(&mut self, path: &Path, ix: usize) -> usize {
        self.unopened_answered(path);
        match self.unopened_index(path) {
            Some(page) if ix + 1 == self.tabs.len() => {
                self.tabs.swap_remove(page);
                page
            }
            _ => ix,
        }
    }

    pub(super) fn is_missing(&self, path: &Path) -> bool {
        let page = self.unopened_index(path).map(|ix| &self.tabs[ix]);
        matches!(page, Some(Tab::Unopened(page)) if matches!(page.why, Why::Missing { .. }))
    }

    /// The file of a page has another name now.
    pub(super) fn unopened_moved(
        &mut self,
        ix: usize,
        path: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Tab::Unopened(page) = &mut self.tabs[ix] {
            if page._watch.is_some() {
                page._watch = Some(watch(path.clone(), w, cx));
            }
            page.title = name(&path);
            page.path = path;
        }
    }

    /// A page takes the place of an editor until there is another one.
    pub(super) fn wait_in_place(&mut self, ix: usize, path: PathBuf) {
        self.tabs[ix] = self.opening(path);
    }

    /// The same at the end of the tabs, also beside others for this file.
    pub(super) fn add_opening(
        &mut self,
        path: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        // The size only matters for the text editor.
        let why = Why::before(&path, MOST).filter(|why| !matches!(why, Why::Large { .. }));
        if let Some(why) = why {
            return self.add_unopened(path, why, w, cx);
        }
        let page = self.opening(path);
        self.tabs.push(page);
        self.tabs.len() - 1
    }

    fn opening(&mut self, path: PathBuf) -> Tab {
        self.unopened.last += 1;
        Tab::Unopened(Box::new(Page {
            id: self.unopened.last,
            title: name(&path),
            path,
            why: Why::Opening,
            draft: false,
            kind: None,
            place: None,
            _watch: None,
        }))
    }

    /// A file that was missing is there now.
    pub(super) fn appeared(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.unopened_index(path) else {
            return;
        };
        let id = self.tabs[ix].tab_id();
        match &mut self.tabs[ix] {
            // The extension that had the file open gets it again.
            Tab::Unopened(page) if self.awaited.has(&id) => {
                page.why = Why::Opening;
                page._watch = None;
                self.ask_for_awaited();
                cx.notify();
            }
            _ => self.open_in_place(ix, w, cx),
        }
    }

    /// Open the file of a page in its tab, or tell why that can't be done.
    pub(super) fn open_in_place(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Tab::Unopened(page) = &self.tabs[ix] else {
            return;
        };
        let path = &page.path.clone();
        let text = self.index(path).and_then(|ix| self.model_index(ix));
        let opened = if let Some(kind) = self.opens_as_media(path) {
            Ok(self.add_media(path.to_owned(), kind, Default::default(), w, cx))
        } else if let Some(text) = text {
            Ok(self.add_linked_view(text, w, cx))
        } else {
            (self.read_file(path))
                .map(|contents| self.add_doc(Some(path.to_owned()), contents, w, cx))
        };
        match opened {
            Ok(_) => {
                let active = self.active;
                self.unopened_answered(path);
                self.tabs.swap_remove(ix);
                self.start_script_host(w, cx);
                if active == ix {
                    self.activate(ix, w, cx);
                } else {
                    self.title(w);
                }
            }
            Err(why) => {
                if let Tab::Unopened(page) = &mut self.tabs[ix] {
                    page.why = why;
                }
            }
        }
        cx.notify();
    }

    /// Open a file in the text editor although it isn't text.
    fn show_as_text(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let file = path.to_owned();
        if self.loads_then(path, MOST, w, cx, move |app, w, cx| {
            app.show_as_text(&file, w, cx);
        }) {
            return;
        }
        if self.unopened_index(path).is_none() {
            return;
        }
        let fallback = self.settings.default_encoding(Some(path)).encoding;
        match document::read_any(path, None, fallback) {
            Ok(contents) => {
                let ix = self.add_doc(Some(path.to_owned()), contents, w, cx);
                let ix = self.replace_unopened(path, ix);
                self.start_script_host(w, cx);
                self.activate(ix, w, cx);
            }
            Err(error) => self.message("error", format!("{} • {error}", name(path)), cx),
        }
    }

    pub(super) fn page_button(
        &mut self,
        id: u64,
        step: Step,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shows = |tab: &Tab| matches!(tab, Tab::Unopened(page) if page.id == id);
        let Some(ix) = self.tabs.iter().position(shows) else {
            return;
        };
        let Tab::Unopened(page) = &self.tabs[ix] else {
            return;
        };
        let (path, why) = (page.path.clone(), page.why.clone());
        self.groups.keep(ix);
        match step {
            Step::Create => {
                if let Err(error) = self.create_missing(&path, w, cx) {
                    self.message("error", format!("{error:#}"), cx);
                }
            }
            Step::NewWindow => {
                let project = workspace::Project::open(vec![path]);
                self.open_project(project, windows::Place::New, w, cx);
            }
            Step::Reveal => self.file_command(file_commands::SHOW, Some(path), w, cx),
            Step::Anyway if matches!(why, Why::Large { .. }) => {
                self.unopened.anyway = Some(path.clone());
                self.open_file(&path, None, w, cx);
                self.unopened.anyway = None;
            }
            Step::Anyway if self.host.is_some() => self.send(json!({
                "type":"openEditor", "path":path, "pick":true, "readError":why.text()
            })),
            Step::Anyway => self.show_as_text(&path, w, cx),
            Step::Limit => self.show_settings(Some(LIMIT), w, cx),
            Step::Encoding => {
                self.pick(Picker::Encoding(encoding::Menu::open(path)), w, cx);
            }
            Step::Text => self.open_notebook_text(&path, w, cx),
            Step::Retry if matches!(why, Why::Notebook(_)) => {
                self.open_as_notebook(path, None, Default::default(), w, cx);
            }
            Step::Retry if self.awaited.has(&self.tabs[ix].tab_id()) => {
                self.await_again(ix, w, cx);
            }
            Step::Retry => {
                self.open_file(&path, None, w, cx);
            }
            Step::Discard => self.ask_to_discard_draft(path, w, cx),
            Step::Logs => self.show_bottom(Bottom::Output, w, cx),
        }
    }

    fn create_missing(
        &mut self,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        if self.workspace.project.folder(path).is_some() {
            return self.create_file(path, w, cx);
        }
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::File::create_new(path)?;
        self.open_file(path, None, w, cx);
        Ok(())
    }
}

/// Open a missing file as soon as it is there.
fn watch(path: PathBuf, w: &mut Window, cx: &mut Context<Workbench>) -> Task<()> {
    cx.spawn_in(w, async move |this, cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(950))
                .await;
            let look = path.clone();
            if cx.background_spawn(async move { look.exists() }).await {
                break;
            }
        }
        let _ = this.update_here(cx, |app, w, cx| app.appeared(&path, w, cx));
    })
}

#[derive(Default)]
pub(super) struct State {
    /// What the extension host does with notebooks as soon as it runs.
    pub first: Option<Value>,
    last: u64,
    asked: BTreeMap<PathBuf, Asked>,
    /// Tabs with files that opened before the editors of the extensions were
    /// known.
    pub early: Vec<String>,
    /// Whether the extensions have named their editors.
    pub knows_types: bool,
    /// The large file that is being opened although it is large.
    anyway: Option<PathBuf>,
    #[cfg(feature = "smoke")]
    pub buttons:
        std::rc::Rc<std::cell::RefCell<BTreeMap<&'static str, gpui::Bounds<gpui::Pixels>>>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn labels(why: &Why) -> Vec<&'static str> {
        why.buttons().into_iter().map(|(text, _)| text).collect()
    }

    #[test]
    fn a_page_names_the_reason_and_what_helps() {
        let folder = tempfile::tempdir().unwrap();
        let base = folder.path();
        let limit = 2 * 1024 * 1024;
        let missing = Why::before(&base.join("gone.txt"), limit).unwrap();
        assert_eq!(missing, Why::Missing { create: true });
        assert_eq!(labels(&missing), ["Create File"]);
        let inside = Why::before(base, limit).unwrap();
        assert_eq!(labels(&inside), ["Open Folder"]);
        assert_eq!(
            labels(&Why::Folder { inside: true }),
            ["Open Folder", "Reveal Folder"]
        );

        let large = base.join("large.txt");
        fs::write(&large, vec![b'a'; limit as usize]).unwrap();
        assert_eq!(Why::before(&large, limit), None);
        fs::write(&large, vec![b'a'; limit as usize + 1]).unwrap();
        let why = Why::before(&large, limit).unwrap();
        assert_eq!(labels(&why), ["Open Anyway", "Configure Limit"]);
        assert!(why.text().ends_with("very large (2.00MB)."));
        let why = Why::Large {
            size: MOST + 1,
            asks: false,
        };
        assert!(labels(&why).is_empty() && why.text().contains("50 MB"));
    }

    #[test]
    fn bytes_that_are_no_text_are_told_from_other_encodings() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.bin");
        let why = |bytes: &[u8]| {
            fs::write(&path, bytes).unwrap();
            let error = document::read(&path).err().unwrap();
            Why::after(&path, &error)
        };
        assert_eq!(why(b"PK\x03\x00"), Why::Binary);
        assert_eq!(why(b"caf\xe9"), Why::Encoding);
    }

    #[test]
    fn sizes_have_two_digits_after_the_point() {
        assert_eq!(size_text(12), "12B");
        assert_eq!(size_text(1536), "1.50KB");
        assert_eq!(size_text(3 << 30), "3.00GB");
    }
}
