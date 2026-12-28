//! Verified archives remain temporary until the user approves the whole set
//! and the new host reports its loaded package IDs and versions.
pub mod offline;
mod publish;
use super::*;
use crate::document::Stamp;
use semver::Version;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_PACKAGES: usize = 12;
const MAX_GRAPH: usize = 64;
const MAX_DEPTH: usize = 8;

pub fn newer(candidate: &str, installed: &str) -> bool {
    match (Version::parse(candidate), Version::parse(installed)) {
        (Ok(new), Ok(old)) => new.cmp_precedence(&old).is_gt(),
        _ => false,
    }
}

pub(super) fn identity(id: &str) -> Result<String> {
    ensure!(
        id.len() <= 200
            && id
                .split_once('.')
                .is_some_and(|(publisher, name)| valid(publisher) && valid(name)),
        "Invalid extension dependency ID"
    );
    Ok(id.to_ascii_lowercase())
}

/// Extensions that need the user for an update, and why.
pub type Refused = Vec<(String, String)>;

pub fn lock(dir: &Path) -> Result<crate::profile_lock::ProfileLock> {
    crate::profile_lock::ProfileLock::acquire(
        dir.join(".install-lock"),
        "Another window is changing installed extensions",
    )
}

fn stamp(path: &Path) -> Result<Stamp> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "Expected a regular VSIX file"
    );
    Stamp::read(path).context("Cannot verify the installed extension")
}

/// Let an update through that needs no answer from the user. For the others
/// `left` gets the reason.
fn silent(
    id: &str,
    found: Result<Option<(Staged, String)>>,
    old: impl FnOnce() -> Result<Manifest>,
    present: &BTreeSet<String>,
    left: &mut Refused,
) -> Result<Option<(Staged, String)>> {
    let found = match found {
        Ok(Some(found)) => found,
        Ok(None) => return Ok(None),
        Err(error) => {
            left.push((id.to_owned(), format!("{error:#}")));
            return Ok(None);
        }
    };
    let new = &found.0;
    let lacks = (new.dependencies.iter())
        .map(|id| id.to_ascii_lowercase())
        .any(|id| !present.contains(&id) && built_in::version(&id).is_none());
    let policy = policy::current();
    let refused = policy.allowed.refusal(new.candidate());
    let reason = if let Some(reason) = &refused {
        left.push((
            id.to_owned(),
            format!("It cannot be installed because {reason}."),
        ));
        return Ok(None);
    } else if new.runs && !old()?.runs() {
        "It has code now, which the installed version does not have."
    } else if lacks {
        "It needs another extension that is not installed."
    } else if !policy.verify {
        "Signatures are not checked."
    } else if !new.origin.is_signed() {
        "Open VSX has no signature for it."
    } else {
        return Ok(Some(found));
    };
    left.push((id.to_owned(), reason.to_owned()));
    Ok(None)
}

struct Package {
    staged: Staged,
    source: String,
    stamp: Stamp,
    hash: String,
}

/// Only a choice in Install Another Version can replace a newer package.
/// Bind the choice to the copy that existed before the picker was shown.
#[derive(Clone)]
pub struct VersionTarget {
    path: PathBuf,
    current: Option<(String, Stamp)>,
    /// Whether another package of the same version is fine too.
    again: bool,
}

impl VersionTarget {
    pub fn capture(dir: &Path, id: &str, installed: Option<&Path>) -> Result<Self> {
        let id = identity(id)?;
        let path = dir.join(format!("{id}.vsix"));
        let current = if let Some(installed) = installed {
            ensure!(installed == path, "Installed extension path changed");
            let before = stamp(&path)?;
            let m = details::manifest(&path)?;
            ensure!(
                id.eq_ignore_ascii_case(&format!("{}.{}", m.publisher, m.name))
                    && before == stamp(&path)?,
                "Installed extension changed"
            );
            Version::parse(&m.version).context("Invalid installed extension version")?;
            Some((m.version, before))
        } else {
            ensure!(
                !path.try_exists()?,
                "Extension is already installed. Reopen this workspace."
            );
            None
        };
        Ok(Self {
            path,
            current,
            again: false,
        })
    }

    /// A file from the user can have the installed version and still differ.
    pub(crate) fn or_again(mut self) -> Self {
        self.again = true;
        self
    }

    /// Whether it is about the packages of this folder.
    pub(crate) fn is_in(&self, dir: &Path) -> bool {
        self.path.parent() == Some(dir)
    }

    pub fn current(&self) -> Option<&str> {
        self.current.as_ref().map(|(version, _)| version.as_str())
    }
}

pub struct Plan {
    dir: PathBuf,
    disabled: enablement::Disabled,
    originals: BTreeMap<PathBuf, Stamp>,
    session: BTreeSet<String>,
    /// What another computer has already, if the packages go there.
    there: BTreeMap<String, String>,
    packages: Vec<Package>,
    graph: BTreeMap<String, Vec<String>>,
    required: BTreeMap<String, String>,
    previous: BTreeMap<String, String>,
    previous_hashes: BTreeMap<String, String>,
    offline: Option<offline::Guard>,
    /// IDs that the registry has no fitting version of.
    absent: Vec<String>,
    roots: usize,
    bytes: u64,
    /// Which later versions the user wants of the roots.
    pub wish: channels::Wish,
}

impl Plan {
    pub fn new(
        dir: &Path,
        installed: &[PathBuf],
        session: BTreeSet<String>,
        package: Staged,
        source: String,
        selection: Option<(VersionTarget, String)>,
    ) -> Result<Self> {
        let mut plan = Self::capture(dir, installed, session)?;
        plan.add_root(package, source, selection)?;
        Ok(plan)
    }

