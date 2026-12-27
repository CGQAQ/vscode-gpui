//! Which installed extensions have a newer version, and which got one lately.
use super::*;
use crate::installed::channels::Wish;
use installs::there::Aim;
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
/// What a check knows about each ID, and those that it could not check.
pub(in crate::workbench) type Found = (HashMap<String, News>, Vec<(String, String)>);

const RECENT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

#[derive(Default)]
pub(in crate::workbench) struct Updates {
    /// What the last check found out about each ID.
    found: HashMap<String, News>,
    /// The same for what is on the computer that has the folder. It can have
    /// other versions, and its system can need other packages.
    there: HashMap<String, News>,
    /// When a package replaced another version.
    replaced: HashMap<String, SystemTime>,
    /// The same for the other computer, since this window is open.
    replaced_there: HashMap<String, SystemTime>,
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
        self.newer_here(id).or_else(|| self.newer_there(id))
    }

    /// An update for this computer.
    pub(super) fn newer_here(&self, id: &str) -> Option<&Choice> {
        let news = self.gallery.updates.found.get(&id.to_ascii_lowercase())?;
        let own = self.local_info(id).filter(|_| self.is_installed(id))?;
        // Its other copy runs in this window. Nobody uses the one here.
        self.fitting(id, news, &own.version)
            .filter(|_| own.far.is_none())
    }

    /// An update for the computer that has the folder.
    pub(super) fn newer_there(&self, id: &str) -> Option<&Choice> {
        let news = self.gallery.updates.there.get(&id.to_ascii_lowercase())?;
        self.fitting(id, news, self.far_version(id)?)
    }

    fn fitting<'a>(&self, id: &str, news: &'a News, current: &str) -> Option<&'a Choice> {
        let choice = news.update.as_ref()?;
        let newer = crate::installed::plan::newer(&choice.version.to_string(), current);
        // A pre-release may be left from before the user went back.
        let fits = !choice.is_preview() || self.gallery.channels.previews(id);
        (newer && fits).then_some(choice)
    }

    /// Whether the last check saw a pre-release.
    pub(super) fn previews_found(&self, id: &str) -> bool {
        self.news(id).is_some_and(|news| news.previews)
    }

    fn news(&self, id: &str) -> Option<&News> {
        let (updates, id) = (&self.gallery.updates, id.to_ascii_lowercase());
        updates.found.get(&id).or_else(|| updates.there.get(&id))
    }

    /// Everything that the user has installed, on both computers.
    pub(in crate::workbench) fn all_installed(&self) -> impl Iterator<Item = &str> {
        let own = self.installed.iter();
        let own = own.filter_map(|path| path.file_stem()?.to_str());
        let far = self.far_packages().map(|(id, ..)| id);
        own.chain(far.filter(|id| !self.is_installed(id)))
    }

    /// Whether the last check said that nobody maintains it any more.
    pub(in crate::workbench) fn is_deprecated(&self, id: &str) -> bool {
        self.news(id).is_some_and(|news| news.deprecated)
    }

    pub(in crate::workbench) fn outdated_count(&self) -> usize {
        let ids = self.all_installed();
        ids.filter(|id| self.newer_version(id).is_some()).count()
    }

    pub(super) fn recently_updated(&self, id: &str) -> bool {
        let (updates, id) = (&self.gallery.updates, id.to_ascii_lowercase());
        let far = self.far_version(&id).and(updates.replaced_there.get(&id));
        let mut dates = updates.replaced.get(&id).into_iter().chain(far);
        self.newer_version(&id).is_none() && dates.any(|date| recent(*date, SystemTime::now()))
    }

    /// The other computer has these versions now.
    pub(in crate::workbench) fn note_updated_there(&mut self, plan: &crate::installed::plan::Plan) {
        let ids = plan.changes().into_iter().map(|(id, ..)| id);
        let dates = ids.map(|id| (id.to_ascii_lowercase(), SystemTime::now()));
        self.gallery.updates.replaced_there.extend(dates);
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
                        && app.is_trusted()
                        && app.knows_far_extensions()
                        && !app.disable_extensions
                        && app.all_installed().next().is_some()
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
                // A copy that was loaded for this session hides the package,
                // and so does one that runs on the other computer.
                known
                    .is_none_or(|ext| ext.root >= self.extension_paths.len() && ext.far.is_none())
                    .then(|| {
                        let version = known.map(|ext| ext.version.clone());
                        (id.to_owned(), version, path.clone())
                    })
            })
            .collect::<Vec<_>>();
        self.gallery.updates.checking = true;
        let channels = self.gallery.channels.clone();
        let far = self.far_updates_check();
        cx.notify();
        let check = cx.background_spawn(async move {
            let there = far.map(|check| check(&channels)).unwrap_or_default();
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
            (found, failed, there)
        });
        self.gallery.updates.task = Some(cx.spawn_in(window, async move |this, cx| {
            let (found, mut failed, (there, more)) = check.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let updates = &mut app.gallery.updates;
                updates.found = merged(std::mem::take(&mut updates.found), found, &failed);
                updates.there = merged(std::mem::take(&mut updates.there), there, &more);
                failed.extend(more);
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
        let far = self.far_version(id).map(str::to_owned);
        let far = far.filter(|_| self.newer_here(id).is_none());
        let aim = match far {
            Some(_) => Aim::There,
            None => Aim::Usual,
        };
        let version = far.or_else(|| Some(self.local_info(id)?.version.clone()));
        let Some(version) = version else { return };
        let id = id.to_owned();
        let previews = self.gallery.channels.previews(&id);
        let question = installs::Question {
            aim,
            ..Default::default()
        };
        self.install_as(id.clone(), question, Wish::Next, window, cx, move |dir| {
            let current = semver::Version::parse(&version)?;
            let found = registry::versions::update(&id, &current, previews, dir)?;
            let (package, source) = found.ok_or_else(|| {
                anyhow::anyhow!("Open VSX has no newer version of {id} any more.")
            })?;
            Ok(Some((package, source, None)))
        });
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
