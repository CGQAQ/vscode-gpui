//! The settings of folders that aren't on a disk here, and those that the user
//! has on another computer. The newest files stay here, so that every part of
//! the app can read them at once.
use super::*;
use disk::kept;
use std::{collections::BTreeSet, sync::Mutex};

pub(in crate::workbench) const PAGE: &str = "workbench.action.openRemoteSettings";
pub(in crate::workbench) const FILE: &str = "workbench.action.openRemoteSettingsFile";

/// The title of a command together with the name of a computer. The list of
/// commands wants texts that stay, and there are only a few of these.
fn lasting(text: String) -> &'static str {
    static ALL: Mutex<BTreeSet<&str>> = Mutex::new(BTreeSet::new());
    let mut all = ALL.lock().unwrap_or_else(|lock| lock.into_inner());
    all.get(text.as_str()).copied().unwrap_or_else(|| {
        let text: &'static str = text.leak();
        all.insert(text);
        text
    })
}

/// As much as a file with settings may have.
pub(super) const MOST: u64 = 2 * 1024 * 1024;
const EMPTY: &[u8] = b"{\n}\n";

impl Workbench {
    /// The settings of the user on the computer that has the folder. The server
    /// says with the first connection where they are.
    pub(in crate::workbench) fn settings_of_computer(&self) -> Option<&PathBuf> {
        self.distant.machine.as_ref()
    }

    /// Where a new value for a setting of the user belongs, if that isn't
    /// here. Code - OSS chooses the same way.
    pub(in crate::workbench) fn wants_there(&self, keys: &[&str]) -> Option<PathBuf> {
        let own = self.settings.there.as_ref()?;
        let has = keys
            .iter()
            .try_fold(own, |all, key| all.get(*key))
            .is_some();
        let scope = crate::workbench::settings::registered::scope(keys.last()?);
        let wants = has || scope.is_some_and(|scope| self.settings.is_there(scope));
        self.distant.machine.clone().filter(|_| wants)
    }