    /// Several files that the user chose, with one review for all of them.
    pub fn files(
        dir: &Path,
        installed: &[PathBuf],
        session: BTreeSet<String>,
        packages: Vec<(Staged, String)>,
    ) -> Result<Self> {
        let mut plan = Self::capture(dir, installed, session)?;
        for (package, source) in packages {
            ensure!(
                !plan.graph.contains_key(&identity(&package.id)?),
                "Two of these files contain {}. Select one of them.",
                package.id
            );
            plan.add_root(package, source, None)?;
        }
        ensure!(plan.roots > 0, "Select a VSIX file");
        Ok(plan)
    }

    /// The newest stable versions of these extensions. Extensions that are
    /// not in the registry stay out, and the review names them.
    pub fn chosen(
        dir: &Path,
        installed: &[PathBuf],
        session: BTreeSet<String>,
        ids: &[String],
    ) -> Result<Option<Self>> {
        Self::chosen_with(dir, installed, session, ids, |id, dir| {
            crate::registry::versions::update(id, &Version::new(0, 0, 0), false, dir)
        })
    }

    pub(crate) fn chosen_with(
        dir: &Path,
        installed: &[PathBuf],
        session: BTreeSet<String>,
        ids: &[String],
        mut fetch: impl FnMut(&str, &Path) -> Result<Option<(Staged, String)>>,
    ) -> Result<Option<Self>> {
        let mut plan = Self::capture(dir, installed, session)?;
        for id in ids {
            let found = fetch(id, dir).with_context(|| format!("Cannot download {id}"))?;
            let Some((package, source)) = found else {
                plan.absent.push(id.clone());
                continue;
            };
            ensure!(
                package.id.eq_ignore_ascii_case(id),
                "Expected {id}, received {}",
                package.id
            );
            plan.add_root(package, source, None)?;
        }
        Ok((plan.roots > 0).then_some(plan))
    }

    fn capture(dir: &Path, installed: &[PathBuf], session: BTreeSet<String>) -> Result<Self> {
        let originals = installed
            .iter()
            .map(|path| Ok((path.clone(), stamp(path)?)))
            .collect::<Result<_>>()?;
        let plan = Self {
            dir: dir.to_owned(),
            disabled: enablement::read(dir)?,
            originals,
            session,
            there: Default::default(),
            packages: vec![],
            graph: Default::default(),
            required: Default::default(),
            previous: Default::default(),
            previous_hashes: Default::default(),
            offline: None,
            absent: vec![],
            roots: 0,
            bytes: 0,
            wish: Default::default(),
        };
        plan.check()?;
        Ok(plan)
    }

    fn add_root(
        &mut self,
        package: Staged,
        source: String,
        selection: Option<(VersionTarget, String)>,
    ) -> Result<()> {
        let current = self.current(&package.id)?;
        let selected = selection.is_some();
        let again = selection.as_ref().is_some_and(|(target, _)| target.again);
        if let Some((target, version)) = selection {
            ensure!(
                target.path == self.path(&package.id)
                    && version == package.version
                    && target.current() == current.as_ref().map(|m| m.version.as_str())
                    && target.current.map(|(_, stamp)| stamp)
                        == self.originals.get(&target.path).copied(),
                "Selected package or installation changed. Select the version again."
            );
        }
        if let Some(current) = current {
            ensure!(
                newer(&package.version, &current.version)
                    || (selected && newer(&current.version, &package.version))
                    || (again && current.version == package.version),
                "Select a different version of {} using Install Another Version.",
                package.id
            );
            self.previous.insert(package.id.clone(), current.version);
            let hash = profiles::digest(&self.path(&package.id), io::sink())?;
            self.previous_hashes.insert(package.id.clone(), hash);
        }
        self.roots += 1;
        self.add(package, source)
    }

    /// Leave out what belongs somewhere else. Only what the user asked for is
    /// here at this time.
    pub fn keep(&mut self, wanted: impl Fn(&str) -> bool) {
        self.packages.retain(|package| wanted(&package.staged.id));
        self.roots = self.packages.len();
        let size = |package: &Package| package.staged.file.as_file().metadata();
        self.bytes = (self.packages.iter())
            .filter_map(|package| Some(size(package).ok()?.len()))
            .sum();
        self.graph.retain(|id, _| wanted(id));
        self.required.retain(|id, _| wanted(id));
        self.previous.retain(|id, _| wanted(id));
        self.previous_hashes.retain(|id, _| wanted(id));
    }

    /// The packages go to another computer that has these IDs and versions.
    pub fn send_there(&mut self, known: &BTreeMap<String, String>) -> Result<()> {
        // Going back to releases can mean an older version.
        let chosen = matches!(
            self.wish,
            channels::Wish::Exactly(_) | channels::Wish::Releases
        );
        for Package { staged, .. } in &self.packages {
            let Some(version) = known.get(&staged.id) else {
                continue;
            };
            ensure!(
                chosen || newer(&staged.version, version),
                "{} {version} is installed there, and {} is not newer.",
                staged.id,
                staged.version
            );
            self.previous.insert(staged.id.clone(), version.clone());
        }
        self.there = known.clone();
        Ok(())
    }

    /// How many packages the user asked for, without their requirements.
    pub fn roots(&self) -> usize {
        self.roots
    }

    pub fn previous(&self) -> Option<&str> {
        self.previous.get(&self.root().id).map(String::as_str)
    }

    pub fn update_count(&self) -> usize {
        self.previous.len()
    }

    pub fn staged_version(&self, id: &str) -> Option<&str> {
        self.packages
            .iter()
            .find(|p| p.staged.id.eq_ignore_ascii_case(id))
            .map(|p| p.staged.version.as_str())
    }

