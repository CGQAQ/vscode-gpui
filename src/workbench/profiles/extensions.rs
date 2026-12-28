//! The extensions of a profile. Default has those of each folder. Another
//! profile shares them, or has its own, which it takes along to every folder.
use super::*;
use crate::installed::{enablement::Disabled, everywhere, features, profiles::Selection};
use document::Stamp;
use std::collections::{BTreeMap, BTreeSet};

/// How often a window looks for changes that others make.
const WATCH: Duration = Duration::from_secs(2);

/// Whose extensions a window with this profile has.
pub(super) fn selection(profile: &Profile, workspace: &Path) -> Result<Selection> {
    if profile.is_default() || profile.shared.has(Part::Extensions) {
        return Selection::read(workspace);
    }
    let dir = profile.file(&settings::profile()?, Part::Extensions);
    Ok(Selection::of_profile(&profile.name, dir))
}

/// The set of extensions that a command changes without a window, and the
/// folder of the workspace. Nothing if it is for all profiles.
pub(crate) fn named_set(
    name: Option<&str>,
    project: Option<&workspace::Project>,
) -> Result<Option<(Selection, PathBuf)>> {
    let registry = model::load(&settings::profile()?)?;
    let folder = project.and_then(Entry::project);
    let profile = match name {
        Some(name) => {
            (registry.named(name)).with_context(|| format!("Profile '{name}' not found."))?
        }
        None => (folder.and_then(|folder| registry.of(&folder))).unwrap_or_default(),
    };
    let own = !profile.is_default() && !profile.shared.has(Part::Extensions);
    let workspace = match project {
        Some(project) => project.profile()?,
        None if own => crate::installed::without_folder()?,
        None => return Ok(None),
    };
    Ok(Some((selection(&profile, &workspace)?, workspace)))
}

type Inventory = (Vec<PathBuf>, Disabled);

/// An extension on the page of a profile.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Row {
    pub id: String,
    pub name: String,
    pub version: String,
    pub off: bool,
    /// All profiles have it.
    pub everywhere: bool,
}

/// What the page knows about the extensions of the profile that it shows.
#[derive(Default)]
pub(in crate::workbench) struct Rows {
    profile: Option<String>,
    pub list: Vec<Row>,
    /// Names from an imported file that the profile doesn't have.
    pub wanted: Vec<String>,
    pub problem: Option<String>,
    /// Names and versions of packages that were read already.
    known: Known,
    task: Option<Task<()>>,
}

type Known = BTreeMap<PathBuf, (Option<Stamp>, String, String)>;

fn rows(
    (paths, disabled): Inventory,
    everywhere: &BTreeSet<String>,
    known: &Known,
) -> (Vec<Row>, Known) {
    let mut next = Known::new();
    let mut list = vec![];
    for path in paths {
        let id = path.file_stem().unwrap_or_default();
        let id = id.to_string_lossy().into_owned();
        let stamp = Stamp::read(&path);
        let old = known.get(&path).filter(|old| old.0 == stamp).cloned();
        let entry = old.unwrap_or_else(|| {
            let (name, version) = features::title(&path).unwrap_or_else(|_| {
                let name = id.clone();
                (name, String::new())
            });
            (stamp, name, version)
        });
        let key = id.to_ascii_lowercase();
        list.push(Row {
            off: disabled.contains(&key),
            everywhere: everywhere.contains(&key),
            id,
            name: entry.1.clone(),
            version: entry.2.clone(),
        });
        next.insert(path, entry);
    }
    list.sort_by_cached_key(|row| (row.name.to_lowercase(), row.id.clone()));
    (list, next)
}

/// Whether an extension comes with the app.
pub(super) fn built_in(id: &str) -> bool {
    id.get(..7)
        .is_some_and(|start| start.eq_ignore_ascii_case("vscode."))
}

/// The extensions of a profile, and those of the app that are off in it.
pub(super) fn own(set: &Selection, workspace: &Path) -> Result<(Vec<Row>, Vec<String>)> {
    let found = set.inventory(workspace)?;
    let off = found.1.iter().filter(|id| built_in(id)).cloned().collect();
    let all = everywhere::ids(workspace)?;
    Ok((rows(found, &all, &Known::new()).0, off))
}

/// The packages of a new profile, which are copied before it exists.
pub(super) struct Copies {
    from: Selection,
    workspace: PathBuf,
    to: PathBuf,
}

impl Copies {
    pub fn run(self) -> Result<()> {
        self.from.copy_to(&self.workspace, &self.to)
    }
}

impl Workbench {
    pub(in crate::workbench) fn extension_set(
        &self,
        project: &workspace::Project,
    ) -> Result<Selection> {
        selection(&self.profiles.held.profile, &project.profile()?)
    }

    /// Whether another profile brings other extensions.
    pub(super) fn other_extensions(&self, profile: &Profile) -> bool {
        !self.disable_extensions
            && (self.workspace.project.profile())
                .and_then(|workspace| selection(profile, &workspace))
                .map_or(true, |set| set != self.gallery.profile)
    }

