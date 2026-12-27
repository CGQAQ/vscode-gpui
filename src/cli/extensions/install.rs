//! Installs and updates extensions as the command line of VS Code does it: it
//! asks nothing, installs what an extension needs, and refuses packages with a
//! wrong signature. What a window would ask about is said instead.
use super::{
    Run,
    place::{Package, Place, Source, Store},
    registry::{Found, Registry, Want},
};
use crate::{
    installed::{
        self, Staged,
        channels::{self, Wish},
        plan::{Plan, VersionTarget, newer},
    },
    registry::versions::{self, Choice},
    workbench::{review_publishers, trust_publishers},
};
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use semver::Version;
use std::{
    collections::{BTreeSet, VecDeque},
    ffi::{OsStr, OsString},
    path::Path,
    thread,
};

/// How many questions the registry gets at once.
const AT_ONCE: usize = 6;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Options {
    pub previews: bool,
    pub force: bool,
}

/// Something to install that isn't a file.
#[derive(Clone, Debug, PartialEq)]
struct Asked {
    id: String,
    version: Option<String>,
    previews: bool,
}

impl Asked {
    fn read(name: &str, previews: bool) -> Self {
        let parts = name.rsplit_once('@').filter(|(id, version)| {
            let number = version.split_once('-').map_or(*version, |parts| parts.0);
            let mut parts = number.split('.');
            let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            let exact = parts.clone().count() == 3 && parts.all(digits);
            id.contains('.') && (exact || *version == "prerelease")
        });
        let (id, version) = match parts {
            Some((id, "prerelease")) => (id, None),
            Some((id, version)) => (id, Some(version.to_owned())),
            None => (name, None),
        };
        Self {
            id: id.to_lowercase(),
            version,
            previews: previews || parts.is_some_and(|parts| parts.1 == "prerelease"),
        }
    }

    fn name(&self) -> String {
        match &self.version {
            Some(version) => format!("{}@{version}", self.id),
            None => self.id.clone(),
        }
    }
}

pub(super) fn is_file(name: &OsStr) -> bool {
    let extension = Path::new(name).extension();
    extension.is_some_and(|extension| extension.eq_ignore_ascii_case("vsix"))
}

pub(super) fn not_found(name: &str) -> String {
    format!("Extension '{name}' not found.\n{}", super::USE_ID)
}

/// Why nothing of what the registry has can be installed.
fn refusal(found: &Found, id: &str) -> String {
    match found {
        Found::NoRelease => format!(
            "Can't install release version of '{id}' extension because it has no release version."
        ),
        _ => format!(
            "Can't install '{id}' extension because it is not compatible with the current version of Code GPUI, which is like VS Code {}.",
            versions::editor()
        ),
    }
}