    pub fn updates(
        dir: &Path,
        installed: &[PathBuf],
        session: BTreeSet<String>,
        disabled: &enablement::Disabled,
    ) -> Result<Option<Self>> {
        let channels = channels::read(dir)?;
        let fetch = |id: &str, current: &Version, dir: &Path| {
            let previews = channels.previews(id);
            crate::registry::versions::update(id, current, previews, dir)
        };
        Self::updates_with(dir, installed, session, disabled, fetch)
    }

    /// Updates that need no answer from the user. The others come back with
    /// the reason.
    pub fn quiet(
        dir: &Path,
        installed: &[PathBuf],
        session: BTreeSet<String>,
        disabled: &enablement::Disabled,
        mut fetch: impl FnMut(&str, &Version, &Path) -> Result<Option<(Staged, String)>>,
    ) -> Result<(Option<Self>, Refused)> {
        let mut left = vec![];
        let present: BTreeSet<_> = (installed.iter())
            .filter_map(|path| path.file_stem()?.to_str())
            .map(str::to_ascii_lowercase)
            .chain(session.iter().cloned())
            .collect();
        let plan = Self::updates_with(dir, installed, session, disabled, |id, current, dir| {
            let old = || details::manifest(&dir.join(format!("{id}.vsix")));
            silent(id, fetch(id, current, dir), old, &present, &mut left)
        })?;
        Ok((plan, left))
    }

    /// Newer versions of what another computer has. Some of them stay out,
    /// with the reason, because nobody is asked about this set. `known` has
    /// a folder with the manifest of each version there.
    pub(crate) fn quiet_there(
        dir: &Path,
        known: &BTreeMap<String, (String, PathBuf)>,
        present: &BTreeSet<String>,
        mut fetch: impl FnMut(&str, &Path) -> Result<Option<(Staged, String)>>,
    ) -> Result<(Option<Self>, Refused)> {
        let mut left = vec![];
        let versions = known.iter();
        let versions = versions.map(|(id, (version, _))| (id.clone(), version.clone()));
        let plan = Self::updates_there(dir, &versions.collect(), |id, _, dir| {
            let old = || {
                let text = details::text(&known[id].1, "package.json", details::MANIFEST_LIMIT)?;
                Ok(serde_json::from_str(text.trim_start_matches('\u{feff}'))?)
            };
            silent(id, fetch(id, dir), old, present, &mut left)
        })?;
        Ok((plan, left))
    }

    /// Newer versions for another computer, which has these IDs and versions.
    pub(crate) fn updates_there(
        dir: &Path,
        known: &BTreeMap<String, String>,
        mut fetch: impl FnMut(&str, &Version, &Path) -> Result<Option<(Staged, String)>>,
    ) -> Result<Option<Self>> {
        let mut plan = Self::capture(dir, &[], BTreeSet::new())?;
        for (id, version) in known {
            let current = Version::parse(version)
                .with_context(|| format!("Invalid installed version of {id}"))?;
            let found = fetch(id, &current, dir).with_context(|| format!("Cannot update {id}"))?;
            let Some((staged, source)) = found else {
                continue;
            };
            ensure!(
                staged.id.eq_ignore_ascii_case(id) && newer(&staged.version, version),
                "Unexpected update for {id}"
            );
            plan.add_root(staged, source, None)?;
        }
        Ok((plan.roots > 0).then_some(plan))
    }

    /// A copy of a package in another folder, if it fits other systems too.
    pub(crate) fn again(&self, id: &str, dir: &Path) -> Result<Option<(Staged, String)>> {
        let mut packages = self.packages.iter();
        let own = packages.find(|package| package.staged.id == id);
        own.filter(|package| package.staged.fits_all())
            .map(|package| Ok((package.staged.copy(dir)?, package.source.clone())))
            .transpose()
    }

    /// Everything that is new: first what the user asked for.
    pub(crate) fn packages(&self) -> impl Iterator<Item = &Staged> {
        self.packages.iter().map(|package| &package.staged)
    }

    /// The extensions that the user asked for, without their requirements.
    pub fn root_ids(&self) -> impl Iterator<Item = &str> {
        let roots = self.packages.iter().take(self.roots);
        roots.map(|package| &*package.staged.id)
    }

    /// Publishers of packages that are new here, and whether the registry
    /// signed all of their packages.
    pub fn publishers(&self) -> BTreeMap<String, bool> {
        let mut all = BTreeMap::new();
        for package in &self.packages {
            let staged = &package.staged;
            let publisher = staged.id.split_once('.').map(|parts| parts.0);
            if let Some(publisher) = publisher.filter(|_| !self.previous.contains_key(&staged.id)) {
                let signed = all.entry(publisher.to_ascii_lowercase()).or_insert(true);
                *signed &= staged.origin.is_signed();
            }
        }
        all
    }

    /// The updates in this set: ID, old version and new version.
    pub fn changes(&self) -> Vec<(String, String, String)> {
        let news = self.previous.iter();
        news.filter_map(|(id, old)| {
            let new = self.staged_version(id)?;
            Some((id.clone(), old.clone(), new.to_owned()))
        })
        .collect()
    }

    fn updates_with(
        dir: &Path,
        installed: &[PathBuf],
        session: BTreeSet<String>,
        disabled: &enablement::Disabled,
        mut fetch: impl FnMut(&str, &Version, &Path) -> Result<Option<(Staged, String)>>,
    ) -> Result<Option<Self>> {
        // Freeze the entire profile before resolving any updates. Use the
        // approved file IDs, never a newly discovered package or publisher.
        let mut plan = Self::capture(dir, installed, session)?;
        ensure!(
            &plan.disabled == disabled,
            "Extension preferences changed. Reopen this workspace."
        );
        for path in installed {
            let id = identity(
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .context("Invalid installed extension path")?,
            )?;
            ensure!(plan.path(&id) == *path, "Invalid extension path");
            if plan.session.contains(&id) {
                continue;
            }
            let current = plan.current(&id)?.context("Installed extension missing")?;
            let version = Version::parse(&current.version)
                .with_context(|| format!("Invalid installed version of {id}"))?;
            if let Some((staged, source)) =
                fetch(&id, &version, dir).with_context(|| format!("Cannot update {id}"))?
            {
                ensure!(
                    staged.id == id && newer(&staged.version, &current.version),
                    "Unexpected update for {id}"
                );
                plan.add_root(staged, source, None)?;
            }
        }
        // All updated roots enter the graph together, before traversing
        // their requirements or offering any optional pack members.
        plan.check()?;
        Ok((!plan.packages.is_empty()).then_some(plan))
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.vsix"))
    }

