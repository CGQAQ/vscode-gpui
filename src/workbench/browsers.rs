//! Browser tabs are native editors. An extension can observe their public
//! metadata but must ask separately before opening a URL or attaching.
use super::*;
use crate::webview::{
    Ask, Browser, DomQuery, Failure, Files, News, PATIENCE, Phase, Reporter, Start, Tools, Trust,
    browser_url, dom_reply, now, page_origin,
};
use crate::workbench::locale::Hint;
use anyhow::{Context as _, Result, ensure};
use gpui::{App, FutureExt};
use host::BrowserAction;
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    sync::Arc,
};

mod address;
mod asleep;
mod bar;
mod commands;
mod devices;
mod failures;
mod finder;
pub(super) mod list;
mod menu;
mod notices;
#[cfg(feature = "smoke")]
mod probe;
mod refresh;
mod rights;
mod storage;
mod store;
mod suggest;
mod tools;
mod zoom;

pub(super) use asleep::Saved;
pub(super) use commands::*;
pub(crate) use commands::{keys, open_key};
pub(super) use devices::Drag;

const BLANK: &str = "about:blank";
const LOCAL_LINKS: &str = "workbench.browser.openLocalhostLinks";
const PLACE: &str = "workbench.browser.newTabPlacement";
const MOST_VISITS: &str = "workbench.browser.maxHistoryEntries";
/// The end of a longer title is not on the tab.
const LABEL: usize = 30;

/// Where pages of extensions keep what they store.
pub(super) fn pages() -> Option<PathBuf> {
    store::dir().map(|dir| dir.join("pages"))
}

/// What all browser tabs of a window share.
#[derive(Default)]
pub(super) struct State {
    store: store::Store,
    saving: Option<Task<()>>,
    /// Writes the last changes when the window closes.
    quit: Option<gpui::Subscription>,
    /// By their key, without those of private tabs.
    storages: BTreeMap<String, Rc<storage::Shared>>,
    /// New storages of private tabs that came back, by the key from before.
    renewed: BTreeMap<String, std::rc::Weak<storage::Shared>>,
    clearing: Option<Task<()>>,
    /// The device and scale that the next emulated tab starts with.
    device: (crate::webview::Device, Option<f64>),
    /// The menu that was opened last in a page.
    menu: Option<(String, Vec<menu::Act>)>,
    /// The questions of pages in a workflow, and the button for them.
    #[cfg(feature = "smoke")]
    asked: Vec<String>,
    #[cfg(feature = "smoke")]
    answer: usize,
    /// How often extensions looked into pages.
    #[cfg(feature = "smoke")]
    pub looks: std::cell::Cell<usize>,
}

pub(super) struct Page {
    pub id: String,
    pub title: String,
    label: String,
    pub url: String,
    pub browser: asleep::Sleeper,
    pub address: Entity<InputState>,
    /// The tab belongs to a file and shows nothing else.
    pub file: Option<PathBuf>,
    shared: Rc<storage::Shared>,
    /// A step of `zoom::FACTORS`.
    zoom: usize,
    /// Whether the size that was just chosen is at least the usual one.
    zoomed: Option<(bool, Task<()>)>,
    finder: Option<finder::Finder>,
    /// The device that shows the page, while its bar is open.
    emulated: Option<Box<devices::Emulated>>,
    questions: rights::Questions,
    /// The names of its notifications, the oldest first.
    notices: Vec<String>,
    /// Whether the page follows its file, if not as the setting says.
    refreshes: Option<bool>,
    icon: Option<Arc<gpui::Image>>,
    png: Option<Vec<u8>>,
    /// The address that loads.
    loading: Option<String>,
    failure: Option<Failure>,
    /// The title of the page that a failure covered.
    below: Option<String>,
    /// Whether there is a page before and after this one.
    ways: (bool, bool),
    list: Option<suggest::List>,
    /// Says why the page is not secure.
    notice: bool,
    /// The click that is going on gave the address the keyboard.
    fresh: bool,
    /// The user typed or chose the address of the next page.
    typed: bool,
    /// The visit in the history, and the place of the page in this tab.
    visit: Option<(i64, store::Visit)>,
    /// Sites where the user let an extension read the page.
    approved: BTreeSet<String>,
    tools: tools::Lines,
    loads: u64,
    _input: gpui::Subscription,
}

fn host_label(url: &str) -> String {
    if url == BLANK {
        return "Browser".to_owned();
    }
    let Ok(url) = url::Url::parse(url) else {
        return "Browser".into();
    };
    let name = match url.scheme() {
        "file" => url.path_segments().and_then(|mut parts| parts.next_back()),
        _ => url.host_str(),
    };
    let name = name.filter(|name| !name.is_empty()).unwrap_or("Browser");
    let name = percent_encoding::percent_decode_str(name);
    name.decode_utf8_lossy().into_owned()
}