    /// Some commands say which computer they are about.
    pub(in crate::workbench) fn title_there(
        &self,
        id: &str,
        title: &'static str,
    ) -> Option<&'static str> {
        let place = remote::place(self.authority().unwrap_or_default());
        let text = match id {
            PAGE | FILE => format!("{} ({place})", say(title)),
            installs::sides::THERE => {
                let text = format!("Remote: Install Local Extensions in '{place}'...");
                translated(text).to_string()
            }
            _ => return None,
        };
        Some(lasting(text))
    }

    fn has_folders_there(&self) -> bool {
        let mut folders = self.workspace.project.folders.iter();
        folders.any(|folder| remote::is(&folder.path))
    }

    /// All of these files that aren't here.
    pub(super) fn settings_there(&self) -> Vec<PathBuf> {
        let folders = self.workspace.project.folders.iter();
        let there = folders.filter(|folder| remote::is(&folder.path));
        there
            .map(|folder| folder.path.join(".vscode").join("settings.json"))
            .chain(self.distant.machine.clone())
            .chain(self.workspace_file_there().cloned())
            .collect()
    }

    /// Bring the settings here. The window follows them as soon as something
    /// is new.
    pub(in crate::workbench) fn load_settings(&self, cx: &mut Context<Self>) {
        for path in self.settings_there() {
            Self::load_settings_of(path, cx);
        }
    }

    fn load_settings_of(path: PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            kept::keep(disk::load(path, MOST).await);
            let _ = this.update(cx, |app, cx| app.follow_settings(cx));
        })
        .detach();
    }

    pub(super) fn settings_touched(&self, by: impl Fn(&Path) -> bool, cx: &mut Context<Self>) {
        for path in self.settings_there().into_iter().filter(|path| by(path)) {
            Self::load_settings_of(path, cx);
        }
    }

    /// Nobody waits for the news about a file that was saved here.
    pub(in crate::workbench) fn saved_settings(&self, path: &Path, cx: &mut Context<Self>) {
        self.settings_touched(|own| own == path, cx);
    }

    fn settings_seen(&self) -> Vec<(PathBuf, u64)> {
        let version = |path: PathBuf| {
            let version = kept::version(&path);
            (path, version)
        };
        self.settings_there().into_iter().map(version).collect()
    }

    /// Another window can have changed them too.
    pub(super) fn follow_settings(&mut self, cx: &mut Context<Self>) {
        let seen = self.settings_seen();
        if self.distant.settings != seen {
            self.distant.settings = seen;
            self.folder_changes.stale |= self.workspace_file_there().is_some();
            self.reload_settings(cx);
        }
    }

    /// Changed files are written after everybody has the new settings.
    pub(in crate::workbench) fn send_settings(&mut self, cx: &mut Context<Self>) {
        let changed = self.settings_there().into_iter();
        let changed: Vec<_> = changed.filter(|path| kept::is_changed(path)).collect();
        if changed.is_empty() {
            return;
        }
        self.distant.settings = self.settings_seen();
        for path in changed {
            if !self.distant.sends.insert(path.clone()) {
                continue;
            }
            cx.spawn(async move |this, cx| {
                let written = kept::write(&path).await;
                let _ = this.update(cx, |app, cx| {
                    app.distant.sends.remove(&path);
                    if let Err(error) = written {
                        let text = match Some(&path) {
                            file if file == app.distant.machine.as_ref() => {
                                "Could not save the settings of the other computer."
                            }
                            file if file == app.workspace_file_there() => {
                                "Could not save the workspace file."
                            }
                            _ => "Could not save the settings of this folder.",
                        };
                        let text = format!("{} {error:#}", say(text));
                        app.message("error", text, cx);
                        Self::load_settings_of(path, cx);
                        app.follow_settings(cx);
                    }
                });
            })
            .detach();
        }
    }

    /// Whether settings of the folder can be changed now. If not, a message
    /// says why.
    pub(in crate::workbench) fn may_change_folder_settings(
        &mut self,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.has_folders_there() {
            true => self.is_trusted_there(cx),
            false => self.require_trust(cx),
        }
    }

    /// The same for what runs on the computer that has the folder.
    pub(in crate::workbench) fn require_trust_there(&mut self, cx: &mut Context<Self>) -> bool {
        if self.authority().is_none() {
            return self.require_trust(cx);
        }
        self.is_trusted_there(cx)
    }

    /// The same for what belongs to the folder, wherever that is.
    pub(in crate::workbench) fn require_trust_in_folder(&mut self, cx: &mut Context<Self>) -> bool {
        match self.is_off_disk() {
            true => self.is_trusted_there(cx),
            false => self.require_trust(cx),
        }
    }

    fn is_trusted_there(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.is_trusted() {
            let text = "Restricted Mode. Use Manage Workspace Trust to enable this action.";
            self.message("info", text, cx);
        }
        self.is_trusted()
    }

    pub(in crate::workbench) fn open_settings_there(
        &mut self,
        path: &Path,
        placement: crate::host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_or_make_there(path, EMPTY, placement, w, cx);
    }

    /// Open the file over there, or a new one.
    pub(in crate::workbench) fn open_or_make_there(
        &mut self,
        path: &Path,
        fresh: &[u8],
        placement: crate::host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (path, fresh) = (path.to_owned(), fresh.to_vec());
        cx.spawn_in(w, async move |this, cx| {
            let made = match disk::load(path.clone(), 0).await.is_gone() {
                true => (disk::there::save(&path, &fresh, None, b"", Default::default()).await)
                    .map(drop),
                false => Ok(()),
            };
            let _ = this.update_here(cx, |app, w, cx| match made {
                Ok(()) => {
                    app.open_text(&path, placement, w, cx);
                }
                Err(error) => {
                    let text = format!("Could not open {}. {error:#}", name(&path));
                    app.message("error", text, cx);
                }
            });
        })
        .detach();
    }
}
