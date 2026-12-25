//! The commands of browser tabs, when they can run, and their keys.
use super::*;

pub(in crate::workbench) const OPEN: &str = "workbench.action.browser.open";
pub(in crate::workbench) const OPEN_FILE: &str = "workbench.action.browser.openFile";
pub(in crate::workbench) const OPEN_OR_LIST: &str = "workbench.action.browser.openOrList";
pub(in crate::workbench) const NEW: &str = "workbench.action.browser.newTab";
pub(in crate::workbench) const LIST: &str = "workbench.action.browser.quickOpen";
pub(in crate::workbench) const ADDRESS: &str = "workbench.action.browser.focusUrlInput";
pub(in crate::workbench) const BACK: &str = "workbench.action.browser.goBack";
pub(in crate::workbench) const FORWARD: &str = "workbench.action.browser.goForward";
pub(in crate::workbench) const RELOAD: &str = "workbench.action.browser.reload";
pub(in crate::workbench) const HARD_RELOAD: &str = "workbench.action.browser.hardReload";
/// VS Code has no command for this.
pub(in crate::workbench) const STOP: &str = "workbench.action.browser.stop";
pub(in crate::workbench) const FAVORITE: &str = "workbench.action.browser.toggleFavorite";
pub(in crate::workbench) const HISTORY: &str = "workbench.action.browser.showHistory";
pub(in crate::workbench) const OUTSIDE: &str = "workbench.action.browser.openExternal";
pub(in crate::workbench) const SETTINGS: &str = "workbench.action.browser.openSettings";
pub(in crate::workbench) const DUPLICATE: &str = "workbench.action.browser.duplicateTab";
pub(in crate::workbench) const CLOSE_ALL: &str = "workbench.action.browser.closeAll";
pub(in crate::workbench) const CLOSE_GROUP: &str = "workbench.action.browser.closeAllInGroup";
pub(in crate::workbench) const ZOOM_IN: &str = "workbench.action.browser.zoomIn";
pub(in crate::workbench) const ZOOM_OUT: &str = "workbench.action.browser.zoomOut";
pub(in crate::workbench) const ZOOM_RESET: &str = "workbench.action.browser.resetZoom";
pub(in crate::workbench) const FIND: &str = "workbench.action.browser.showFind";
pub(in crate::workbench) const FIND_CLOSE: &str = "workbench.action.browser.hideFind";
pub(in crate::workbench) const FIND_NEXT: &str = "workbench.action.browser.findNext";
pub(in crate::workbench) const FIND_PREVIOUS: &str = "workbench.action.browser.findPrevious";
pub(in crate::workbench) const TOOLS: &str = "workbench.action.browser.toggleDevTools";
pub(in crate::workbench) const RIGHTS: &str = "workbench.action.browser.managePermissions";
pub(in crate::workbench) const CLEAR_GLOBAL: &str = "workbench.action.browser.clearGlobalStorage";
pub(in crate::workbench) const CLEAR_WORKSPACE: &str =
    "workbench.action.browser.clearWorkspaceStorage";
pub(in crate::workbench) const CLEAR_PRIVATE: &str =
    "workbench.action.browser.clearEphemeralStorage";
