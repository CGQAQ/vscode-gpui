//! The settings of a folder on another computer. The newest file stays here,
//! so that every part of the app can read it at once.
use super::*;
use disk::kept;

/// As much as a file with settings may have.
const MOST: u64 = 2 * 1024 * 1024;
const EMPTY: &[u8] = b"{\n}\n";

impl Workbench {
    pub(super) fn settings_there(&self) -> Option<PathBuf> {
        let project = &self.workspace.project;
        let folder = project.folders.first().filter(|_| !project.multi())?;
        remote::is(&folder.path).then(|| folder.path.join(".vscode").join("settings.json"))
    }

    /// Bring the settings here. The window follows them as soon as something
    /// is new.
    pub(super) fn load_settings(&self, cx: &mut Context<Self>) {
        let Some(path) = self.settings_there() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            kept::keep(disk::load(path, MOST).await);
            let _ = this.update(cx, |app, cx| app.follow_settings(cx));
        })
        .detach();
    }

    /// Nobody waits for the news about a file that was saved here.
    pub(in crate::workbench) fn saved_settings(&self, path: &Path, cx: &mut Context<Self>) {
        if self.settings_there().as_deref() == Some(path) {
            self.load_settings(cx);
        }
    }

    /// Another window can have changed them too.
    pub(super) fn follow_settings(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.settings_there() else {
            return;
        };
        let version = kept::version(&path);
        if std::mem::replace(&mut self.distant.settings, version) != version && self.is_trusted() {
            self.reload_settings(cx);
        }
    }

    /// A changed file is written after everybody has the new settings.
    pub(in crate::workbench) fn send_settings(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.settings_there().filter(|path| kept::is_changed(path)) else {
            return;
        };
        self.distant.settings = kept::version(&path);
        if self.distant.sends {
            return;
        }
        self.distant.sends = true;
        cx.spawn(async move |this, cx| {
            let written = kept::write(&path).await;
            let _ = this.update(cx, |app, cx| {
                app.distant.sends = false;
                if let Err(error) = written {
                    let text = format!("Could not save the settings of this folder. {error:#}");
                    app.message("error", text, cx);
                    app.load_settings(cx);
                    app.follow_settings(cx);
                }
            });
        })
        .detach();
    }

    /// Whether settings of the folder can be changed now. If not, a message
    /// says why.
    pub(in crate::workbench) fn may_change_folder_settings(
        &mut self,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.settings_there() {
            Some(_) => self.is_trusted_there(cx),
            None => self.require_trust(cx),
        }
    }

    /// The same for what runs on the computer that has the folder.
    pub(in crate::workbench) fn require_trust_there(&mut self, cx: &mut Context<Self>) -> bool {
        if self.authority().is_none() {
            return self.require_trust(cx);
        }
        self.is_trusted_there(cx)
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
        fresh: &'static [u8],
        placement: crate::host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = path.to_owned();
        cx.spawn_in(w, async move |this, cx| {
            let made = match disk::load(path.clone(), 0).await.is_gone() {
                true => {
                    (disk::there::save(&path, fresh, None, b"", Default::default()).await).map(drop)
                }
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