fn shortened(title: &str) -> String {
    match title.char_indices().nth(LABEL) {
        Some((at, _)) => format!("{}…", &title[..at]),
        None => title.to_owned(),
    }
}

/// An address without what comes after the name of the page.
fn plain_url(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// The address of a page that this computer serves.
pub(super) fn local_page(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw).ok()?;
    let local = match url.host()? {
        url::Host::Domain(name) => name == "localhost",
        url::Host::Ipv4(ip) => ip.is_loopback() || ip.is_unspecified(),
        url::Host::Ipv6(ip) => ip.is_loopback() || ip.is_unspecified(),
    };
    (local
        && matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.into())
}

/// A link of a text that may open a page when someone clicks it.
pub(super) fn web_link(raw: &str) -> Option<String> {
    crate::registry::details::https_link(raw).or_else(|| local_page(raw))
}

/// The page of this computer that gets a tab here instead of the browser.
pub(super) fn tab_link(settings: &settings::Settings, url: &str) -> Option<String> {
    let here = settings.get(LOCAL_LINKS, "").as_bool() == Some(true);
    local_page(url).filter(|_| here)
}

/// Whether a file can have a browser tab.
pub(super) fn opens_file(path: &Path) -> bool {
    is_page_file(path)
}

/// A file that a browser tab can show. The last two have all their files in one.
fn is_page_file(path: &Path) -> bool {
    let extension = path.extension().and_then(|text| text.to_str());
    let kinds = ["html", "htm", "mht", "mhtml"];
    extension.is_some_and(|text| kinds.iter().any(|name| name.eq_ignore_ascii_case(text)))
}

impl Page {
    /// The title on the tab.
    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn tooltip(&self) -> String {
        match self.url == BLANK {
            true => self.title.clone(),
            false => format!("{} ({})", self.title, plain_url(&self.url)),
        }
    }

    pub fn icon(&self) -> Option<Arc<gpui::Image>> {
        let shown = self.loading.is_none() && self.failure.is_none();
        self.icon.clone().filter(|_| shown)
    }

    pub fn loads_now(&self) -> bool {
        self.loading.is_some()
    }

    /// Nothing was opened here yet.
    fn is_new(&self) -> bool {
        self.url == BLANK && self.failure.is_none() && self.loading.is_none()
    }

    fn snapshot(&self) -> Value {
        json!({"id":self.id, "url":self.url,"title":self.title,"loads":self.loads})
    }

    /// Know in this window when someone uses the page.
    pub(super) fn follow(
        &mut self,
        app: gpui::WeakEntity<Workbench>,
        w: &mut Window,
        cx: &mut App,
    ) {
        let id = self.id.clone();
        let focus = self.browser.focus_handle(cx);
        let used = auxiliary::webs::used(app, focus, w, cx, move |app, _, w, cx| {
            let ix = app.browser_index(&id).filter(|ix| *ix != app.active);
            if let Some(ix) = ix.filter(|ix| app.groups.visible(*ix)) {
                app.activate(ix, w, cx);
            }
        });
        self.browser.hear(used);
    }

    fn set_address(&self, w: &mut Window, cx: &mut App) {
        let value = self.loading.as_ref().unwrap_or(&self.url);
        let value = if value == BLANK { "" } else { value };
        if self.address.read(cx).value().as_str() != value {
            self.address
                .update(cx, |field, cx| field.set_value(value.to_owned(), w, cx));
        }
    }

    fn set_title(&mut self, title: String) -> bool {
        let changed = self.title != title;
        self.label = shortened(&title);
        self.title = title;
        changed
    }

    /// Follow a load. Whether the user sees any of it.
    fn progress(&mut self, phase: Option<Phase>) -> bool {
        let Some(phase) = phase else { return false };
        match phase {
            Phase::Loading(url) => {
                self.uncover();
                self.questions.forget();
                self.notice = false;
                self.loading = Some(url);
            }
            Phase::Done => self.loading = None,
            Phase::Failed(failure) => {
                self.loading = None;
                // Otherwise the page is still there, below the message.
                if !failure.kept {
                    self.icon = None;
                    self.png = None;
                    self.visit = None;
                }
                self.typed = false;
                self.failure = Some(failure);
            }
        }
        true
    }

    /// Take the message about a failure away. The page below it was silent.
    fn uncover(&mut self) {
        if self.failure.take().is_some_and(|failure| failure.kept) {
            self.below = self.browser.title();
        }
    }