impl<R: Registry, S: Store> Run<'_, R, S> {
    /// False if something could not be installed. The errors are printed.
    pub fn install(&mut self, names: &[OsString], options: Options) -> Result<bool> {
        self.info(match self.place.computer() {
            Some(place) => format!("Installing extensions on {place}..."),
            None => "Installing extensions...".to_owned(),
        });
        let _lock = self.place.hold()?;
        let mut failed = vec![];
        let (files, ids): (Vec<_>, Vec<_>) = names.iter().partition(|name| is_file(name));
        for file in files {
            let source = self.place.open(file);
            let name = match &source {
                Ok(source) => source.shown.clone(),
                Err(_) => file.to_string_lossy().into_owned(),
            };
            let done = source.and_then(|source| self.install_file(&source, options.force));
            if let Err(error) = done {
                self.error(format!("{error:#}"));
                failed.push(name);
            }
        }
        for name in ids {
            let asked = Asked::read(&name.to_string_lossy(), options.previews);
            match self.install_asked(&asked, options.force) {
                Ok(true) => {}
                Ok(false) => failed.push(asked.id),
                Err(error) => {
                    let text = format!("Error while installing extension {}: {error:#}", asked.id);
                    self.error(text);
                    failed.push(asked.id);
                }
            }
        }
        if self.news {
            // The window says this in its question.
            self.info("Extensions can run as your user in every folder that you trust.");
        }
        if !failed.is_empty() {
            let text = format!("Failed Installing Extensions: {}", failed.join(", "));
            self.error(text);
        }
        Ok(failed.is_empty())
    }

    fn install_file(&mut self, Source { file, shown }: &Source, force: bool) -> Result<()> {
        let name = Path::new(shown).file_name().unwrap_or_default();
        let name = name.to_string_lossy();
        let dir = self.place.create()?;
        let staged =
            installed::stage(file, &dir).with_context(|| format!("Cannot install {shown}"))?;
        if self.refuses(&staged)? {
            return Ok(());
        }
        if let Some(own) = self.installed(&staged.id)?
            && !force
            && newer(&own.version, &staged.version)
        {
            self.info(format!(
                "A newer version of extension '{}' v{} is already installed. Use '--force' option to downgrade to older version.",
                own.id, own.version
            ));
            return Ok(());
        }
        ensure!(
            versions::fits(&staged.engine),
            "Unable to install extension '{}' as it is not compatible with VS Code '{}'.",
            staged.id,
            versions::editor()
        );
        let previews = staged.version.contains('-');
        // As in VS Code, a file stays until the user updates it.
        let members = self.put(staged, Wish::Exactly(previews), previews)?.1;
        self.info(format!("Extension '{name}' was successfully installed."));
        self.install_members(members, previews)
    }

    /// Whether a package can't run there. That is printed.
    fn refuses(&mut self, staged: &Staged) -> Result<bool> {
        let reason = self.place.refuses(staged)?;
        reason.iter().for_each(|reason| self.info(reason));
        Ok(reason.is_some())
    }

    /// False if the registry has nothing to install. That is printed.
    fn install_asked(&mut self, asked: &Asked, force: bool) -> Result<bool> {
        let Asked { id, version, .. } = asked;
        let own = self.installed(id)?;
        let built_in = self.place.built_in(id);
        if let Some(version) = built_in.filter(|_| own.is_none()) {
            self.info(format!(
                "Extension '{id}' v{version} is a built-in extension and not allowed to be updated."
            ));
            return Ok(true);
        }
        if let Some(own) = &own {
            if version.is_none() && !force {
                self.info(format!(
                    "Extension '{id}' v{} is already installed. Use '--force' option to update to latest version or provide '@<version>' to install a specific version, for example: '{id}@1.2.3'.",
                    own.version
                ));
                return Ok(true);
            }
            if version.as_ref() == Some(&own.version) {
                self.info(format!(
                    "Extension '{}' is already installed.",
                    asked.name()
                ));
                return Ok(true);
            }
        }
        let want = match version.as_deref().map(Version::parse) {
            None => Want::Newest {
                previews: asked.previews,
            },
            Some(Ok(version)) => Want::Exactly(version),
            Some(Err(_)) => {
                self.error(not_found(&asked.name()));
                return Ok(false);
            }
        };
        let choice = match self.registry.find(id, &want)? {
            Found::Version(choice) => choice,
            Found::Nothing => {
                self.error(not_found(&asked.name()));
                return Ok(false);
            }
            other => bail!(refusal(&other, id)),
        };
        if let Some(own) = &own {
            if choice.version.to_string() == own.version {
                self.info(format!(
                    "Extension '{}' is already installed.",
                    asked.name()
                ));
                return Ok(true);
            }
            self.info(format!(
                "Updating the extension '{id}' to the version {}",
                choice.version
            ));
        }
        self.info(match version {
            Some(version) => format!("Installing extension '{id}' v{version}..."),
            None => format!("Installing extension '{id}'..."),
        });
        let wish = match (version, asked.previews) {
            (Some(_), _) => Wish::Exactly(choice.is_preview()),
            (None, true) => Wish::PreReleases,
            (None, false) => Wish::Releases,
        };
        self.get(id, &choice, wish, asked.previews)?;
        Ok(true)
    }

    /// Download and install an extension with everything that belongs to it.
    fn get(&mut self, id: &str, choice: &Choice, wish: Wish, previews: bool) -> Result<()> {
        let dir = self.place.create()?;
        let staged = self.registry.fetch(id, choice, &dir)?;
        if self.refuses(&staged)? {
            return Ok(());
        }
        let (done, members) = self.put(staged, wish, previews)?;
        self.done(&done, "installed");
        self.install_members(members, previews)
    }

    fn done(&mut self, done: &[Package], how: &str) {
        for package in done {
            self.info(format!(
                "Extension '{}' v{} was successfully {how}.",
                package.id, package.version
            ));
        }
    }

    /// Install a package and those that it needs. Tells what was installed,
    /// and which members of its pack are not there.
    fn put(
        &mut self,
        staged: Staged,
        wish: Wish,
        previews: bool,
    ) -> Result<(Vec<Package>, Vec<String>)> {
        let dir = self.place.create()?;
        let paths = installed::list(&dir)?;
        let id = staged.id.clone();
        // A member that the user removed doesn't come back with an update.
        let before = self.installed(&id)?;
        // One on another computer isn't in this folder.
        let own = before.as_ref().map(|package| &*package.path);
        let own = own.filter(|_| self.place.computer().is_none());
        let target = VersionTarget::capture(&dir, &id, own)?.or_again();
        let selection = Some((target, staged.version.clone()));
        let session = BTreeSet::new();
        let mut plan = Plan::new(&dir, &paths, session, staged, String::new(), selection)?;
        plan.wish = wish;
        self.place.prepare(&mut plan)?;
        loop {
            let missing = plan.missing()?;
            if missing.is_empty() {
                break;
            }
            self.info(format!(
                "Extension '{id}' needs these extensions, which are installed too: {}",
                missing.join(", ")
            ));
            let registry = self.registry;
            plan.download_with(&missing, |id, dir| {
                match registry.find(id, &Want::Newest { previews })? {
                    Found::Version(choice) => {
                        Ok((registry.fetch(id, &choice, dir)?, String::new()))
                    }
                    Found::Nothing => Err(anyhow!("Extension '{id}' not found.")),
                    other => Err(anyhow!(refusal(&other, id))),
                }
            })?;
        }
        for new in plan.packages() {
            ensure!(versions::fits(&new.engine), refusal(&Found::Unfit, &new.id));
        }
        let publishers = plan.publishers();
        for line in review_publishers(&publishers).1.lines() {
            if !line.is_empty() {
                self.info(line);
            }
        }
        // A broken list of a pack is no reason to leave the extension out.
        let mut members = plan.members().unwrap_or_default();
        members.retain(|id| {
            let mut old = before.iter().flat_map(|package| &package.pack);
            !old.any(|own| own.eq_ignore_ascii_case(id))
        });
        let mut done: Vec<_> = plan.packages().map(|new| new.id.clone()).collect();
        // Those that it needs come first.
        done.reverse();
        self.news |= plan.update_count() < done.len();
        self.place.commit(plan)?;
        if let Err(error) = trust_publishers(publishers) {
            self.error(format!("Cannot save trusted publishers. {error:#}"));
        }
        let all = self.packages()?;
        let done = (done.iter()).filter_map(|id| all.iter().find(|own| own.is(id)).cloned());
        Ok((done.collect(), members))
    }

    /// The members of a pack, one after another. One that isn't there or
    /// doesn't fit is left out, as in VS Code.
    fn install_members(&mut self, members: Vec<String>, previews: bool) -> Result<()> {
        let mut next = VecDeque::from(members);
        let mut seen = BTreeSet::new();
        while let Some(id) = next.pop_front() {
            if !seen.insert(id.clone()) || self.installed(&id)?.is_some() {
                continue;
            }
            let choice = match self.registry.find(&id, &Want::Newest { previews })? {
                Found::Version(choice) => choice,
                Found::Nothing => {
                    self.info(format!("Skipping '{id}' of the pack. It was not found."));
                    continue;
                }
                other => {
                    let text = refusal(&other, &id);
                    self.info(format!("Skipping '{id}' of the pack. {text}"));
                    continue;
                }
            };
            self.info(format!("Installing extension '{id}'..."));
            let dir = self.place.create()?;
            let staged = self.registry.fetch(&id, &choice, &dir)?;
            if self.refuses(&staged)? {
                continue;
            }
            let wish = if previews {
                Wish::PreReleases
            } else {
                Wish::Next
            };
            let (done, more) = self.put(staged, wish, previews)?;
            self.done(&done, "installed");
            next.extend(more);
        }
        Ok(())
    }
}

