//! Which versions of one extension the user wants: its releases or also its
//! pre-releases, a certain one, or a file with it.
use super::*;
use crate::installed::channels::{self, Channels, Wish};
use file_dialogs::{Ask, Kind};
use installs::Question;
use registry::versions::{self, Choice};

pub(in crate::workbench) const TO_PREVIEW: &str = "workbench.extensions.action.switchToPreRlease";
pub(in crate::workbench) const TO_RELEASE: &str = "workbench.extensions.action.switchToRelease";
pub(in crate::workbench) const SWITCH: &str = "workbench.extensions.action.togglePreRlease";
pub(in crate::workbench) const ANOTHER: &str = "workbench.extensions.action.install.anotherVersion";
pub(in crate::workbench) const DOWNLOAD: &str = "workbench.extensions.action.download";
pub(in crate::workbench) const DOWNLOAD_PREVIEW: &str =
    "workbench.extensions.action.downloadPreRelease";
pub(in crate::workbench) const DOWNLOAD_OTHER: &str =
    "workbench.extensions.action.downloadSpecificVersion";

/// Commands about one extension: the one that they name, or else the one
/// that the user looks at.
pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(
        id,
        TO_PREVIEW
            | TO_RELEASE
            | SWITCH
            | ANOTHER
            | DOWNLOAD
            | DOWNLOAD_PREVIEW
            | DOWNLOAD_OTHER
            | auto::TOGGLE
            | auto::TOGGLE_PUBLISHER
    ) || page::handles(id)
}

/// The name of a downloaded package.
fn file_name(id: &str, version: &str, target: &str) -> String {
    match target {
        "universal" => format!("{id}-{version}.vsix"),
        _ => format!("{id}-{version}-{target}.vsix"),
    }
}

/// Download a package into a folder, with the checks of an installation.
fn save(id: &str, choice: &Choice, folder: &Path) -> anyhow::Result<PathBuf> {
    let name = file_name(id, &choice.version.to_string(), choice.target);
    let path = folder.join(name);
    anyhow::ensure!(!path.try_exists()?, "{} already exists.", path.display());
    let (package, _) = choice.fetch(id, folder)?;
    package.save(&path)?;
    Ok(path)
}

impl Workbench {
    /// The extension on the open page, or the chosen one in the view.
    pub(in crate::workbench) fn current_extension(&self) -> Option<String> {
        match self.tabs.get(self.active) {
            Some(Tab::Extension(page)) => Some(page.listing.id.clone()),
            _ => {
                let (_, id) = self.gallery.shelves.selected.as_ref()?;
                self.side_visible(Sidebar::Extensions).then(|| id.clone())
            }
        }
    }

    /// Whether the menu and the palette offer such a command.
    pub(in crate::workbench) fn release_available(&self, command: &str, id: &str) -> bool {
        let installed = self.is_anywhere(id);
        // The registry may not know the others.
        let known = installed || self.listing(id).is_some();
        let previews = self.gallery.channels.previews(id);
        match command {
            TO_PREVIEW => installed && !previews && self.has_previews(id),
            TO_RELEASE => installed && previews,
            SWITCH => installed && (previews || self.has_previews(id)),
            ANOTHER => known && !self.is_loaded_for_session(id),
            DOWNLOAD | DOWNLOAD_OTHER => known,
            DOWNLOAD_PREVIEW => known && (previews || self.has_previews(id)),
            auto::TOGGLE => installed,
            auto::TOGGLE_PUBLISHER => installed && !self.auto_updates_on(),
            _ => self.page_available(command, id),
        }
    }

    /// Run a command about this extension. False if there is nothing to do.
    pub(in crate::workbench) fn release_command(
        &mut self,
        command: &str,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let installed = self.is_anywhere(id);
        match command {
            TO_PREVIEW | TO_RELEASE | SWITCH if !installed => return false,
            TO_PREVIEW => self.switch_channel(id, true, w, cx),
            TO_RELEASE => self.switch_channel(id, false, w, cx),
            SWITCH => {
                let previews = self.gallery.channels.previews(id);
                self.switch_channel(id, !previews, w, cx);
            }
            ANOTHER if self.release_available(ANOTHER, id) => self.versions_of(id, w, cx),
            DOWNLOAD | DOWNLOAD_PREVIEW => {
                let (own, previews) = (id.to_owned(), command == DOWNLOAD_PREVIEW);
                let find = move || {
                    let found = versions::latest(&own, previews)?;
                    let fits = found.filter(|choice| !previews || choice.is_preview());
                    fits.with_context(|| {
                        let kind = if previews { "pre-release" } else { "release" };
                        format!("Open VSX has no {kind} of {own} for this editor.")
                    })
                };
                self.save_package(id, find, w, cx);
            }
            DOWNLOAD_OTHER => self.versions_to_save(id, w, cx),
            auto::TOGGLE | auto::TOGGLE_PUBLISHER if installed => {
                self.toggle_auto_update(command, id, w, cx);
            }
            _ => return self.extension_page_command(command, id, w, cx),
        }
        true
    }

