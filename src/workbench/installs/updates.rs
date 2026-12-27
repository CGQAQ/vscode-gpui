//! Newer versions of what is on the computer that has the folder.
use super::{
    there::{Load, Old, Way},
    *,
};
use crate::workbench::gallery::updates::Found;
use installed::{channels::Channels, plan::Refused};
use semver::Version;
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

impl Way {
    pub(in crate::workbench) fn is_open(&self) -> bool {
        self.link().is_ok()
    }

    /// Look these IDs and versions up, for the system over there.
    fn look_up(&self, packages: Vec<(String, String)>, channels: &Channels) -> Found {
        let system = match self.target() {
            Ok(system) => system,
            Err(error) => {
                let failed = packages.into_iter();
                let failed = failed.map(|(id, _)| (id, format!("{error:#}")));
                return (HashMap::new(), failed.collect());
            }
        };
        let mut found = HashMap::new();
        let mut failed = vec![];
        for (id, version) in packages {
            let newest = || {
                let current = Version::parse(&version)?;
                registry::versions::newest(&id, &current, channels.previews(&id))
            };
            match registry::on_system(system, newest) {
                Ok(news) => {
                    found.insert(id.to_ascii_lowercase(), news);
                }
                Err(error) => failed.push((id, format!("{error:#}"))),
            }
        }
        (found, failed)
    }

    /// All updates for the other computer. Without a connection there are none.
    pub(super) fn updates(&self, prepare: &impl Prepare) -> Result<Option<Load>> {
        if !self.is_open() {
            return Ok(None);
        }
        let system = self.target()?;
        let dir = tempfile::tempdir()?;
        let plan = registry::on_system(system, || prepare(dir.path(), &[], BTreeSet::new()))?;
        let Some(mut plan) = plan else {
            return Ok(None);
        };
        plan.send_there(&self.known)?;
        Ok(Some(Load {
            plan,
            system,
            _dir: dir,
        }))
    }

    /// Updates that need no answer from the user. The others come back with
    /// the reason. `here` has the IDs on this computer, `present` all.
    pub(in crate::workbench) fn quiet(
        &self,
        old: &BTreeMap<String, Old>,
        present: &BTreeSet<String>,
        here: &BTreeSet<String>,
    ) -> Result<(Option<Load>, Refused)> {
        let system = self.target()?;
        let dir = tempfile::tempdir()?;
        let known = old.iter();
        let known = known.map(|(id, old)| (id.clone(), (old.version.clone(), old.root.clone())));
        let known = known.collect();
        let fetch = |id: &str, dir: &Path| old[id].next.fetch(id, dir).map(Some);
        let (plan, mut left) = registry::on_system(system, || {
            Plan::quiet_there(dir.path(), &known, present, fetch)
        })?;
        let Some(mut plan) = plan else {
            return Ok((None, left));
        };
        plan.send_there(&self.known)?;
        let mut missing = plan.missing()?;
        missing.retain(|id| !here.contains(id));
        if !missing.is_empty() {
            let reason = format!("These extensions are missing: {}", missing.join(", "));
            left.extend(plan.root_ids().map(|id| (id.to_owned(), reason.clone())));
            return Ok((None, left));
        }
        let load = Load {
            plan,
            system,
            _dir: dir,
        };
        Ok((Some(load), left))
    }
}

impl Workbench {
    /// The part of a check that is about the other computer.
    pub(in crate::workbench) fn far_updates_check(
        &self,
    ) -> Option<impl FnOnce(&Channels) -> Found + Send + 'static> {
        let packages = self.far_packages();
        let packages = packages.map(|(id, version, _)| (id.to_owned(), version.to_owned()));
        let packages: Vec<_> = packages.collect();
        let way = self
            .way("", Aim::There)
            .filter(|way| !packages.is_empty() && way.is_open())?;
        Some(move |channels: &Channels| way.look_up(packages, channels))
    }

    /// Check for newer versions of everything, after a question.
    pub(in crate::workbench) fn update_all_extensions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = self.gallery.profile.scope();
        if self.all_installed().next().is_none() {
            let text = format!("No extensions are installed for {scope}.");
            return self.message("info", text, cx);
        }
        let disabled = self.gallery.disabled.clone();
        let own = self.installed.iter();
        let own = own.filter_map(|path| path.file_stem()?.to_str());
        // Another copy hides these, so nobody could test an update.
        let (own, hidden): (Vec<_>, Vec<_>) = own.partition(|id| {
            let known = self.local_info(id);
            known.is_none_or(|ext| ext.root >= self.extension_paths.len() && ext.far.is_none())
        });
        let hidden: BTreeSet<_> = hidden.into_iter().map(str::to_ascii_lowercase).collect();
        let far = self.far_versions();
        let far = match self.way("", Aim::There).is_some_and(|way| way.is_open()) {
            true => far,
            false => BTreeMap::new(),
        };
        let place = self.far_place();
        let line = |id: &str, place: &str| {
            let place = match place {
                "" => String::new(),
                place => format!(" · {place}"),
            };
            match disabled.contains(&id.to_ascii_lowercase()) {
                true => format!("{id}{place} · Disabled"),
                false => format!("{id}{place}"),
            }
        };
        let lines = own.iter().map(|id| line(id, ""));
        let lines = lines.chain(far.keys().map(|id| line(id, &place)));
        let ids = lines.collect::<Vec<_>>().join("\n");
        if ids.is_empty() {
            let text = "Reopen without session overrides to update these extensions.";
            return self.message("info", text, cx);
        }
        let detail = format!(
            "Code GPUI will send these extension IDs from {scope} to Open VSX and download \
             newer compatible versions for review: stable ones, and pre-releases only of \
             extensions that you switched to them. Disabled extensions stay disabled. \
             Nothing is installed until you approve the complete list.\n\n{ids}"
        );
        let question = Question {
            ask: Some(("Check for extension updates?", detail)),
            nothing: "No newer compatible versions found on Open VSX.".to_owned(),
            aim: match far.is_empty() {
                true => Aim::Here,
                false => Aim::Both,
            },
            ..Default::default()
        };
        let channels = self.gallery.channels.clone();
        let folder = self.packages_folder();
        self.prepare_install(
            format!("extensions for {scope}"),
            question,
            move |dir, paths, mut session| {
                if folder.as_deref() != Some(dir) {
                    return Plan::updates_there(dir, &far, |id, current, dir| {
                        registry::versions::update(id, current, channels.previews(id), dir)
                    });
                }
                if paths.is_empty() {
                    return Ok(None);
                }
                session.extend(hidden.iter().cloned());
                Plan::updates(dir, paths, session, &disabled)
            },
            window,
            cx,
        );
    }
}