impl<R: Registry> Run<'_, R, Place> {
    pub fn update(&mut self) -> Result<()> {
        let _lock = self.place.hold()?;
        let channels = channels::read(&self.place.folder()?)?;
        let mut old: Vec<_> = (self.packages()?.into_iter())
            .filter_map(|own| {
                Some((
                    own.id.to_ascii_lowercase(),
                    Version::parse(&own.version).ok()?,
                ))
            })
            .collect();
        let mut news = vec![];
        let registry = self.registry;
        while !old.is_empty() {
            let some: Vec<_> = old.drain(..old.len().min(AT_ONCE)).collect();
            let found = thread::scope(|scope| {
                let ask = |(id, version): (String, Version)| {
                    let previews = channels.previews(&id);
                    scope.spawn(move || {
                        let found = registry.find(&id, &Want::Newest { previews });
                        found.map(|found| match found {
                            Found::Version(new) if new.version.cmp_precedence(&version).is_gt() => {
                                Some((id, new, previews))
                            }
                            _ => None,
                        })
                    })
                };
                let asked: Vec<_> = some.into_iter().map(ask).collect();
                let answers = asked.into_iter().map(|answer| answer.join().unwrap());
                answers.collect::<Result<Vec<_>>>()
            })?;
            news.extend(found.into_iter().flatten());
        }
        if news.is_empty() {
            self.info("No extension to update");
            return Ok(());
        }
        let ids: Vec<_> = news.iter().map(|(id, ..)| &**id).collect();
        self.info(format!("Updating extensions: {}", ids.join(", ")));
        for (id, choice, previews) in news {
            if let Err(error) = self.update_one(&id, &choice, previews) {
                let text = format!("Error while updating extension {id}: {error:#}");
                self.error(text);
            }
        }
        Ok(())
    }

    fn update_one(&mut self, id: &str, choice: &Choice, previews: bool) -> Result<()> {
        let dir = self.place.create()?;
        let staged = self.registry.fetch(id, choice, &dir)?;
        let (done, members) = self.put(staged, Wish::Next, previews)?;
        self.done(&done, "updated");
        self.install_members(members, previews)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_stands_behind_the_id() {
        let read = |name: &str| {
            let asked = Asked::read(name, false);
            (asked.id, asked.version, asked.previews)
        };
        let id = || "a.b".to_owned();
        assert_eq!(read("A.b"), (id(), None, false));
        assert_eq!(read("a.b@1.2.3"), (id(), Some("1.2.3".to_owned()), false));
        let beta = Some("1.2.3-beta.1".to_owned());
        assert_eq!(read("a.b@1.2.3-beta.1"), (id(), beta, false));
        assert_eq!(read("a.b@prerelease"), (id(), None, true));
        for odd in ["a.b@1.2", "a.b@latest", "ab@1.2.3", "a.b@1.2.x"] {
            assert_eq!(read(odd), (odd.to_owned(), None, false));
        }
        assert!(Asked::read("a.b", true).previews);
        assert!(is_file("C:\\some\\Tool.VSIX".as_ref()) && !is_file("a.vsixx".as_ref()));
    }
}
