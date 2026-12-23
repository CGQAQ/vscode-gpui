//! Which installed extensions have a newer version, and which got one lately.
use super::*;
use std::{collections::HashMap, time::SystemTime};

pub(in crate::workbench) const CHECK: &str = "workbench.extensions.action.checkForUpdates";

/// How long an update stays in the list of recent ones.
const RECENT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

#[derive(Default)]
pub(in crate::workbench) struct Updates {
    /// The newest version of each ID, as the last check found it.
    found: HashMap<String, String>,
    /// When a package replaced another version.
    replaced: HashMap<String, SystemTime>,
    /// Whether the list of updates means anything yet.
    pub checked: bool,
    pub checking: bool,
    task: Option<Task<()>>,
}

fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().ok()?.modified().ok()
}

fn recent(date: SystemTime, now: SystemTime) -> bool {
    now.duration_since(date).is_ok_and(|age| age < RECENT)
}

impl Workbench {
    /// The version that Open VSX had at the last check, if it is newer.
    pub(in crate::workbench) fn newer_version(&self, id: &str) -> Option<&str> {
        let version = self.gallery.updates.found.get(&id.to_ascii_lowercase())?;
        let current = &self.local_info(id)?.version;
        (self.is_installed(id) && crate::installed::plan::newer(version, current))
            .then_some(version)
    }

    pub(in crate::workbench) fn outdated_count(&self) -> usize {
        let ids = self.installed.iter();
        ids.filter_map(|path| path.file_stem()?.to_str())
            .filter(|id| self.newer_version(id).is_some())
            .count()
    }

    pub(super) fn recently_updated(&self, id: &str) -> bool {
        let date = self.gallery.updates.replaced.get(&id.to_ascii_lowercase());
        self.newer_version(id).is_none()
            && date.is_some_and(|date| recent(*date, SystemTime::now()))
    }

    pub(super) fn package_date(&self, id: &str) -> Option<SystemTime> {
        self.installed_package(id).and_then(|path| modified(path))
    }

    /// The kept older versions tell which packages were updated.
    pub(in crate::workbench) fn note_updated_extensions(&mut self) {
        let dir = self.installed.first().and_then(|path| path.parent());
        let ids = dir
            .and_then(|dir| crate::installed::plan::offline::replaced(dir).ok())
            .unwrap_or_default();
        let dated = ids
            .into_iter()
            .filter_map(|id| Some((id.to_ascii_lowercase(), self.package_date(&id)?)));
        self.gallery.updates.replaced = dated.collect();
    }

    /// Ask Open VSX for newer versions. Nothing is downloaded.
    pub(in crate::workbench) fn check_extension_updates(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disable_extensions {
            self.message(
                "info",
                "Reopen without --disable-extensions to check for updates.",
                cx,
            );
            return;
        }
        if self.gallery.updates.checking {
            return;
        }
        let packages = self
            .installed
            .iter()
            .filter_map(|path| {
                let id = path.file_stem()?.to_str()?;
                let known = self.local_info(id);
                // A copy that was loaded for this session hides the package.
                known
                    .is_none_or(|ext| ext.root >= self.extension_paths.len())
                    .then(|| {
                        let version = known.map(|ext| ext.version.clone());
                        (id.to_owned(), version, path.clone())
                    })
            })
            .collect::<Vec<_>>();
        self.gallery.updates.checking = true;
        cx.notify();
        let check = cx.background_spawn(async move {
            let mut found = HashMap::new();
            let mut failed = Vec::new();
            for (id, version, path) in packages {
                let newest = || {
                    let version = match version {
                        Some(version) => version,
                        None => {
                            let paths = [path];
                            crate::installed::details::fetch_with_path(&id, &paths)?
                                .0
                                .version
                        }
                    };
                    let current = semver::Version::parse(&version)?;
                    registry::versions::newest(&id, &current)
                };
                match newest() {
                    Ok(Some(version)) => {
                        found.insert(id.to_ascii_lowercase(), version.to_string());
                    }
                    Ok(None) => {}
                    Err(error) => failed.push(format!("{id}: {error:#}")),
                }
            }
            (found, failed)
        });
        self.gallery.updates.task = Some(cx.spawn_in(window, async move |this, cx| {
            let (found, failed) = check.await;
            let _ = this.update_in(cx, |app, w, cx| {
                let updates = &mut app.gallery.updates;
                updates.found = found;
                updates.checking = false;
                updates.checked = true;
                for line in &failed {
                    app.log(format!("Could not check for updates of {line}"));
                }
                if app.outdated_count() > 0 {
                    app.search_for_extensions("@outdated ", w, cx);
                } else if failed.is_empty() {
                    app.message("info", "All extensions are up to date.", cx);
                }
                if let Some(line) = failed.first() {
                    let more = match failed.len() {
                        1 => String::new(),
                        count => format!(" Output lists {} more.", count - 1),
                    };
                    let text = format!("Could not check for updates of {line}.{more}");
                    app.message("error", text, cx);
                }
                cx.notify();
            });
        }));
    }

    /// Download the version that the last check found, then ask as usual.
    pub(in crate::workbench) fn update_extension(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(version) = self.local_info(id).map(|ext| ext.version.clone()) else {
            return;
        };
        let id = id.to_owned();
        self.install_package(
            id.clone(),
            None,
            move |dir| {
                let current = semver::Version::parse(&version)?;
                registry::versions::update(&id, &current, dir)?.ok_or_else(|| {
                    anyhow::anyhow!("Open VSX has no newer version of {id} any more.")
                })
            },
            window,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_is_recent_for_a_week() {
        let now = SystemTime::now();
        let ago = |days: u64| now - Duration::from_secs(days * 24 * 60 * 60);
        assert!(recent(now, now) && recent(ago(6), now));
        assert!(!recent(ago(7), now) && !recent(ago(90), now));
        // A clock that was set back doesn't make a package recent.
        assert!(!recent(now + Duration::from_secs(60), now));
    }
}