    /// Where the packages of this window are, or would be.
    pub(in crate::workbench) fn packages_folder(&self) -> Option<PathBuf> {
        match self.installed.first() {
            Some(first) => first.parent().map(Path::to_owned),
            None => {
                let workspace = self.workspace.project.profile().ok()?;
                self.gallery.profile.checked_dir(&workspace).ok()
            }
        }
    }

    /// Read which versions the user wants, after anything changed them.
    pub(in crate::workbench) fn read_channels(&mut self) {
        let channels = self.packages_folder().map(|dir| channels::read(&dir));
        self.gallery.channels = match channels {
            Some(Ok(channels)) => channels,
            Some(Err(error)) => {
                self.log(format!("{error:#}"));
                Channels::default()
            }
            None => Channels::default(),
        };
    }

    pub(super) fn change_channels(
        &mut self,
        change: impl FnOnce(&mut Channels),
        cx: &mut Context<Self>,
    ) {
        let Some(dir) = self.packages_folder() else {
            return;
        };
        let made = std::fs::create_dir_all(&dir).map_err(Into::into);
        match made.and_then(|()| channels::change(&dir, change)) {
            Ok(channels) => self.gallery.channels = channels,
            Err(error) => {
                let text = format!("Could not save which versions to use. {error:#}");
                self.message("warn", text, cx);
            }
        }
        cx.notify();
    }

    /// Remember what an installation says about later versions.
    pub(in crate::workbench) fn keep_wish(
        &mut self,
        ids: &[String],
        wish: Wish,
        cx: &mut Context<Self>,
    ) {
        if wish != Wish::Next || ids.iter().any(|id| self.gallery.channels.pinned(id)) {
            self.change_channels(|all| ids.iter().for_each(|id| all.wish(id, wish)), cx);
        }
    }

    /// Whether the registry has pre-releases, as far as this window knows.
    pub(super) fn has_previews(&self, id: &str) -> bool {
        self.previews_found(id) || self.listing(id).is_some_and(|item| item.pre_release)
    }

    fn is_loaded_for_session(&self, id: &str) -> bool {
        self.local_info(id)
            .is_some_and(|ext| ext.root < self.extension_paths.len())
    }

    /// Install the newest version of the other kind, which may be older.
    fn switch_channel(&mut self, id: &str, previews: bool, w: &mut Window, cx: &mut Context<Self>) {
        let (wish, kind, later) = match previews {
            true => (Wish::PreReleases, "pre-release", "include pre-releases"),
            false => (Wish::Releases, "release", "only be releases"),
        };
        let name = self.local_info(id).map_or(id, |ext| &ext.name).to_owned();
        let question = Question {
            nothing: format!("Open VSX has no other {kind} of {name}. Updates will {later} now."),
            ..Default::default()
        };
        let path = self.installed_package(id).cloned();
        let far = self.far_version(id).filter(|_| path.is_none());
        let far = far.map(str::to_owned);
        let folder = self.packages_folder();
        let id = id.to_owned();
        self.install_as(id.clone(), question, wish, w, cx, move |dir| {
            let target = crate::installed::plan::VersionTarget::capture(dir, &id, path.as_deref())?;
            let choice = versions::latest(&id, previews)?;
            let choice = choice
                .with_context(|| format!("Open VSX has no {kind} of {id} for this editor"))?;
            let version = choice.version.to_string();
            let current = far.as_deref().or(target.current()).unwrap_or_default();
            // Going back to releases can mean an older version.
            let other = crate::installed::plan::newer(&version, current)
                || (!previews && crate::installed::plan::newer(current, &version));
            if !other {
                let dir = folder.as_deref().unwrap_or(dir);
                std::fs::create_dir_all(dir)?;
                channels::change(dir, |all| all.wish(&id, wish))?;
                return Ok(None);
            }
            let (package, source) = choice.fetch(&id, dir)?;
            Ok(Some((package, source, Some((target, version)))))
        });
    }

    /// Ask for a folder, and put the version that this finds there.
    pub(in crate::workbench) fn save_package(
        &mut self,
        id: &str,
        find: impl FnOnce() -> anyhow::Result<Choice> + Send + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut ask = Ask::new(Kind::Folder, self.folder_folder())
            .title("Select folder to download the VSIX");
        ask.label = Some("Download".to_owned());
        let folder = self.ask_path(ask, w, cx);
        let id = id.to_owned();
        cx.spawn_in(w, async move |this, cx| {
            let Some(folder) = folder.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                app.message("info", format!("Downloading {id}…"), cx);
            });
            let saved = cx
                .background_spawn(async move { save(&id, &find()?, &folder) })
                .await;
            let _ = this.update(cx, |app, cx| match saved {
                Ok(path) => app.message("info", format!("Downloaded {}", path.display()), cx),
                Err(error) => {
                    let text = format!("Error while downloading the VSIX: {error:#}");
                    app.message("error", text, cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_tells_the_platform_only_if_there_is_one() {
        assert_eq!(file_name("a.b", "1.0.0", "universal"), "a.b-1.0.0.vsix");
        assert_eq!(
            file_name("a.b", "1.0.0", "win32-x64"),
            "a.b-1.0.0-win32-x64.vsix"
        );
    }
}
