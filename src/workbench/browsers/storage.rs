//! Where browser tabs keep what sites store: cookies, files and databases.
//! The history, the permissions and accepted certificates belong to it.
use super::*;
use crate::webview::Storage;
use serde::{Deserialize, Serialize};

pub(super) const STORAGE: &str = "workbench.browser.dataStorage";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    /// All folders share it.
    Global,
    Workspace,
    /// It goes away with its last tab.
    Ephemeral,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Workspace => "workspace",
            Self::Ephemeral => "ephemeral",
        }
    }
}

fn choose(setting: Option<&str>, trusted: bool, has_folder: bool) -> Kind {
    match setting {
        _ if !trusted => Kind::Ephemeral,
        Some("ephemeral") => Kind::Ephemeral,
        Some("workspace") if has_folder => Kind::Workspace,
        Some("workspace") => Kind::Ephemeral,
        _ => Kind::Global,
    }
}

/// What tabs with the same storage have together.
pub(super) struct Shared {
    pub kind: Kind,
    /// Names it in the store.
    pub key: String,
    pub place: Storage,
    pub trust: Rc<Trust>,
}

impl Workbench {
    /// The key of the folder or workspace that is open.
    fn storage_key(&self) -> Option<String> {
        let file = self.workspace.project.profile().ok()?;
        Some(file.file_stem()?.to_string_lossy().into_owned())
    }

    /// The storage of new tabs.
    pub(super) fn new_storage(&mut self, cx: &App) -> Result<Rc<Shared>> {
        let setting = self.settings.get(STORAGE, "");
        let has_folder = !self.workspace.project.is_empty() && self.storage_key().is_some();
        let kind = choose(setting.as_str(), self.is_trusted(), has_folder);
        self.storage_of(kind, cx)
    }

    /// The storage of a tab that comes back. What private tabs stored is gone,
    /// but those that shared it share the new one.
    pub(super) fn storage_again(
        &mut self,
        kind: Kind,
        private: Option<String>,
        cx: &App,
    ) -> Result<Rc<Shared>> {
        let has_folder = !self.workspace.project.is_empty() && self.storage_key().is_some();
        let kind = choose(Some(kind.name()), self.is_trusted(), has_folder);
        let Some(key) = private.filter(|_| kind == Kind::Ephemeral) else {
            return self.storage_of(kind, cx);
        };
        let open = self.tabs.iter().find_map(|tab| match tab {
            Tab::Browser(page) if page.shared.key == key => Some(page.shared.clone()),
            _ => None,
        });
        let renewed = self.browsers.renewed.get(&key);
        if let Some(shared) = open.or_else(|| renewed?.upgrade()) {
            return Ok(shared);
        }
        let shared = self.storage_of(kind, cx)?;
        (self.browsers.renewed).retain(|_, shared| shared.strong_count() > 0);
        self.browsers.renewed.insert(key, Rc::downgrade(&shared));
        Ok(shared)
    }

    fn storage_of(&mut self, kind: Kind, cx: &App) -> Result<Rc<Shared>> {
        let folder = |name: &str| -> Result<Storage> {
            let dir = store::dir().context("Code GPUI has no folder for its data")?;
            Ok(Storage::folder(dir.join("browser").join(name)))
        };
        let (key, place) = match kind {
            Kind::Global => (store::GLOBAL.to_owned(), None),
            Kind::Workspace => {
                let key = self.storage_key().context("No folder is open")?;
                (format!("workspace:{key}"), Some(format!("workspace-{key}")))
            }
            Kind::Ephemeral => {
                let key = format!("{}{}", store::PRIVATE, self.browsers.store.number());
                return Ok(Rc::new(Shared {
                    kind,
                    key,
                    place: Storage::private(cx)?,
                    trust: Rc::default(),
                }));
            }
        };
        if let Some(shared) = self.browsers.storages.get(&key) {
            return Ok(shared.clone());
        }
        let shared = Rc::new(Shared {
            kind,
            place: folder(place.as_deref().unwrap_or(store::GLOBAL))?,
            trust: Rc::default(),
            key: key.clone(),
        });
        self.browsers.storages.insert(key, shared.clone());
        Ok(shared)
    }

    /// Accept what the user accepted before, here or in another window.
    pub(super) fn renew_trust(&self, shared: &Shared) {
        let accepted = self.browsers.store.accepted(&shared.key).iter();
        let accepted = accepted.map(|item| (item.certificate.clone(), item.until));
        shared.trust.renew(accepted);
    }

    /// Private storages go away with their tabs.
    pub(super) fn forget_private(&mut self) {
        let open = self.tabs.iter().filter_map(|tab| match tab {
            Tab::Browser(page) => Some(page.shared.key.clone()),
            _ => None,
        });
        let open = open.collect();
        self.browsers.store.keep_private(&open);
    }

    /// Forget what sites stored, the history and all decisions about sites.
    pub(super) fn clear_storage(&mut self, kind: Kind, w: &mut Window, cx: &mut Context<Self>) {
        let shared = match kind {
            Kind::Ephemeral => match self.tabs.get(self.active) {
                Some(Tab::Browser(page)) if page.shared.kind == kind => page.shared.clone(),
                _ => return,
            },
            Kind::Workspace if self.storage_key().is_none() => {
                return self.message("info", "No folder is open.", cx);
            }
            _ => match self.storage_of(kind, cx) {
                Ok(shared) => shared,
                Err(error) => return self.message("error", format!("{error:#}"), cx),
            },
        };
        shared.trust.renew(std::iter::empty());
        for tab in &mut self.tabs {
            if let Tab::Browser(page) = tab
                && Rc::ptr_eq(&page.shared, &shared)
            {
                page.visit = None;
                page.browser.forget_certificates();
            }
        }
        let scope = shared.key.clone();
        self.change_browser_store(store::Edit::Wipe { scope }, cx);
        let open = self.tabs.iter().find_map(|tab| match tab {
            Tab::Browser(page) if Rc::ptr_eq(&page.shared, &shared) => page.browser.clear(cx),
            _ => None,
        });
        let cleared = match open {
            Some(cleared) => cleared,
            None => match Browser::clear_storage(&shared.place, w, cx) {
                Ok(cleared) => cleared,
                Err(error) => return self.message("error", format!("{error:#}"), cx),
            },
        };
        self.browsers.clearing = Some(cx.spawn(async move |this, cx| {
            let done = cleared.await;
            let _ = this.update(cx, |app, cx| {
                app.browsers.clearing = None;
                if let Err(error) = done {
                    let text = format!("The storage of the browser was not cleared. {error:#}");
                    app.message("error", text, cx);
                }
                cx.notify();
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_that_are_not_trusted_leave_nothing() {
        for setting in [None, Some("default"), Some("global"), Some("workspace")] {
            assert_eq!(choose(setting, false, true), Kind::Ephemeral);
        }
        assert_eq!(choose(None, true, false), Kind::Global);
        assert_eq!(choose(Some("default"), true, true), Kind::Global);
        assert_eq!(choose(Some("workspace"), true, true), Kind::Workspace);
        assert_eq!(choose(Some("workspace"), true, false), Kind::Ephemeral);
        assert_eq!(choose(Some("ephemeral"), true, true), Kind::Ephemeral);
    }
}