    fn current(&self, id: &str) -> Result<Option<Manifest>> {
        let path = self.path(id);
        if !self.originals.contains_key(&path) {
            return Ok(None);
        }
        let m = details::manifest(&path)?;
        ensure!(
            id.eq_ignore_ascii_case(&format!("{}.{}", m.publisher, m.name)),
            "Installed package identity mismatch for {id}"
        );
        Ok(Some(m))
    }

    /// Whether nobody changed the installed packages since this was made.
    pub fn is_current(&self) -> bool {
        self.check().is_ok()
    }

    fn check(&self) -> Result<()> {
        if let Some(guard) = &self.offline {
            guard.check(&self.dir)?;
        }
        ensure!(
            enablement::read(&self.dir)? == self.disabled,
            "Extension preferences changed. Reopen the workspace and try again."
        );
        let paths = list(&self.dir)?;
        ensure!(
            paths.iter().eq(self.originals.keys())
                && self
                    .originals
                    .iter()
                    .all(|(path, old)| stamp(path).ok() == Some(*old)),
            "Installed extensions changed. Reopen the workspace and try again."
        );
        let allowed = &policy::current().allowed;
        for package in &self.packages {
            ensure!(
                package.stamp == stamp(package.staged.file.path())?,
                "Pending package changed"
            );
            allowed.check(package.staged.candidate())?;
        }
        Ok(())
    }

    fn add(&mut self, package: Staged, source: String) -> Result<()> {
        let id = identity(&package.id)?;
        ensure!(
            !self.session.contains(&id),
            "{id} is loaded for this session. Reopen without it first."
        );
        ensure!(
            package.version.len() <= 128 && Version::parse(&package.version).is_ok(),
            "Invalid version for {id}"
        );
        policy::current().allowed.check(package.candidate())?;
        ensure!(
            package.file.path().parent() == Some(&self.dir)
                && !self.graph.contains_key(&id)
                && (!self.originals.contains_key(&self.path(&id))
                    || self.previous.contains_key(&id)),
            "Invalid staged package"
        );
        self.bytes += package.file.as_file().metadata()?.len();
        ensure!(
            self.bytes <= 2 * vsix::MAX_ARCHIVE,
            "Install set exceeds 1 GiB"
        );
        ensure!(
            self.packages.len() < MAX_PACKAGES,
            "Install set exceeds {MAX_PACKAGES} packages"
        );
        self.required.insert(id.clone(), package.version.clone());
        self.graph.insert(id, package.dependencies.clone());
        let stamp = stamp(package.file.path())?;
        let hash = profiles::digest(package.file.path(), io::sink())?;
        self.packages.push(Package {
            staged: package,
            source,
            stamp,
            hash,
        });
        Ok(())
    }

    pub fn root(&self) -> &Staged {
        &self.packages[0].staged
    }

    pub fn candidate(
        &self,
        workspace: &Path,
        active: &profiles::Selection,
    ) -> Result<profiles::Selection> {
        ensure!(
            active.checked_dir(workspace)? == self.dir,
            "The selected profile changed during installation."
        );
        let mut next = active.clone();
        if let Some(snapshot) = next.approved_mut() {
            for package in &self.packages {
                snapshot.packages.insert(
                    package.staged.id.clone(),
                    profiles::Package {
                        version: package.staged.version.clone(),
                        hash: package.hash.clone(),
                    },
                );
            }
        }
        Ok(next)
    }

    // Read manifests from verified archives, including installed requirements.
    // Resolve one wave at a time so no dependency ID leaves this machine until
    // the user has seen it and explicitly approved its download.
    pub fn missing(&mut self) -> Result<Vec<String>> {
        let mut missing = BTreeSet::new();
        let mut done = BTreeSet::new();
        // Each approved pack member is another root, not a dependency of
        // its pack. Only required edges participate in cycle detection.
        for index in 0..self.packages.len() {
            let id = self.packages[index].staged.id.clone();
            self.visit(&id, &mut vec![], &mut done, &mut missing)?;
        }
        Ok(missing.into_iter().collect())
    }

    // Only a newly staged manifest can offer more packages. An already
    // installed dependency must not silently re-offer a removed member.
    pub fn optional_members(&self) -> Result<Vec<String>> {
        let ids = self.members()?;
        ensure!(
            ids.len() + self.packages.len() <= MAX_PACKAGES,
            "This pack exceeds the {MAX_PACKAGES}-package install limit. Install members individually from Extension Info."
        );
        Ok(ids)
    }

    /// The same without a limit, for somebody who installs one after another.
    pub fn members(&self) -> Result<Vec<String>> {
        let mut ids = BTreeSet::new();
        let allowed = &policy::current().allowed;
        for package in &self.packages {
            // Invalid optional metadata belongs in the skippable review.
            // It must not invalidate the manifest of an installed dependency.
            if package.staged.members.is_null() {
                continue;
            }
            let members = package
                .staged
                .members
                .as_array()
                .context("Invalid extension pack list")?;
            ensure!(
                members.len() <= MAX_GRAPH,
                "Too many extension pack entries"
            );
            for member in members {
                let id = identity(
                    member
                        .as_str()
                        .context("Expected an extension pack member ID")?,
                )
                .context("Invalid extension pack member")?;
                if !self.graph.contains_key(&id)
                    && !self.originals.contains_key(&self.path(&id))
                    && !self.session.contains(&id)
                    && !self.there.contains_key(&id)
                    && built_in::version(&id).is_none()
                    && allowed.refusal(allowed::Candidate::any(&id)).is_none()
                {
                    ids.insert(id);
                }
            }
        }
        Ok(ids.into_iter().collect())
    }