pub(in crate::workbench) const DEVICE: &str = "workbench.action.browser.toggleDeviceEmulation";
pub(in crate::workbench) const MOBILE: &str = "workbench.action.browser.toggleMobileEmulation";
pub(in crate::workbench) const PRESET: &str = "workbench.action.browser.pickDevicePreset";
pub(in crate::workbench) const USER_AGENT: &str = "workbench.action.browser.setUserAgent";
pub(in crate::workbench) const DEVICE_RESET: &str = "workbench.action.browser.resetEmulation";
/// Only the menu of the bar has this.
pub(in crate::workbench) const FOLLOW: &str = "workbench.browser.toggleAutoReload";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(
        id,
        OPEN | OPEN_FILE
            | OPEN_OR_LIST
            | NEW
            | LIST
            | ADDRESS
            | BACK
            | FORWARD
            | RELOAD
            | HARD_RELOAD
            | STOP
            | FAVORITE
            | HISTORY
            | OUTSIDE
            | SETTINGS
            | DUPLICATE
            | CLOSE_ALL
            | CLOSE_GROUP
            | ZOOM_IN
            | ZOOM_OUT
            | ZOOM_RESET
            | FIND
            | FIND_CLOSE
            | FIND_NEXT
            | FIND_PREVIOUS
            | TOOLS
            | RIGHTS
            | CLEAR_GLOBAL
            | CLEAR_WORKSPACE
            | CLEAR_PRIVATE
            | DEVICE
            | MOBILE
            | PRESET
            | USER_AGENT
            | DEVICE_RESET
            | FOLLOW
    ) || devices::handles(id)
}

/// Whether the pages of this system can do this. The rest needs WebView2.
pub(super) fn offers(id: &str) -> bool {
    let windows = matches!(
        id,
        TOOLS | RIGHTS | DEVICE | MOBILE | PRESET | USER_AGENT | DEVICE_RESET | OPEN_FILE | FOLLOW
    ) || devices::handles(id);
    HERE && (cfg!(windows) || !windows)
}