    fn set_icon(&mut self, png: Option<Vec<u8>>) {
        self.png = png.filter(|png| fits_a_tab(png));
        let image = |png: &Vec<u8>| gpui::Image::from_bytes(gpui::ImageFormat::Png, png.clone());
        self.icon = self.png.as_ref().map(image).map(Arc::new);
    }

    fn refresh(&mut self, title: Option<String>, load: bool, w: &mut Window, cx: &mut App) -> bool {
        let shown = match &self.failure {
            Some(failure) => Ok(failure.url.clone()),
            None => self.browser.url(),
        };
        let Ok(url) = shown else {
            return false;
        };
        let changed = self.url != url;
        self.url = url;
        if !self.address.focus_handle(cx).is_focused(w) {
            self.set_address(w, cx);
        }
        if title.is_none() && (!changed || !load) && self.failure.is_none() {
            return changed;
        }
        let title = title
            .or_else(|| self.below.take())
            .filter(|s| !s.trim().is_empty() && s != BLANK && self.failure.is_none())
            .unwrap_or_else(|| host_label(&self.url));
        self.set_title(title) || changed
    }

    fn focus_address(&self, w: &mut Window, cx: &mut App) {
        self.address.update(cx, |field, cx| {
            field.focus(w, cx);
            field.set_selected_range(0..field.value().len(), cx);
        });
    }
}

/// Sites choose their icon. A huge one would take memory for nothing.
fn fits_a_tab(png: &[u8]) -> bool {
    let size = |at: usize| {
        let bytes = png.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_be_bytes(bytes))
    };
    png.starts_with(b"\x89PNG\r\n\x1a\n")
        && [16, 20]
            .into_iter()
            .all(|at| size(at).is_some_and(|size| (1..=512).contains(&size)))
}

impl Workbench {
    fn browser_index(&self, id: &str) -> Option<usize> {
        self.tabs
            .iter()
            .position(|t| matches!(t,Tab::Browser(page) if page.id==id))
    }

    fn browser_page_mut(&mut self, id: &str) -> Option<&mut Page> {
        let ix = self.browser_index(id)?;
        match &mut self.tabs[ix] {
            Tab::Browser(page) => Some(page),
            _ => None,
        }
    }

    fn browser_page(&self, id: &str) -> Option<&Page> {
        match &self.tabs[self.browser_index(id)?] {
            Tab::Browser(page) => Some(page),
            _ => None,
        }
    }