    fn visit(
        &mut self,
        id: &str,
        stack: &mut Vec<String>,
        done: &mut BTreeSet<String>,
        missing: &mut BTreeSet<String>,
    ) -> Result<()> {
        let id = identity(id)?;
        ensure!(
            !stack.contains(&id),
            "Circular extension dependency involving {id}"
        );
        ensure!(
            stack.len() <= MAX_DEPTH,
            "Dependency chain exceeds {MAX_DEPTH} levels"
        );
        if !done.insert(id.clone()) {
            return Ok(());
        }
        ensure!(
            done.len() <= MAX_GRAPH,
            "Dependency graph exceeds {MAX_GRAPH} extensions"
        );
        if !self.graph.contains_key(&id) {
            if let Some(current) = self.current(&id)? {
                self.required.insert(id.clone(), current.version);
                self.graph.insert(id.clone(), current.dependencies);
            } else if built_in::version(&id).is_some() || self.there.contains_key(&id) {
                // The editor brings it along, or the other computer has it.
                return Ok(());
            } else {
                ensure!(
                    !self.session.contains(&id),
                    "{id} is only loaded for this session. Reopen without it first."
                );
                missing.insert(id);
                ensure!(
                    self.packages.len() + missing.len() <= MAX_PACKAGES,
                    "Install set exceeds {MAX_PACKAGES} packages"
                );
                return Ok(());
            }
        }
        ensure!(
            self.graph[&id].len() <= MAX_GRAPH,
            "Too many dependencies for {id}"
        );
        stack.push(id.clone());
        for dependency in self.graph[&id].clone() {
            self.visit(&dependency, stack, done, missing)?;
        }
        stack.pop();
        Ok(())
    }

    pub fn download(&mut self, ids: &[String]) -> Result<()> {
        self.download_with(ids, |id, dir| {
            let item = crate::registry::search(id, 0)?
                .items
                .into_iter()
                .next()
                .context("No matching extension")?;
            ensure!(
                item.id.eq_ignore_ascii_case(id),
                "Open VSX returned a different extension"
            );
            crate::registry::download_allowed(&item, dir)
        })
    }

    pub(crate) fn download_with(
        &mut self,
        ids: &[String],
        mut fetch: impl FnMut(&str, &Path) -> Result<(Staged, String)>,
    ) -> Result<()> {
        for id in ids {
            let (package, source) =
                fetch(id, &self.dir).with_context(|| format!("Cannot download {id}"))?;
            ensure!(
                package.id.eq_ignore_ascii_case(id),
                "Expected {id}, received {}",
                package.id
            );
            self.add(package, source)?;
        }
        Ok(())
    }

