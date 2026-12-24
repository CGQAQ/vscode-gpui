//! Which installed extensions have a newer version, and which got one lately.
use super::*;
use crate::installed::channels::Wish;
use registry::versions::{Choice, News};
use std::{
    collections::HashMap,
    time::{Instant, SystemTime},
};

pub(in crate::workbench) const CHECK: &str = "workbench.extensions.action.checkForUpdates";
pub(in crate::workbench) const AUTO: &str = "extensions.autoCheckUpdates";

/// Time between two checks that nobody asked for.
const INTERVAL: Duration = Duration::from_secs(12 * 60 * 60);

/// How long an update stays in the list of recent ones.
const RECENT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

#[derive(Default)]
pub(in crate::workbench) struct Updates {
    /// What the last check found out about each ID.
    found: HashMap<String, News>,
    /// When a package replaced another version.
    replaced: HashMap<String, SystemTime>,
    /// Whether the list of updates means anything yet.
    pub checked: bool,
    pub checking: bool,
    again: bool,
    task: Option<Task<()>>,
    watch: Option<Task<()>>,
}

fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().ok()?.modified().ok()
}

fn recent(date: SystemTime, now: SystemTime) -> bool {
    now.duration_since(date).is_ok_and(|age| age < RECENT)
}

/// The next versions to show. An extension that could not be checked keeps
/// what an earlier check found.
fn merged(
    mut old: HashMap<String, News>,
    mut found: HashMap<String, News>,
    failed: &[(String, String)],
) -> HashMap<String, News> {
    for (id, _) in failed {
        if let Some(entry) = old.remove_entry(&id.to_ascii_lowercase()) {
            found.insert(entry.0, entry.1);
        }
    }
    found
}

impl Workbench {
    /// The version that Open VSX had at the last check, if it is newer.
    pub(in crate::workbench) fn newer_version(&self, id: &str) -> Option<String> {
        self.newer_choice(id)
            .map(|choice| choice.version.to_string())
    }

    pub(super) fn newer_choice(&self, id: &str) -> Option<&Choice> {
        let choice = self.news(id)?.update.as_ref()?;
        let current = &self.local_info(id)?.version;
        let newer = crate::installed::plan::newer(&choice.version.to_string(), current);
        // A pre-release may be left from before the user went back.
        let fits = !choice.is_preview() || self.gallery.channels.previews(id);
        (self.is_installed(id) && newer && fits).then_some(choice)
    }

    /// Whether the last check saw a pre-release.
    pub(super) fn previews_found(&self, id: &str) -> bool {
        self.news(id).is_some_and(|news| news.previews)
    }

    fn news(&self, id: &str) -> Option<&News> {
        self.gallery.updates.found.get(&id.to_ascii_lowercase())
    }

    /// Whether the last check said that nobody maintains it any more.
    pub(in crate::workbench) fn is_deprecated(&self, id: &str) -> bool {
        self.news(id).is_some_and(|news| news.deprecated)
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
        self.read_channels();
        self.check_ready_updates();
    }

    /// Check at the start and twice a day, while the user's settings say so.
    /// A workspace can't turn this on, because it sends the installed IDs.
    pub(in crate::workbench) fn watch_extension_updates(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.gallery.updates.watch = Some(cx.spawn_in(window, async move |this, cx| {
            let mut last: Option<Instant> = None;
            let mut metered = false;
            loop {
                let open = this.update_here(cx, |app, w, cx| {
                    if app.is_metered() {
                        metered = true;
                        return;
                    }
                    // What had to wait can go on.
                    if std::mem::take(&mut metered) {
                        app.update_by_itself(w, cx);
                    }
                    let again = std::mem::take(&mut app.gallery.updates.again);
                    if again || app.settings.user[AUTO] != true {
                        last = None;
                    } else if last.is_none_or(|at| at.elapsed() >= INTERVAL)
                        && app.trust.trusted
                        && !app.disable_extensions
                        && !app.installed.is_empty()
                        && !app.gallery.updates.checking
                    {
                        last = Some(Instant::now());
                        app.look_for_updates(true, w, cx);
                    }
                });
                if open.is_err() {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        }));
    }

    /// The next check that nobody has to ask for comes now.
    pub(super) fn check_updates_again(&mut self) {
        self.gallery.updates.again = true;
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
        self.look_for_updates(false, window, cx);
    }

    /// A quiet check only marks extensions. Its errors go to Output.
    fn look_for_updates(&mut self, quiet: bool, window: &mut Window, cx: &mut Context<Self>) {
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
        let channels = self.gallery.channels.clone();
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
                    registry::versions::newest(&id, &current, channels.previews(&id))
                };
                match newest() {
                    Ok(news) => {
                        found.insert(id.to_ascii_lowercase(), news);
                    }
                    Err(error) => failed.push((id, format!("{error:#}"))),
                }
            }
            (found, failed)
        });
        self.gallery.updates.task = Some(cx.spawn_in(window, async move |this, cx| {
            let (found, failed) = check.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let updates = &mut app.gallery.updates;
                updates.found = merged(std::mem::take(&mut updates.found), found, &failed);
                updates.checking = false;
                updates.checked = true;
                for (id, error) in &failed {
                    app.log(format!("Could not check for updates of {id}: {error}"));
                }
                cx.notify();
                app.update_by_itself(w, cx);
                if quiet {
                    return;
                }
                if app.outdated_count() > 0 {
                    app.search_for_extensions("@outdated ", w, cx);
                } else if failed.is_empty() {
                    app.message("info", "All extensions are up to date.", cx);
                }
                if let Some((id, error)) = failed.first() {
                    let more = match failed.len() {
                        1 => String::new(),
                        count => format!(" Output lists {} more.", count - 1),
                    };
                    let text = format!("Could not check for updates of {id}: {error}.{more}");
                    app.message("error", text, cx);
                }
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
        let previews = self.gallery.channels.previews(&id);
        self.install_package(
            id.clone(),
            None,
            Wish::Next,
            move |dir| {
                let current = semver::Version::parse(&version)?;
                registry::versions::update(&id, &current, previews, dir)?.ok_or_else(|| {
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
    fn a_failed_check_keeps_what_was_known() {
        let map = |items: &[(&str, &str)]| {
            let news = |version: &str| News {
                update: Some(Choice {
                    version: version.parse().unwrap(),
                    target: "universal",
                    pre_release: false,
                    published: None,
                }),
                ..Default::default()
            };
            let items = items.iter();
            items
                .map(|(id, version)| (id.to_string(), news(version)))
                .collect::<HashMap<_, _>>()
        };
        let old = map(&[("a.one", "2.0.0"), ("a.two", "2.0.0"), ("a.three", "2.0.0")]);
        let failed = [("A.one".to_owned(), "offline".to_owned())];
        let next = merged(old, map(&[("a.two", "3.0.0")]), &failed);
        assert_eq!(next, map(&[("a.one", "2.0.0"), ("a.two", "3.0.0")]));
    }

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