    /// A new folder that isn't on a disk is found by what the user has already.
    fn bring_the_way(&mut self, workspace: &Path) {
        use crate::{installed::reaching, remote::provided};
        if !self.gallery.profile.takes_all() {
            return;
        }
        let far = self.authority().map(reaching::finds);
        let folders = self.workspace.project.folders.iter();
        let schemes = folders.filter_map(|folder| provided::scheme(&folder.path));
        let wanted: Vec<_> = far
            .into_iter()
            .chain(schemes.map(reaching::provides))
            .collect();
        for events in wanted {
            let dir = self.gallery.profile.checked_dir(workspace);
            match dir.and_then(|dir| reaching::bring(&dir, workspace, &events)) {
                Ok(ids) if ids.is_empty() => {}
                Ok(ids) => self.log(format!(
                    "Installed what is needed to reach this folder: {}.",
                    ids.join(", ")
                )),
                Err(error) => self.log(format!(
                    "Could not install what reaches this folder. {error:#}"
                )),
            }
        }
    }

    /// Take the packages that the profile of this window has. The caller
    /// restarts the extension host.
    pub(in crate::workbench) fn load_extensions(&mut self, cx: &mut Context<Self>) {
        let project = self.workspace.project.clone();
        let found = project.profile().and_then(|workspace| {
            self.gallery.profile = Default::default();
            self.gallery.profile = self.extension_set(&project)?;
            self.adopt_extensions(&workspace);
            self.bring_the_way(&workspace);
            self.gallery.profile.inventory(&workspace)
        });
        self.gallery.review_profile = false;
        let (packages, disabled) = found.unwrap_or_else(|error| {
            self.gallery.review_profile = !self.gallery.profile.is_of_profile();
            let text = format!("Cannot load the extension profile. {error:#}");
            self.message("error", text, cx);
            Default::default()
        });
        self.installed = packages;
        self.gallery.disabled = disabled;
        if crate::cli::session().develop.alone {
            self.installed.clear();
        }
    }

    /// The profile of the window can have another name now.
    pub(super) fn name_extensions(&mut self) {
        if self.gallery.profile.is_of_profile()
            && let Ok(set) = self.extension_set(&self.workspace.project)
        {
            self.gallery.profile = set;
        }
    }