    pub fn summary(&self) -> String {
        if let Some(guard) = &self.offline {
            return guard.summary(self);
        }
        let absent = (!self.absent.is_empty()).then(|| {
            let ids = self.absent.join(", ");
            format!("Open VSX has no version that you can use of: {ids}")
        });
        self.packages
            .iter()
            .map(|p| {
                let prior = self
                    .previous
                    .get(&p.staged.id)
                    .map(|v| format!("{v} → "))
                    .unwrap_or_default();
                let state = if self.disabled.contains(&p.staged.id) {
                    " · Disabled"
                } else {
                    ""
                };
                format!(
                    "{} {prior}{} · {}{state}",
                    p.staged.id, p.staged.version, p.source
                )
            })
            .chain(absent)
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn testing_paths(&mut self) -> Result<Vec<PathBuf>> {
        ensure!(self.missing()?.is_empty(), "Unresolved dependencies");
        self.check()?;
        let mut paths = self.originals.keys().cloned().collect::<Vec<_>>();
        paths.retain(|p| !self.previous.keys().any(|id| *p == self.path(id)));
        paths.extend(
            self.packages
                .iter()
                .map(|p| p.staged.file.path().to_owned()),
        );
        Ok(paths)
    }

    /// The IDs of the packages that it brings, and where they wait.
    pub fn arrivals(&self) -> impl Iterator<Item = (&str, &Path)> {
        let packages = self.packages.iter().map(|package| &package.staged);
        packages.map(|staged| (&*staged.id, staged.file.path()))
    }

    pub fn commit(self, loaded: impl Fn(&str, &str) -> bool) -> Result<Vec<PathBuf>> {
        self.commit_with(loaded, |file, target| {
            crate::document::replace(file, target).context("Cannot replace the installed VSIX")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    mod allowed;
    mod split;
    mod updates;
    use zip::{ZipWriter, write::SimpleFileOptions};
    fn stage(dir: &Path, name: &str, version: &str, deps: &[&str]) -> Result<Staged> {
        pack(dir, name, version, deps, &[])
    }
    fn pack(
        dir: &Path,
        name: &str,
        version: &str,
        deps: &[&str],
        members: &[&str],
    ) -> Result<Staged> {
        pack_with_value(dir, name, version, deps, serde_json::json!(members))
    }
    fn pack_with_value(
        dir: &Path,
        name: &str,
        version: &str,
        deps: &[&str],
        members: serde_json::Value,
    ) -> Result<Staged> {
        let mut temp = NamedTempFile::new_in(dir)?;
        let mut zip = ZipWriter::new(temp.as_file_mut());
        zip.start_file("extension/package.json", SimpleFileOptions::default())?;
        serde_json::to_writer(
            &mut zip,
            &serde_json::json!({
                "publisher":"Local","name":name,"version":version,"engines":{"vscode":"*"},
                "extensionDependencies":deps,
                "extensionPack":members,
            }),
        )?;
        zip.finish()?;
        inspect(temp)
    }
    fn plan(dir: &Path, deps: &[&str]) -> Result<Plan> {
        Plan::new(
            dir,
            &list(dir)?,
            Default::default(),
            stage(dir, "root", "2.0.0", deps)?,
            "local".into(),
            None,
        )
    }

    #[test]
    fn refuses_same_version_downgrades_and_build_only_changes() -> Result<()> {
        assert!(newer("1.10.0", "1.9.8"));
        assert!(newer("2.0.0", "2.0.0-pre.2"));
        assert!(!newer("2.0.0-pre.2", "2.0.0"));
        assert!(!newer("2.0.0+update", "2.0.0+old"));
        assert!(!newer("bad", "1.2.3"));
        for old in ["2.0.0", "2.1.0"] {
            let tmp = tempfile::tempdir()?;
            stage(tmp.path(), "root", old, &[])?.install()?;
            assert!(plan(tmp.path(), &[]).is_err());
        }
        Ok(())
    }

    #[test]
    fn several_files_are_reviewed_and_installed_together() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dir = dir.path();
        drop(lock(dir)?);
        stage(dir, "old", "1.0.0", &[])?.install()?;
        let installed = list(dir)?;
        let files = |names: &[(&str, &str, &[&str])]| {
            let packages = names
                .iter()
                .map(|(name, version, deps)| {
                    Ok((stage(dir, name, version, deps)?, "file".to_owned()))
                })
                .collect::<Result<_>>()?;
            Plan::files(dir, &installed, Default::default(), packages)
        };
        let error = |names: &[(&str, &str, &[&str])]| files(names).err().unwrap().to_string();
        assert!(error(&[]).contains("Select a VSIX file"));
        let twice = error(&[("new", "2.0.0", &[]), ("new", "3.0.0", &[])]);
        assert!(
            twice.contains("Two of these files contain local.new"),
            "{twice}"
        );
        // One of the files brings what the other one needs.
        let mut plan = files(&[("new", "1.0.0", &["local.old"]), ("old", "1.1.0", &[])])?;
        assert_eq!((plan.roots(), plan.update_count()), (2, 1));
        assert!(plan.missing()?.is_empty());
        assert!(plan.summary().contains("local.old 1.0.0 → 1.1.0"));
        assert_eq!(plan.commit(|_, _| true)?.len(), 2);
        assert_eq!(
            details::manifest(&dir.join("local.old.vsix"))?.version,
            "1.1.0"
        );
        Ok(())
    }

    #[test]
    fn chosen_extensions_that_the_registry_lacks_are_named_and_left_out() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dir = dir.path();
        drop(lock(dir)?);
        let ids = ["local.one", "local.gone", "local.two"].map(str::to_owned);
        let plan = |ids: &[String]| {
            Plan::chosen_with(dir, &[], Default::default(), ids, |id, dir| {
                let name = id.split_once('.').unwrap().1;
                let deps: &[&str] = if name == "one" { &["local.two"] } else { &[] };
                let package = (name != "gone").then(|| stage(dir, name, "1.0.0", deps));
                Ok(package
                    .transpose()?
                    .map(|staged| (staged, "verified".into())))
            })
        };
        let mut found = plan(&ids)?.unwrap();
        assert_eq!((found.roots(), found.missing()?.len()), (2, 0));
        let summary = found.summary();
        assert!(summary.ends_with("you can use of: local.gone"), "{summary}");
        assert!(plan(&ids[1..2])?.is_none());
        assert!(list(dir)?.is_empty());
        Ok(())
    }

    #[test]
    fn explicit_rollback_is_bound_to_the_chosen_version_and_installation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dir = dir.path();
        let old = stage(dir, "root", "2.0.0", &[])?.install()?;
        let paths = list(dir)?;
        let snapshot = || VersionTarget::capture(dir, "LOCAL.Root", Some(&old));
        let prepare = |target, name, version, chosen: &str| {
            Plan::new(
                dir,
                &paths,
                Default::default(),
                stage(dir, name, version, &[])?,
                "verified".into(),
                Some((target, chosen.to_owned())),
            )
        };
        assert!(prepare(snapshot()?, "root", "1.2.3", "1.2.4").is_err());
        assert!(prepare(snapshot()?, "other", "1.2.3", "1.2.3").is_err());
        for v in ["2.0.0", "2.0.0+build"] {
            assert!(prepare(snapshot()?, "root", v, v).is_err());
        }
        let stale = snapshot()?;
        let v = "1.2.3";
        let mut plan = prepare(snapshot()?, "root", v, v)?;
        assert_eq!(plan.previous(), Some("2.0.0"));
        assert_eq!(plan.testing_paths()?.len(), 1);
        assert_eq!(details::manifest(&old)?.version, "2.0.0");
        assert_eq!(
            plan.commit(|id, version| id == "local.root" && version == v)?,
            paths
        );
        assert_eq!(details::manifest(&old)?.version, v);
        assert!(prepare(stale, "root", "1.1.0", "1.1.0").is_err());
        Ok(())
    }

    #[test]
    fn disabled_rollback_survives_cancellation_bad_dependency_and_host_rejection() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dir = dir.path();
        let id = "local.root";
        let old = stage(dir, "root", "2.0.0", &[])?.install()?;
        let bytes = fs::read(&old)?;
        let disabled = enablement::change(dir, &Default::default(), id, false)?;
        for scenario in ["cancel", "download", "host", "accept"] {
            let mut plan = Plan::new(
                dir,
                &list(dir)?,
                Default::default(),
                stage(dir, "root", "1.0.0", &["local.required"])?,
                "verified".into(),
                Some((VersionTarget::capture(dir, id, Some(&old))?, "1.0.0".into())),
            )?;
            let missing = plan.missing()?;
            assert_eq!(missing, ["local.required"]);
            if scenario == "download" {
                assert!(
                    plan.download_with(&missing, |_, _| anyhow::bail!("unavailable"))
                        .is_err()
                );
                drop(plan);
            } else {
                plan.download_with(&missing, |_, dir| {
                    Ok((stage(dir, "required", "1.0.0", &[])?, "verified".into()))
                })?;
                plan.testing_paths()?;
                match scenario {
                    "cancel" => drop(plan),
                    "host" => assert!(plan.commit(|candidate, _| candidate != id).is_err()),
                    "accept" => assert_eq!(plan.commit(|_, _| true)?.len(), 2),
                    _ => unreachable!(),
                }
            }
            if scenario == "accept" {
                assert_eq!(details::manifest(&old)?.version, "1.0.0");
            } else {
                assert_eq!(fs::read(&old)?, bytes);
                assert_eq!(list(dir)?.as_slice(), std::slice::from_ref(&old));
            }
            assert_eq!(enablement::read(dir)?, disabled);
        }
        Ok(())
    }