    pub(super) fn sync_browser_tabs(&self) {
        let mut active = None;
        let tabs: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(ix, tab)| {
                let Tab::Browser(page) = tab else {
                    return None;
                };
                if ix == self.active {
                    active = Some(&page.id);
                }
                Some(page.snapshot())
            })
            .collect();
        if !tabs.is_empty()
            || self
                .last_tabs
                .as_ref()
                .and_then(|last| last["tabs"].as_array())
                .is_some_and(|tabs| tabs.iter().any(|t| t["kind"] == "browser"))
        {
            self.send(json!({"type":"browserTabs","tabs":tabs,"active":active}));
        }
    }

    /// Show a page in a new tab.
    fn open_browser(
        &mut self,
        url: &str,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        self.open_browser_with(url, None, placement, w, cx)
    }

    /// The same, with the storage of another tab.
    fn open_browser_with(
        &mut self,
        url: &str,
        shared: Option<Rc<storage::Shared>>,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let url = browser_url(url)?;
        self.start_browser(url, None, shared, placement, w, cx)
    }

    /// The page can use other files of the folders that the user trusts.
    pub(super) fn open_browser_file(
        &mut self,
        path: &Path,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let files = self.files_of(path)?;
        let url = files.url().to_owned();
        self.start_browser(url, Some((path.to_owned(), files)), None, placement, w, cx)
    }

    /// The files that the page of a file can use.
    fn files_of(&self, path: &Path) -> Result<Files> {
        let folders = &self.workspace.project.folders;
        let roots: Vec<_> = match self.trust.trusted {
            true => folders.iter().map(|folder| folder.path.clone()).collect(),
            false => vec![],
        };
        Files::new(path, &roots)
    }

    fn start_browser(
        &mut self,
        url: String,
        file: Option<(PathBuf, Files)>,
        shared: Option<Rc<storage::Shared>>,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        self.load_browser_store(cx);
        let (file, files) = file.unzip();
        self.forget_private();
        let shared = match shared {
            Some(shared) => shared,
            None => self.new_storage(cx)?,
        };
        let mut page = self.new_page(url, file, shared, w, cx);
        let rights = self.browsers.store.rights(&page.shared.key);
        page.wake(self.usual_agent(), rights, files, w, cx)?;
        let dto = page.snapshot();
        self.tabs.push(Tab::Browser(page));
        self.place_tab(self.tabs.len() - 1, placement, w, cx);
        Ok(dto)
    }

    /// A tab whose page has not started yet.
    fn new_page(
        &self,
        url: String,
        file: Option<PathBuf>,
        shared: Rc<storage::Shared>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Box<Page> {
        let hint = self.address_hint();
        let address = cx.new(|cx| {
            let mut field = InputState::new(w, cx).hint(hint, w, cx);
            field.set_readonly(file.is_some(), cx);
            field
        });
        let id = format!("browser:{}", address.entity_id().as_u64());
        let _input = cx.subscribe_here(&address, w, {
            let id = id.clone();
            move |app, field, event: &InputEvent, w, cx| match event {
                InputEvent::PressEnter { .. } => app.accept_address(&id, w, cx),
                InputEvent::Focus => app.suggest_addresses(&id, false, cx),
                // Enter can change the field once more after the keyboard left.
                InputEvent::Change if !field.focus_handle(cx).is_focused(w) => {}
                InputEvent::Change => app.suggest_addresses(&id, true, cx),
                InputEvent::Blur => {
                    if let Some(page) = app.browser_page_mut(&id) {
                        page.list = None;
                        page.set_address(w, cx);
                        cx.notify();
                    }
                }
            }
        });
        let title = host_label(&url);
        let mut page = Box::new(Page {
            id,
            label: shortened(&title),
            title,
            browser: asleep::Sleeper::new(&url, cx),
            address,
            file,
            shared,
            zoom: 7,
            zoomed: None,
            finder: None,
            emulated: None,
            questions: Default::default(),
            notices: vec![],
            refreshes: None,
            icon: None,
            png: None,
            loading: None,
            url,
            failure: None,
            below: None,
            ways: (false, false),
            list: None,
            notice: false,
            fresh: false,
            typed: false,
            visit: None,
            approved: BTreeSet::new(),
            tools: Default::default(),
            loads: 0,
            _input,
        });
        page.follow(cx.weak_entity(), w, cx);
        page.set_address(w, cx);
        page
    }

    fn hear_browser(&mut self, id: &str, news: News, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        page.loads += news.loads;
        let mut changed = news.hits.is_some_and(|hits| page.set_hits(hits, w, cx));
        let searches = news.loads > 0 && page.shown_finder().is_some();
        let inspected = news.loads > 0 && !page.approved.is_empty();
        let was = page.url.clone();
        if news.load && page.emulated.is_some() {
            page.browser.renew_device();
            changed = true;
        }
        changed |= page.progress(news.phase);
        if let Some(icon) = news.icon {
            page.set_icon(icon);
            changed = true;
        }
        let ways = page.browser.ways();
        changed |= std::mem::replace(&mut page.ways, ways) != ways;
        let named = news.title.is_some();
        changed |= page.refresh(news.title, news.load, w, cx);
        let settled = page.loading.is_none() && page.failure.is_none();
        if settled && (news.loads > 0 || page.url != was) {
            self.note_visit(id, cx);
        } else if named || changed {
            self.describe_visit(id, cx);
        }
        if searches {
            self.search_loaded(id, w, cx);
        }
        if changed {
            self.title(w);
            cx.notify();
        }
        // A reload can replace the document at the same URL.
        if inspected {
            self.sync_browser_tabs();
        }
    }

    /// Do what a page asks for, as far as it may.
    fn answer_page(&mut self, id: &str, ask: Ask, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.browser_index(id) else {
            return;
        };
        let result = match ask {
            Ask::Close => {
                self.close(ix, w, cx);
                return;
            }
            Ask::Menu(menu) => return self.show_page_menu(id, menu, w, cx),
            Ask::Permission(request) => {
                return self.ask_for_page(id, rights::Question::Right(request), w, cx);
            }
            Ask::Download(file) => {
                return self.ask_for_page(id, rights::Question::Download(file), w, cx);
            }
            Ask::Message(message) => {
                return self.ask_for_page(id, rights::Question::Message(message), w, cx);
            }
            Ask::SignIn(sign_in) => {
                return self.ask_for_page(id, rights::Question::SignIn(sign_in), w, cx);
            }
            Ask::Notify(notice) => return self.show_notice(id, notice, w, cx),
            Ask::Unnotify(key) => return self.hide_notice(id, &key, cx),
            Ask::Paste(paste) => return self.paste_for_page(id, paste, cx),
            Ask::Downloaded { path, complete } => return self.downloaded(&path, complete, cx),
            Ask::Open { url, behind } => self.open_beside_page(ix, &url, behind, w, cx),
            Ask::Follow(url) => self.open_beside_page(ix, &url, false, w, cx),
        };
        if result.is_err() {
            let text = "This link cannot be opened in a browser tab.";
            self.message("warn", text, cx);
        }
    }

    /// Show where a link leads next to the tab that has it.
    fn open_beside_page(
        &mut self,
        ix: usize,
        url: &str,
        behind: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let (from_file, shared) = match &self.tabs[ix] {
            Tab::Browser(page) => (page.file.is_some(), Some(page.shared.clone())),
            _ => (false, None),
        };
        let group = self.groups.group_of(ix);
        let placement = host::Placement {
            column: group.map(|group| group as i32),
            preserve_focus: behind,
            background: behind,
            preview: Some(false),
            ..Default::default()
        };
        // Only a file leads to other files.
        match crate::webview::file_path(url).filter(|_| from_file) {
            Some(path) => self.open_browser_file(&path, placement, w, cx)?,
            None => self.open_browser_with(url, shared, placement, w, cx)?,
        };
        Ok(())
    }

    /// Opens a page that the user clicked on. Pages of this computer can have
    /// a tab here, all others belong to the browser of the system.
    pub(super) fn open_page(
        &mut self,
        url: &str,
        from: sites::From,
        beside: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = tab_link(&self.settings, url) {
            if let Err(error) = self.open_aside(&page, beside, w, cx) {
                self.message("error", error.to_string(), cx);
            }
        } else {
            self.visit(url, from, w, cx).detach();
        }
    }

    /// Load what someone typed or chose.
    fn browse(
        &mut self,
        id: &str,
        address: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let address = address::complete(address);
        let page = self.browser_page_mut(id).context("Browser tab closed")?;
        if let Some(path) = crate::webview::file_path(&address)
            && page.file.is_none()
        {
            // Files have tabs of their own, which other pages never get.
            let is_new = page.is_new();
            let ix = self.browser_index(id);
            self.open_browser_file(&path, Default::default(), w, cx)?;
            if let Some(ix) = ix.filter(|_| is_new) {
                self.close(ix, w, cx);
            }
            return Ok(());
        }
        page.browser.navigate(&address)?;
        page.typed = true;
        page.list = None;
        page.loading = browser_url(&address).ok();
        let focus = page.browser.focus_handle(cx);
        page.set_address(w, cx);
        w.focus(&focus, cx);
        cx.notify();
        Ok(())
    }

    fn load_browser_store(&mut self, cx: &mut Context<Self>) {
        if let Some(dir) = store::dir() {
            self.browsers.store.refresh(&dir);
        }
        for shared in self.browsers.storages.values() {
            self.renew_trust(shared);
        }
        if self.browsers.quit.is_none() {
            self.browsers.quit = Some(cx.on_app_quit(|app, _| {
                let edits = app.browsers.store.waiting();
                if let Some(dir) = store::dir().filter(|_| !edits.is_empty()) {
                    let _ = store::write(&dir, &edits);
                }
                async {}
            }));
        }
    }

    /// Changes wait a moment for others, and are written in the background.
    fn change_browser_store(&mut self, edit: store::Edit, cx: &mut Context<Self>) {
        self.browsers.store.change(edit);
        cx.notify();
        if self.browsers.saving.is_some() {
            return;
        }
        let Some(dir) = store::dir() else { return };
        self.browsers.saving = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(store::WAIT).await;
                let edits = this.update(cx, |app, _| {
                    let edits = app.browsers.store.waiting();
                    if edits.is_empty() {
                        app.browsers.saving = None;
                    }
                    edits
                });
                let Ok(edits) = edits else { return };
                if edits.is_empty() {
                    return;
                }
                let count = edits.len();
                let folder = dir.clone();
                let state = cx
                    .background_spawn(async move { store::write(&folder, &edits) })
                    .await;
                let done = this.update(cx, |app, cx| match state {
                    Ok(state) => {
                        app.browsers.store.written(count, state, &dir);
                        true
                    }
                    Err(error) => {
                        // The next change tries again.
                        app.browsers.saving = None;
                        let text = format!("The browser history was not saved. {error:#}");
                        app.message("warn", text, cx);
                        false
                    }
                });
                if !done.unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    fn most_visits(&self) -> usize {
        let most = self.settings.get(MOST_VISITS, "").as_u64();
        most.unwrap_or(200).min(10_000) as usize
    }

    /// Ask which page of the tab this is, and add it to the history.
    fn note_visit(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(page) = self.browser_page(id).filter(|page| page.url != BLANK) else {
            return;
        };
        let Some(place) = page.browser.entry() else {
            return;
        };
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            if let Ok((place, url)) = place.await {
                let _ = this.update(cx, |app, cx| app.add_visit(&id, place, &url, cx));
            }
        })
        .detach();
    }

    fn add_visit(&mut self, id: &str, place: i64, url: &str, cx: &mut Context<Self>) {
        let most = self.most_visits();
        let number = self.browsers.store.number();
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        let same = |url: &str| url::Url::parse(url).ok();
        // The page went on, and more news come about that.
        if page.failure.is_some() || same(&page.url) != same(url) {
            return;
        }
        match &mut page.visit {
            // A script replaced the address, or the page was loaded again.
            Some((at, visit)) if *at == place => visit.url.clone_from(&page.url),
            _ => {
                let visit = store::Visit {
                    id: number,
                    url: page.url.clone(),
                    // Numbers are the time, in microseconds.
                    time: (number / 1000) as i64,
                    explicit: page.typed,
                    ..Default::default()
                };
                page.visit = Some((place, visit));
            }
        }
        page.typed = false;
        if most > 0 {
            self.describe_visit(id, cx);
        }
    }

    /// The title and the icon of a page come later than the page.
    fn describe_visit(&mut self, id: &str, cx: &mut Context<Self>) {
        let most = self.most_visits();
        let Some(ix) = self.browser_index(id) else {
            return;
        };
        let Tab::Browser(page) = &mut self.tabs[ix] else {
            return;
        };
        let Some((_, visit)) = &mut page.visit else {
            return;
        };
        if most == 0 || visit.url != page.url || page.loading.is_some() {
            return;
        }
        let scope = page.shared.key.clone();
        let icon = page.png.as_ref();
        let icon = icon.and_then(|png| self.browsers.store.keep_icon(&scope, png));
        let title = match page.title == host_label(&page.url) {
            true => String::new(),
            false => page.title.clone(),
        };
        let known = self.browsers.store.visits(&scope).iter();
        let known = known.rev().find(|old| old.id == visit.id);
        visit.title = title;
        visit.icon = icon;
        if known == Some(visit) {
            return;
        }
        let edit = store::Edit::Visit {
            scope,
            visit: visit.clone(),
            most,
        };
        self.change_browser_store(edit, cx);
    }

    /// Favorites belong to the folders that are open.
    fn favorites_place(&self) -> String {
        let profile = self.workspace.project.profile().ok();
        let name = profile.as_deref().and_then(Path::file_stem);
        name.map_or_else(|| "none".into(), |name| name.to_string_lossy().into_owned())
    }

    fn is_favorite(&self, url: &str) -> bool {
        let place = self.favorites_place();
        self.browsers.store.is_favorite(&place, url)
    }

    fn set_favorite(&mut self, url: &str, on: bool, cx: &mut Context<Self>) {
        let place = self.favorites_place();
        let url = url.to_owned();
        self.change_browser_store(store::Edit::Favorite { place, url, on }, cx);
    }

    pub(super) fn handle_browser(
        &mut self,
        request: host::BrowserRequest,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.host.is_none() || !self.require_trust(cx) {
            self.reply(request.request_id, false, Value::Null);
            return;
        }
        let question = match &request.action {
            BrowserAction::Open { own: true, .. } | BrowserAction::Attach { own: true, .. } => {
                self.answer_browser(request, true, w, cx);
                return;
            }
            BrowserAction::Open { url, .. } => browser_url(url)
                .ok()
                .map(|url| ("Allow an extension to open this browser tab?", url)),
            BrowserAction::Attach { id, .. } => self.browser_page(id).map(|page| {
                (
                    "Allow an extension to inspect and control this browser tab?",
                    page.url.clone(),
                )
            }),
            BrowserAction::Inspect { id, origin, query } => {
                self.inspect_browser(request.request_id, id, origin, query, cx);
                return;
            }
            _ => {
                self.answer_browser(request, true, w, cx);
                return;
            }
        };
        let Some((question, url)) = question else {
            self.reply(request.request_id, false, Value::Null);
            return;
        };
        // VS Code's own tests answer the question themselves.
        #[cfg(feature = "smoke")]
        if services::smoke_test()
            && !(std::env::var_os("CODE_GPUI_API_TESTS").is_some() && url == BLANK)
        {
            // Never auto-approve a network destination in the smoke harness.
            // The probe can inspect the page it serves to itself.
            let own = matches!(request.action, BrowserAction::Attach { .. })
                && url.starts_with("http://127.0.0.1:");
            let allow =
                std::env::var_os("CODE_GPUI_BROWSER_PROBE").is_some() && (url == BLANK || own);
            self.answer_browser(request, allow, w, cx);
            return;
        }
        let sender = self.host.as_ref().unwrap().sender.clone();
        let detail = if matches!(request.action, BrowserAction::Attach { .. }) {
            let site = page_origin(&url)
                .filter(|origin| origin != "null")
                .unwrap_or_else(|| "a blank page".to_owned());
            match Tools::EXIST {
                true => format!(
                    "{url}\n\nThis session has the developer tools of the tab. It can read and change everything there, run code in the page, see what you type and act in your name on sites where you are signed in. This also holds for the sites that the tab goes to later. The session can open more tabs like this one. It ends when the extension closes it or when you close the tab."
                ),
                false => format!(
                    "{url}\n\nThis session can read the page’s HTML, follow its changes and measure its elements while the tab stays on {site}. Until it closes, it can also read the tab’s title and URL, receive navigation events, reload the tab and bring it to the front."
                ),
            }
        } else {
            url.clone()
        };
        let prompt = w.ask(
            PromptLevel::Warning,
            question,
            Some(&detail),
            &["Cancel", "Allow Once"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let accepted = matches!(prompt.await, Ok(1));
            let _ = this.update_here(cx, |app, w, cx| {
                if !app
                    .host
                    .as_ref()
                    .is_some_and(|h| h.sender.same_channel(&sender))
                {
                    return;
                }
                let current = match &request.action {
                    BrowserAction::Attach { id, .. } => app.browser_page(id).is_some_and(|p| {
                        p.url == url && p.browser.url().is_ok_and(|actual| actual == url)
                    }),
                    _ => true,
                };
                let approved = accepted && current && app.require_trust(cx);
                app.answer_browser(request, approved, w, cx);
            });
        })
        .detach();
    }

    // The page can hang, close or move to another site before it answers.
    fn inspect_browser(
        &self,
        request: u64,
        id: &str,
        origin: &str,
        query: &DomQuery,
        cx: &mut Context<Self>,
    ) {
        #[cfg(feature = "smoke")]
        self.browsers.looks.update(|looks| looks + 1);
        let reply = self
            .browser_page(id)
            .filter(|page| page.approved.contains(origin))
            .and_then(|page| {
                let measures = match query {
                    DomQuery::Measure { quads, .. } if cfg!(not(target_os = "macos")) => {
                        Some(*quads)
                    }
                    _ => None,
                };
                let script = query.script(origin).ok()?;
                page.browser.inspect(script, measures).ok()
            });
        let Some(reply) = reply else {
            self.reply(request, false, Value::Null);
            return;
        };
        let sender = self.host.as_ref().unwrap().sender.clone();
        let executor = cx.background_executor().clone();
        let follows = matches!(query, DomQuery::Changes { .. });
        let mut patience = Duration::from_secs(5);
        if follows {
            patience += PATIENCE;
        }
        cx.spawn(async move |this, cx| {
            if follows && PATIENCE.is_zero() {
                executor.timer(Duration::from_millis(500)).await;
            }
            let reply = reply
                .with_timeout(patience, &executor)
                .await
                .ok()
                .and_then(Result::ok)
                .and_then(|text| dom_reply(&text).ok());
            let _ = this.update(cx, |app, _| {
                let host = app.host.as_ref();
                if host.is_some_and(|h| h.sender.same_channel(&sender)) {
                    app.reply(request, reply.is_some(), reply.unwrap_or_default());
                }
            });
        })
        .detach();
    }

    fn answer_browser(
        &mut self,
        request: host::BrowserRequest,
        approved: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !approved {
            self.reply(request.request_id, false, Value::Null);
            return;
        }
        let result = self.perform_browser_action(request.action, w, cx);
        match result {
            Ok(value) => self.reply(request.request_id, true, value),
            Err(error) => {
                self.reply(request.request_id, false, Value::Null);
                self.message("warn", error.to_string(), cx);
            }
        }
    }
    fn perform_browser_action(
        &mut self,
        action: BrowserAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let closed = || anyhow::anyhow!("Browser tab closed");
        match action {
            BrowserAction::Open {
                url,
                view_column,
                preserve_focus,
                inactive,
                reuse,
                side,
                own,
            } => {
                let known = reuse.and_then(|id| self.browser_index(&id));
                if let Some(ix) = known
                    && let Tab::Browser(page) = &self.tabs[ix]
                {
                    page.browser.navigate(&url)?;
                    self.activate(ix, w, cx);
                    return Ok(Value::Bool(true));
                }
                if side {
                    return self.open_aside(&url, true, w, cx);
                }
                let placement = host::Placement {
                    column: view_column,
                    preserve_focus,
                    background: inactive,
                    preview: Some(false),
                    ..Default::default()
                };
                // Extensions never see the tab of a file.
                return match crate::webview::file_path(&url).filter(|_| own) {
                    Some(path) => self.open_browser_file(&path, placement, w, cx),
                    None => self.open_browser(&url, placement, w, cx),
                };
            }
            BrowserAction::Close { id } => {
                self.close(self.browser_index(&id).ok_or_else(closed)?, w, cx);
                ensure!(self.browser_index(&id).is_none(), "Browser is still open");
            }
            BrowserAction::Attach { id, .. } => {
                let ix = self.browser_index(&id).ok_or_else(closed)?;
                self.wake_browser(&id, w, cx);
                if let Tab::Browser(page) = &mut self.tabs[ix] {
                    page.approved.extend(page_origin(&page.url));
                    page.tools.granted = Tools::EXIST;
                }
                if Tools::EXIST {
                    return Ok("tools".into());
                }
            }
            BrowserAction::Tools { id, line } => self.open_tools(&id, line, cx)?,
            BrowserAction::Inspect { .. } => anyhow::bail!("Unexpected page query"),
            BrowserAction::Reload { id } => self
                .browser_page(&id)
                .ok_or_else(closed)?
                .browser
                .reload(false)?,
            BrowserAction::Focus { id } => {
                self.activate(self.browser_index(&id).ok_or_else(closed)?, w, cx)
            }
        }
        Ok(Value::Bool(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_pages_are_on_this_computer() {
        for page in [
            "http://localhost:3000/a?b=1",
            "https://127.0.0.1/",
            "http://[::1]:80/x",
            "http://0.0.0.0:3000/",
            "http://[::]:3000/",
        ] {
            assert!(local_page(page).is_some(), "{page}");
        }
        for other in [
            "http://example.org/",
            "http://localhost.example.org/",
            "http://10.0.0.1/",
            "http://me:secret@localhost/",
            "file:///C:/a.html",
            "ftp://localhost/",
            "localhost:3000",
        ] {
            assert_eq!(local_page(other), None, "{other}");
        }
    }

    #[test]
    fn typed_addresses_go_to_the_web_or_nowhere() {
        let go = |text: &str| browser_url(&address::complete(text));
        for (text, url) in [
            ("localhost:1234", "http://localhost:1234/"),
            ("[::1]:9999/test", "http://[::1]:9999/test"),
            ("example.org", "http://example.org/"),
            (
                "localhost:8888/my file.php",
                "http://localhost:8888/my%20file.php",
            ),
        ] {
            assert_eq!(go(text).unwrap(), url);
        }
        for text in [
            "file:///a",
            "ftp://example.org",
            "https://a@b",
            "javascript:alert(1)",
            "vscode-resource://host/local",
            "data:text/html,hi",
        ] {
            assert!(go(text).is_err(), "{text}");
        }
    }

    #[test]
    fn tabs_have_short_names() {
        assert_eq!(host_label("http://127.0.0.1:80/a?b"), "127.0.0.1");
        assert_eq!(host_label("file:///c:/work/my%20page.html"), "my page.html");
        assert_eq!(host_label(BLANK), "Browser");
        assert_eq!(shortened("Short"), "Short");
        let long = "ä".repeat(31);
        assert_eq!(shortened(&long), format!("{}…", "ä".repeat(30)));
        assert_eq!(plain_url("http://a/b?c#d"), "http://a/b");
    }

    #[test]
    fn icons_have_the_size_of_icons() {
        let png = |width: u32, height: u32| {
            let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
            bytes.extend(width.to_be_bytes());
            bytes.extend(height.to_be_bytes());
            bytes
        };
        assert!(fits_a_tab(&png(32, 32)));
        assert!(!fits_a_tab(&png(32, 100_000)));
        assert!(!fits_a_tab(&png(0, 32)));
        assert!(!fits_a_tab(b"GIF89a") && !fits_a_tab(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn some_files_are_pages() {
        for name in ["a.html", "A.HTM", "b.mht", "b.MHTML"] {
            assert!(is_page_file(Path::new(name)), "{name}");
        }
        for name in ["a.xhtml", "html", "a.html.txt", "a.svg"] {
            assert!(!is_page_file(Path::new(name)), "{name}");
        }
    }
}