/// Keys of a page: those in the list of commands, and some more.
pub fn keys(
    os: gpui::OperatingSystem,
    commands: &[(&'static str, &str)],
) -> Vec<(&'static str, String, &'static str)> {
    const PAGE: &str = "IntegratedBrowser";
    const ALL: &str = "IntegratedBrowser || (IntegratedBrowser > Input)";
    const FOUND: &str = "BrowserFound || (BrowserFound > Input)";
    const FINDER: &str = "BrowserFind > Input";
    let is_mac = os == gpui::OperatingSystem::Mac;
    let more: &[_] = match is_mac {
        true => &[
            // These move the cursor in the address.
            (BACK, "cmd-left", PAGE),
            (FORWARD, "cmd-right", PAGE),
            (HISTORY, "cmd-y", ALL),
            (FIND_NEXT, "cmd-g", FOUND),
            (FIND_PREVIOUS, "cmd-shift-g", FOUND),
        ],
        false => &[
            (RELOAD, "f5", ALL),
            (HARD_RELOAD, "ctrl-f5", ALL),
            (HISTORY, "ctrl-h", ALL),
            (FIND_NEXT, "f3", FOUND),
            (FIND_PREVIOUS, "shift-f3", FOUND),
        ],
    };
    let both = [
        (ZOOM_IN, "cmd-shift-=", ALL),
        (BACK, "back", ALL),
        (FORWARD, "forward", ALL),
        (FIND_NEXT, "enter", FINDER),
        (FIND_PREVIOUS, "shift-enter", FINDER),
        (FIND_CLOSE, "escape", "BrowserFound"),
        (FIND_CLOSE, "escape", FINDER),
    ];
    // VS Code has no such key on Linux.
    let smaller = (os != gpui::OperatingSystem::Linux).then_some((ZOOM_OUT, "cmd-shift--", ALL));
    let listed = (commands.iter())
        .filter(|(id, key)| id.starts_with("workbench.action.browser.") && !key.is_empty());
    let listed = listed.map(|&(id, key)| (id, key, ALL));
    let keys = listed
        .chain(more.iter().copied())
        .chain(both)
        .chain(smaller);
    keys.map(|(id, key, context)| {
        let key = match is_mac {
            true => key.to_owned(),
            false => key.replace("cmd-", "ctrl-"),
        };
        (id, key, context)
    })
    .collect()
}

/// This key works everywhere.
pub fn open_key(os: gpui::OperatingSystem) -> Option<(&'static str, &'static str)> {
    HERE.then_some(match os {
        gpui::OperatingSystem::Mac => (OPEN_OR_LIST, "cmd-alt-/"),
        _ => (OPEN_OR_LIST, "ctrl-alt-/"),
    })
}

impl Workbench {
    pub(super) fn shown_browser(&self) -> Option<&Page> {
        match self.tabs.get(self.active)? {
            Tab::Browser(page) => Some(page),
            _ => None,
        }
    }

    pub(in crate::workbench) fn has_browsers(&self) -> bool {
        self.tabs.iter().any(|tab| matches!(tab, Tab::Browser(_)))
    }

    /// The file in the editor, if a browser can show it.
    pub(in crate::workbench) fn shown_page_file(&self) -> Option<PathBuf> {
        let path = self.tabs.get(self.active)?.path()?;
        opens_file(path).then(|| path.to_owned())
    }

    /// Run a command for a tab that may not be the active one.
    pub(super) fn browser_action(
        &mut self,
        id: &str,
        command: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.browser_index(id) else {
            return;
        };
        if ix != self.active {
            self.activate(ix, w, cx);
        }
        self.browser_command(command, w, cx);
    }

    pub(in crate::workbench) fn browser_available(&self, command: &str) -> bool {
        let page = self.shown_browser();
        match command {
            _ if !offers(command) => false,
            OPEN | LIST => true,
            OPEN_FILE => self.shown_page_file().is_some(),
            CLOSE_ALL => self.has_browsers(),
            BACK => page.is_some_and(|page| page.ways.0 || page.failure.is_some()),
            FORWARD => page.is_some_and(|page| page.ways.1),
            STOP => page.is_some_and(|page| page.loading.is_some()),
            FAVORITE | OUTSIDE | RIGHTS => page.is_some_and(|page| page.url != BLANK),
            ZOOM_IN | ZOOM_OUT | ZOOM_RESET | FIND | TOOLS => {
                page.is_some_and(|page| page.url != BLANK && page.failure.is_none())
            }
            CLEAR_GLOBAL | CLEAR_WORKSPACE => true,
            DEVICE_RESET => page.is_some_and(|page| page.emulated.is_some()),
            CLEAR_PRIVATE => page.is_some_and(|page| page.shared.kind == storage::Kind::Ephemeral),
            // The palette of VS Code leaves them out too.
            OPEN_OR_LIST | SETTINGS | DUPLICATE | FIND_CLOSE | FIND_NEXT | FIND_PREVIOUS => false,
            _ => page.is_some(),
        }
    }

    /// What `when` clauses ask about the browser.
    pub(in crate::workbench) fn browser_facts(
        &self,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let page = self.shown_browser();
        let has_url = page.is_some_and(|page| page.url != BLANK);
        let favorite = page.is_some_and(|page| self.is_favorite(&page.url));
        [
            ("browserEditorOpen", self.has_browsers()),
            ("browserFocused", page.is_some()),
            ("browserHasUrl", has_url),
            (
                "browserHasError",
                page.is_some_and(|page| page.failure.is_some()),
            ),
            ("browserCanGoBack", page.is_some_and(|page| page.ways.0)),
            ("browserCanGoForward", page.is_some_and(|page| page.ways.1)),
            ("browserUrlIsFavorited", favorite),
            (
                "browserCanZoomIn",
                page.is_none_or(|page| page.next_zoom(true).is_some()),
            ),
            (
                "browserCanZoomOut",
                page.is_none_or(|page| page.next_zoom(false).is_some()),
            ),
        ]
        .into_iter()
        .chain(self.device_facts())
    }

    /// The kind of storage that the browser tab in the editor has.
    pub(in crate::workbench) fn browser_storage(&self) -> &'static str {
        self.shown_browser()
            .map_or("", |page| page.shared.kind.name())
    }

    /// Open a browser tab where the settings want it, or in any case to the
    /// side. A side and a window that belong to browser tabs are locked, so
    /// other editors open elsewhere.
    pub(super) fn open_placed(
        &mut self,
        beside: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
        open: impl FnOnce(&mut Self, host::Placement, &mut Window, &mut Context<Self>) -> Result<Value>,
    ) -> Result<Value> {
        let place = self.settings.get(PLACE, "");
        let window = !beside && place == "window";
        let aside = beside || place == "sideGroup";
        let mut made = None;
        let column = (aside || window).then(|| match self.browser_group(window) {
            Some(group) => group as i32,
            None if window => {
                let look = self.look_near(w, false, cx);
                let group = self.add_window(look, w, cx);
                made = Some(self.groups.window_of(group));
                group as i32
            }
            None => -2,
        });
        let placement = host::Placement {
            column,
            preview: Some(false),
            ..Default::default()
        };
        let opened = open(self, placement, w, cx);
        if opened.is_ok() && column.is_some() {
            // The tab that just came shows, whichever window has it.
            let group = self.groups.group_of(self.active);
            let is_page = matches!(self.tabs.get(self.active), Some(Tab::Browser(_)));
            if let Some(group) = group.filter(|_| is_page) {
                self.groups.set_locked(group, true);
            }
        } else if let Some(window) = made {
            self.leave_window(window, true, w, cx);
        }
        opened
    }

    /// A locked group that has browser tabs stays theirs. It is in the main
    /// window or in another one.
    fn browser_group(&self, elsewhere: bool) -> Option<usize> {
        let holds = |group: usize| {
            let tabs = self.groups.indices(group);
            tabs.is_empty()
                || tabs
                    .iter()
                    .any(|ix| matches!(self.tabs[*ix], Tab::Browser(_)))
        };
        let mut locked = self.groups.locked_groups().into_iter();
        locked.find(|&group| {
            (self.groups.window_of(group) != groups::MAIN) == elsewhere && holds(group)
        })
    }

    /// Open a page where the settings want it, or in any case to the side.
    pub(super) fn open_aside(
        &mut self,
        url: &str,
        beside: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        self.open_placed(beside, w, cx, |app, place, w, cx| {
            app.open_browser(url, place, w, cx)
        })
    }

    fn new_browser_tab(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        self.open_aside(BLANK, false, w, cx)?;
        if let Some(page) = self.shown_browser() {
            page.focus_address(w, cx);
        }
        Ok(())
    }

    /// The same in one group, whatever the settings say.
    pub(in crate::workbench) fn new_browser_in(
        &mut self,
        place: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.open_browser(BLANK, place, w, cx)?;
        if let Some(page) = self.shown_browser() {
            page.focus_address(w, cx);
        }
        Ok(())
    }

    /// Show a file of the workspace the way a browser does.
    pub(super) fn open_page_file(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let opened = self.open_placed(false, w, cx, |app, place, w, cx| {
            app.open_browser_file(path, place, w, cx)
        });
        if let Err(error) = opened {
            self.message("warn", format!("{error:#}"), cx);
        }
    }

    fn close_browsers(&mut self, group: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        for ix in (0..self.tabs.len()).rev() {
            let inside = group.is_none() || self.groups.group_of(ix) == group;
            if inside && matches!(self.tabs[ix], Tab::Browser(_)) {
                self.close(ix, w, cx);
            }
        }
    }

    fn duplicate_browser(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let Some(page) = self.shown_browser() else {
            return Ok(());
        };
        let (url, file) = (page.url.clone(), page.file.clone());
        let shared = Some(page.shared.clone());
        let source = self.active;
        let group = self.groups.group_of(source);
        let slot = group.and_then(|group| {
            let tabs = self.groups.indices(group);
            tabs.iter().position(|ix| *ix == source)
        });
        let placement = host::Placement {
            column: group.map(|group| group as i32),
            preview: Some(false),
            ..Default::default()
        };
        match file {
            Some(path) => self.open_browser_file(&path, placement, w, cx)?,
            None => self.open_browser_with(&url, shared, placement, w, cx)?,
        };
        if let (Some(group), Some(slot)) = (group, slot) {
            self.groups.insert_at(self.active, group, slot + 1);
        }
        Ok(())
    }

    pub(super) fn reload_browser(&mut self, hard: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.shown_browser() else {
            return;
        };
        if page.browser.sleeps() {
            let id = page.id.clone();
            self.wake_browser(&id, w, cx);
            return self.focus_editor(w, cx);
        }
        let result = match &page.failure {
            // The page before is still in the view.
            Some(failure) if failure.kept => page.browser.navigate(&failure.url),
            _ => page.browser.reload(hard),
        };
        if let Err(error) = result {
            self.message("error", error.to_string(), cx);
        }
        self.focus_editor(w, cx);
    }

    /// Leave a page that did not load.
    fn browser_back(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let Some(Tab::Browser(page)) = self.tabs.get_mut(self.active) else {
            return Ok(());
        };
        if page.failure.as_ref().is_some_and(|failure| failure.kept) {
            page.uncover();
            page.refresh(None, true, w, cx);
            cx.notify();
            return Ok(());
        }
        page.browser.history(true)
    }

    pub(in crate::workbench) fn browser_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = self.try_browser_command(id, w, cx) {
            self.message("error", error.to_string(), cx);
        }
    }

    fn try_browser_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        match id {
            OPEN | NEW => self.new_browser_tab(w, cx)?,
            OPEN_OR_LIST if !self.has_browsers() => self.new_browser_tab(w, cx)?,
            OPEN_OR_LIST | LIST => self.list_browsers(w, cx),
            OPEN_FILE => {
                // The file can be chosen in Explorer.
                let files = self.chosen_files(w).into_iter();
                for path in files.filter(|path| opens_file(path)) {
                    self.open_page_file(&path, w, cx);
                }
            }
            CLOSE_ALL => self.close_browsers(None, w, cx),
            CLOSE_GROUP => self.close_browsers(self.groups.group_of(self.active), w, cx),
            SETTINGS => self.show_settings(Some("@id:workbench.browser.*"), w, cx),
            CLEAR_GLOBAL => self.clear_storage(storage::Kind::Global, w, cx),
            CLEAR_WORKSPACE => self.clear_storage(storage::Kind::Workspace, w, cx),
            CLEAR_PRIVATE => self.clear_storage(storage::Kind::Ephemeral, w, cx),
            _ if self.device_command(id, w, cx) => return Ok(()),
            _ => {}
        }
        let Some(page) = self.shown_browser() else {
            return Ok(());
        };
        match id {
            DUPLICATE => self.duplicate_browser(w, cx)?,
            BACK => self.browser_back(w, cx)?,
            FORWARD => page.browser.history(false)?,
            RELOAD => self.reload_browser(false, w, cx),
            HARD_RELOAD => self.reload_browser(true, w, cx),
            STOP => page.browser.stop()?,
            ADDRESS => page.focus_address(w, cx),
            FAVORITE if page.url != BLANK => {
                let url = page.url.clone();
                let on = !self.is_favorite(&url);
                self.set_favorite(&url, on, cx);
            }
            HISTORY => self.list_history(w, cx),
            RIGHTS => self.list_rights(w, cx),
            FIND => self.show_page_finder(w, cx),
            FIND_CLOSE => self.hide_page_finder(w, cx),
            FIND_NEXT | FIND_PREVIOUS => self.step_page_finder(id == FIND_PREVIOUS, w, cx),
            ZOOM_IN | ZOOM_OUT | ZOOM_RESET if page.url != BLANK && page.failure.is_none() => {
                let page = page.id.clone();
                let larger = (id != ZOOM_RESET).then_some(id == ZOOM_IN);
                self.zoom_page(&page, larger, w, cx);
            }
            TOOLS if page.url != BLANK && page.failure.is_none() => page.browser.show_devtools()?,
            FOLLOW => {
                let page = page.id.clone();
                self.toggle_refresh(&page, cx);
            }
            OUTSIDE if page.url != BLANK => {
                let url = page.url.clone();
                self.visit(&url, sites::From::Elsewhere, w, cx).detach();
            }
            _ => {}
        }
        Ok(())
    }
}