    #[test]
    fn reviews_transitive_dependencies_and_commits_only_after_host_acceptance() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let old = stage(dir, "root", "1.0.0", &[])?.install()?;
        let existing = stage(dir, "existing", "1.0.0", &["local.shared"])?.install()?;
        let prior = list(dir)?;
        let mut plan = plan(dir, &["local.existing", "LOCAL.extra", "local.Shared"])?;
        assert_eq!(plan.previous(), Some("1.0.0"));
        assert_eq!(plan.missing()?, ["local.extra", "local.shared"]);
        assert!(plan.testing_paths().is_err());
        plan.add(
            stage(dir, "extra", "1.1.0", &["local.shared", "local.other"])?,
            "verified".into(),
        )?;
        plan.add(stage(dir, "shared", "1.2.0", &[])?, "verified".into())?;
        assert_eq!(plan.missing()?, ["local.other"]);
        plan.add(stage(dir, "other", "1.0.0", &[])?, "unsigned".into())?;
        let testing = plan.testing_paths()?;
        assert!(testing.contains(&existing) && !testing.contains(&old));
        assert_eq!(testing.len(), 5);
        assert_eq!(list(dir)?, prior);
        assert!(plan.summary().contains("local.other 1.0.0 · unsigned"));
        assert_eq!(details::manifest(&old)?.version, "1.0.0");
        let all = plan.commit(|_, _| true)?;
        assert_eq!(list(dir)?, all);
        assert_eq!(all.len(), 5);
        assert_eq!(details::manifest(&old)?.version, "2.0.0");
        Ok(())
    }

    #[test]
    fn nested_packs_are_optional_but_accepted_members_require_their_dependencies() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let installed = pack(dir, "prior", "1.0.0", &[], &["local.removed"])?.install()?;
        let start = || {
            Plan::new(
                dir,
                std::slice::from_ref(&installed),
                BTreeSet::from(["local.session".into()]),
                pack(
                    dir,
                    "root",
                    "1.0.0",
                    &["local.prior"],
                    &[
                        "Local.Root",
                        "local.session",
                        "local.prior",
                        "local.Member",
                        "LOCAL.member",
                    ],
                )?,
                "local".into(),
                None,
            )
        };
        let mut skipped = start()?;
        assert!(skipped.missing()?.is_empty());
        assert_eq!(skipped.optional_members()?, ["local.member"]);
        assert_eq!(skipped.testing_paths()?.len(), 2);
        drop(skipped);
        for outcome in ["wrong-id", "reject", "success"] {
            let mut plan = start()?;
            assert!(plan.missing()?.is_empty());
            let offer = plan.optional_members()?;
            if outcome == "wrong-id" {
                assert!(
                    plan.download_with(&offer, |_, dir| Ok((
                        stage(dir, "other", "1.0.0", &[])?,
                        "local".into()
                    )))
                    .is_err()
                );
                continue;
            }
            plan.download_with(&offer, |_, dir| {
                Ok((
                    pack(
                        dir,
                        "member",
                        "1.0.0",
                        &["local.shared", "local.root"],
                        &["local.nested", "local.root", "local.shared"],
                    )?,
                    "verified".into(),
                ))
            })?;
            assert_eq!(plan.missing()?, ["local.shared"]);
            assert!(plan.testing_paths().is_err());
            plan.add(stage(dir, "shared", "1.0.0", &[])?, "verified".into())?;
            assert!(plan.missing()?.is_empty());
            assert_eq!(plan.optional_members()?, ["local.nested"]);
            plan.add(
                pack(dir, "nested", "1.0.0", &[], &["local.member"])?,
                "verified".into(),
            )?;
            assert!(plan.optional_members()?.is_empty());
            assert_eq!(plan.testing_paths()?.len(), 5);
            if outcome == "reject" {
                assert!(plan.commit(|id, _| id != "local.nested").is_err());
                assert_eq!(list(dir)?.as_slice(), std::slice::from_ref(&installed));
            } else {
                assert_eq!(plan.commit(|_, _| true)?.len(), 5);
            }
        }
        Ok(())
    }

    #[test]
    fn malformed_optional_metadata_never_skips_a_required_dependency() -> Result<()> {
        use serde_json::json;
        for members in [json!(null), json!("local.wrong"), json!(["local.ok", 42])] {
            let tmp = tempfile::tempdir()?;
            let dir = tmp.path();
            let staged =
                pack_with_value(dir, "prior", "1.0.0", &["local.required"], members.clone())?;
            let mut install =
                Plan::new(dir, &[], Default::default(), staged, "local".into(), None)?;
            assert_eq!(install.missing()?, ["local.required"]);
            assert!(install.testing_paths().is_err());
            install.add(stage(dir, "required", "1.0.0", &[])?, "verified".into())?;
            if members.is_null() {
                assert!(install.optional_members()?.is_empty());
            } else {
                assert!(install.optional_members().is_err());
            }
            assert_eq!(install.commit(|_, _| true)?.len(), 2);
            // A future install may depend on the package with a bad offer.
            let mut next = plan(dir, &["local.prior"])?;
            assert!(next.missing()?.is_empty());
            assert!(next.optional_members()?.is_empty());
        }
        Ok(())
    }

    #[test]
    fn invalid_or_oversized_pack_offers_do_not_prevent_skipping_members() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let names = (0..MAX_PACKAGES)
            .map(|i| format!("local.member{i}"))
            .collect::<Vec<_>>();
        for ids in [
            vec!["local.ok", "../bad"],
            names.iter().map(String::as_str).collect(),
        ] {
            let mut plan = Plan::new(
                dir,
                &[],
                Default::default(),
                pack(dir, "root", "1.0.0", &[], &ids)?,
                "local".into(),
                None,
            )?;
            assert!(plan.optional_members().is_err());
            assert_eq!(plan.testing_paths()?.len(), 1);
        }
        assert!(list(dir)?.is_empty());
        Ok(())
    }

    #[test]
    #[ignore = "uses the public Open VSX registry"]
    fn live_open_vsx_pack() -> Result<()> {
        let item = &crate::registry::search("vscjava.vscode-java-pack", 0)?.items[0];
        let info = crate::registry::details::fetch(item)?;
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let (root, source) = crate::registry::download(item, dir)?;
        let mut plan = Plan::new(dir, &[], Default::default(), root, source, None)?;
        assert!(plan.missing()?.is_empty());
        let ids = plan.optional_members()?;
        assert!(ids.contains(&"redhat.java".to_owned()));
        assert_eq!(
            ids,
            info.members
                .iter()
                .map(|id| id.to_ascii_lowercase())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
        );
        println!(
            "{} {} offers {} optional members",
            item.id,
            item.version,
            ids.len()
        );
        assert_eq!(plan.testing_paths()?.len(), 1);
        assert!(list(dir)?.is_empty());
        Ok(())
    }

    #[test]
    fn disabled_updates_validate_and_preserve_preferences_across_replacement() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let old = stage(dir, "root", "1.0.0", &[])?.install()?;
        let stale = plan(dir, &[])?;
        let disabled = enablement::change(dir, &Default::default(), "local.root", false)?;
        assert!(stale.commit(|_, _| true).is_err());
        assert_eq!(details::manifest(&old)?.version, "1.0.0");
        let mut update = plan(dir, &[])?;
        assert_eq!(update.testing_paths()?.len(), 1);
        update.commit(|id, version| id == "local.root" && version == "2.0.0")?;
        assert_eq!(details::manifest(&old)?.version, "2.0.0");
        assert_eq!(enablement::read(dir)?, disabled);
        Ok(())
    }

    #[test]
    fn cancellation_rejection_and_partial_publish_leave_original_intact() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let old = stage(dir, "root", "1.0.0", &[])?.install()?;
        let before = fs::read(&old)?;
        for scenario in ["cancel", "host", "existing", "collision"] {
            let mut plan = plan(dir, &["local.one", "local.two"])?;
            plan.add(stage(dir, "one", "1.0.0", &[])?, "verified".into())?;
            plan.add(stage(dir, "two", "1.0.0", &[])?, "verified".into())?;
            plan.testing_paths()?;
            match scenario {
                "cancel" => drop(plan),
                "host" => assert!(plan.commit(|id, _| id != "local.two").is_err()),
                "existing" => {
                    let other = stage(dir, "other", "1.0.0", &[])?.install()?;
                    assert!(plan.commit(|_, _| true).is_err());
                    fs::remove_file(other)?;
                }
                _ => {
                    // First dependency is published. The second collides with an
                    // unexpected directory which must not be overwritten.
                    let collision = dir.join("local.two.vsix");
                    fs::create_dir(&collision)?;
                    assert!(plan.commit(|_, _| true).is_err());
                    assert!(collision.is_dir());
                }
            }
            assert_eq!(list(dir)?.as_slice(), std::slice::from_ref(&old));
            assert_eq!(fs::read(&old)?, before);
        }
        Ok(())
    }

    #[test]
    fn dependency_limits_invalid_ids_cycles_and_session_collisions() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        for invalid in [
            "../name",
            "local.",
            "x.y.z",
            "local.root",
            "https://other.org",
        ] {
            assert!(plan(dir, &[invalid])?.missing().is_err());
        }
        let mut cycle = plan(dir, &["local.one"])?;
        cycle.add(stage(dir, "one", "1.0.0", &["local.root"])?, "test".into())?;
        assert!(cycle.missing().is_err());
        let ids = (0..MAX_PACKAGES)
            .map(|i| format!("local.a{i}"))
            .collect::<Vec<_>>();
        let deps = ids.iter().map(String::as_str).collect::<Vec<_>>();
        assert!(plan(dir, &deps)?.missing().is_err());
        let mut deep = plan(dir, &["local.a0"])?;
        for i in 0..MAX_DEPTH {
            deep.add(
                stage(dir, &format!("a{i}"), "1.0.0", &[&ids[i + 1]])?,
                "test".into(),
            )?;
        }
        assert!(deep.missing().is_err());
        let mut session = plan(dir, &["local.session"])?;
        session.session.insert("local.session".to_string());
        assert!(session.missing().is_err());
        assert!(list(dir)?.is_empty());
        Ok(())
    }
}