    /// The window has the extensions of another profile now.
    pub(super) fn change_extensions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.load_extensions(cx);
        self.drop_ready_updates();
        self.read_channels();
        let gone = |app: &Self| {
            app.tabs.iter().position(|tab| {
                matches!(tab, Tab::Extension(page) if page.local
                    && !app.is_installed(&page.listing.id)
                    && !app.is_builtin(&page.listing.id)
                    && !app.session_ids().contains(&page.listing.id.to_ascii_lowercase()))
            })
        };
        while let Some(index) = gone(self) {
            self.close(index, w, cx);
        }
    }

    /// Follow windows with the same profile and changes for all profiles, and
    /// keep the page of a profile up to date.
    pub(in crate::workbench) fn watch_extension_set(&self, w: &Window, cx: &mut Context<Self>) {
        if self.disable_extensions {
            return;
        }
        cx.spawn_in(w, async move |this, cx| {
            let mut last: Option<(Inventory, Vec<(String, String)>)> = None;
            let mut told = None;
            let mut known = Known::new();
            loop {
                cx.background_executor().timer(WATCH).await;
                let Ok(set) = this.read_with(cx, |app, _| app.watched_set()) else {
                    return;
                };
                let read = set.clone();
                let mut all = None;
                let mut found = None;
                if let Some((set, workspace)) = set {
                    let task = cx.background_spawn(async move {
                        // Another window may just change them. Then the next look does it.
                        let _ = set.adopt(&workspace);
                        let all = everywhere::ids(&workspace).ok();
                        let (found, known) = match set.inventory(&workspace).ok() {
                            Some(found) => {
                                let (rows, known) = rows(found.clone(), &BTreeSet::new(), &known);
                                let versions = rows.into_iter().map(|row| (row.id, row.version));
                                (Some((found, versions.collect::<Vec<_>>())), known)
                            }
                            None => (None, known),
                        };
                        (all, found, known)
                    });
                    (all, found, known) = task.await;
                }
                // Two looks have to agree, because this window changes things too.
                let settled = found.is_some() && found == last;
                last = found;
                let updated = this.update_here(cx, |app, w, cx| {
                    app.load_profile_rows(w, cx);
                    if let Some(all) = all.filter(|all| *all != app.gallery.everywhere) {
                        app.gallery.everywhere = all;
                        cx.notify();
                    }
                    // The window may have another profile by now.
                    let looks = settled && app.watched_set() == read;
                    if let Some(((packages, disabled), versions)) = last.clone().filter(|_| looks)
                        && app.differs(&packages, &disabled, &versions)
                    {
                        app.installed = packages;
                        app.gallery.disabled = disabled;
                        app.read_channels();
                        if told != last {
                            app.tell_other_extensions(cx);
                            told = last.clone();
                        }
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// The set to watch, unless this window is changing it.
    fn watched_set(&self) -> Option<(Selection, PathBuf)> {
        let idle = self.gallery.installing.is_none() && self.gallery.pending_install.is_none();
        let set = &self.gallery.profile;
        if !idle || !set.takes_all() {
            return None;
        }
        Some((set.clone(), self.workspace.project.profile().ok()?))
    }

    /// Whether the packages aren't those that this window knows or runs.
    fn differs(
        &self,
        packages: &[PathBuf],
        disabled: &Disabled,
        versions: &[(String, String)],
    ) -> bool {
        let runs_other = |(id, version): &(String, String)| {
            let all = self.extensions.iter().chain(&self.gallery.inactive);
            let mut own = all.filter(|ext| ext.root >= self.extension_paths.len());
            own.any(|ext| ext.id.eq_ignore_ascii_case(id) && ext.version != *version)
        };
        packages != self.installed
            || *disabled != self.gallery.disabled
            || versions.iter().any(runs_other)
    }

    fn tell_other_extensions(&mut self, cx: &mut Context<Self>) {
        if !self.is_trusted() {
            return;
        }
        let text = format!(
            "Another window changed the extensions of {}. Restart the extensions to use them. This closes their panels and terminals.",
            self.gallery.profile.scope()
        );
        self.offer_restart(text, cx);
    }

    /// Read the extensions of the profile on the page.
    pub(super) fn load_profile_rows(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ix = (self.tabs.get(self.active)).is_some_and(|tab| matches!(tab, Tab::Profiles(_)));
        let workspace = self.workspace.project.profile();
        let Some(profile) = self.shown_profile().filter(|_| ix) else {
            return;
        };
        let Some(page) = self.profile_page() else {
            return;
        };
        let rows_now = &mut page.extensions;
        if rows_now.profile.as_deref() != Some(&profile.id) {
            rows_now.profile = Some(profile.id.clone());
            rows_now.list.clear();
            rows_now.wanted.clear();
            rows_now.problem = None;
            rows_now.task = None;
        }
        if rows_now.task.is_some() {
            return;
        }
        let known = std::mem::take(&mut rows_now.known);
        let read = cx.background_spawn(async move {
            let data = settings::profile();
            let wanted = data.map(|data| share::wanted(&profile.folder(&data)));
            let found = workspace.and_then(|dir| {
                let set = selection(&profile, &dir)?;
                // The profile may not have been open since the last change.
                let _ = set.adopt(&dir);
                Ok((set.inventory(&dir)?, everywhere::ids(&dir)?))
            });
            let (found, problem) = match found {
                Ok((found, all)) => (rows(found, &all, &known), None),
                Err(error) => ((vec![], known), Some(format!("{error:#}"))),
            };
            let mut wanted = wanted.unwrap_or_default();
            wanted.retain(|id| !found.0.iter().any(|row| row.id.eq_ignore_ascii_case(id)));
            (found, problem, wanted)
        });
        rows_now.task = Some(cx.spawn_in(w, async move |this, cx| {
            let ((list, known), problem, wanted) = read.await;
            let _ = this.update(cx, |app, cx| {
                if let Some(page) = app.profile_page() {
                    let rows = &mut page.extensions;
                    let changed =
                        rows.list != list || rows.problem != problem || rows.wanted != wanted;
                    (rows.list, rows.known, rows.problem) = (list, known, problem);
                    rows.wanted = wanted;
                    rows.task = None;
                    if changed {
                        cx.notify();
                    }
                }
            });
        }));
    }

    /// The extensions that a new profile copies, if there are any.
    pub(super) fn copies(&self, from: &Profile, to: &Profile) -> Result<Option<Copies>> {
        if to.shared.has(Part::Extensions) {
            return Ok(None);
        }
        let workspace = self.workspace.project.profile()?;
        let from = selection(from, &workspace)?;
        let (packages, disabled) = from.inventory(&workspace)?;
        let to = to.file(&settings::profile()?, Part::Extensions);
        let any = !packages.is_empty() || !disabled.is_empty();
        Ok(any.then_some(Copies {
            from,
            workspace,
            to,
        }))
    }

    /// Open the page of an extension from the page of a profile.
    pub(super) fn show_profile_extension(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_installed(id) {
            self.preview_local(id, w, cx);
        } else {
            self.search_for_extensions(&format!("@id:{id}"), w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_profile_with_its_own_extensions_has_a_set() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let workspace = temp.path().join("installed").join("folder");
        let mut profile = Profile::new("Work", None, Default::default());
        let own = selection(&profile, &workspace)?;
        assert_eq!(own.name(), Some("Work"));
        assert_eq!(own.scope(), "profile “Work”");
        assert!(own.is_of_profile());
        profile.name = "Play".into();
        assert!(selection(&profile, &workspace)? == own);
        profile.shared.set(Part::Extensions, true);
        for shares in [profile, Profile::default()] {
            assert!(selection(&shares, &workspace)? == Selection::default());
        }
        Ok(())
    }
}
