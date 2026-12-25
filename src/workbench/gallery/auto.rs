//! Updates that come without a question, for those who ask for them. They
//! only follow a check for updates, and wait until the user restarts the
//! extensions.
use super::*;
use crate::installed::plan::{MAX_PACKAGES, Plan};
use choices::Choices;
use registry::versions::Choice;
use std::collections::{BTreeMap, HashMap};
mod choices;

pub(in crate::workbench) const AUTO_UPDATE: &str = "extensions.autoUpdate";
pub(in crate::workbench) const RESTART: &str = "extensions.autoRestart";
const DELAY: &str = "extensions.autoUpdateDelay";
/// Another window of the app may only get the focus after this one lost it.
const UNSEEN: Duration = Duration::from_secs(1);
pub(in crate::workbench) const ENABLE: &str = "workbench.extensions.action.enableAutoUpdate";
pub(in crate::workbench) const DISABLE: &str = "workbench.extensions.action.disableAutoUpdate";
pub(in crate::workbench) const TOGGLE: &str =
    "workbench.extensions.action.toggleAutoUpdateForExtension";
pub(in crate::workbench) const TOGGLE_PUBLISHER: &str =
    "workbench.extensions.action.toggleAutoUpdatesForPublisher";

const HOUR: i64 = 60 * 60;

#[derive(Default)]
pub(in crate::workbench) struct Auto {
    choices: Choices,
    /// Packages that wait for a restart of the extensions.
    ready: Option<Plan>,
    /// Versions that need the user, or that did not work.
    refused: HashMap<String, String>,
    /// The user closed the message about what is ready.
    pub closed: bool,
    /// The installation that runs is one of these updates.
    applying: bool,
    task: Option<Task<()>>,
    /// Waits until the window is out of sight.
    unseen: Option<Task<()>>,
}

impl Auto {
    pub fn new() -> Self {
        let choices = settings::profile().and_then(|dir| choices::load(&dir));
        Self {
            choices: choices.unwrap_or_default(),
            ..Default::default()
        }
    }

    pub fn is_ready(&self) -> bool {
        self.ready.is_some()
    }

    /// Other versions may be allowed now.
    pub fn recheck(&mut self) {
        self.refused.clear();
        if self.ready.as_ref().is_some_and(|plan| !plan.is_current()) {
            self.ready = None;
        }
    }
}

/// Old values of the setting mean the same as in VS Code.
fn is_on(value: &Value) -> bool {
    *value == true
        || matches!(
            value.as_str(),
            Some("on" | "onlyEnabledExtensions" | "delayed")
        )
}

/// Hours until a version is old enough.
fn hours_left(choice: &Choice, now: i64, delay: f64) -> Option<i64> {
    let age = now - choice.published?;
    let left = (delay * HOUR as f64) as i64 - age;
    // A date in the future says nothing.
    (age >= 0 && left > 0).then(|| (left + HOUR - 1) / HOUR)
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

impl Workbench {
    pub(super) fn auto_updates_on(&self) -> bool {
        is_on(self.settings.personal(AUTO_UPDATE))
    }

    fn update_delay(&self) -> f64 {
        let hours = self.settings.personal(DELAY).as_f64();
        hours.filter(|hours| *hours >= 0.).unwrap_or(12.)
    }

    /// Whether this extension updates itself.
    pub(in crate::workbench) fn updates_itself(&self, id: &str) -> bool {
        let on = self.auto_updates_on();
        let kept = on && (self.gallery.channels.pinned(id) || self.explicitly_disabled(id));
        self.is_installed(id) && !kept && self.gallery.auto.choices.wants(on, id)
    }

    /// The version that waits for a restart of the extensions.
    pub(in crate::workbench) fn ready_version(&self, id: &str) -> Option<&str> {
        self.gallery.auto.ready.as_ref()?.staged_version(id)
    }

    /// What is ready: ID, installed version and next version.
    pub(in crate::workbench) fn ready_updates(&self) -> Vec<(String, String, String)> {
        let plan = self.gallery.auto.ready.as_ref();
        plan.map(Plan::changes).unwrap_or_default()
    }

    /// For how many hours an update that comes by itself still has to wait.
    pub(super) fn hours_to_wait(&self, id: &str) -> Option<i64> {
        let choice = self.newer_choice(id).filter(|_| self.updates_itself(id))?;
        hours_left(choice, now(), self.update_delay())
    }

    /// When an update comes by itself, for the card of its row.
    pub(in crate::workbench) fn update_time(&self, id: &str) -> Option<String> {
        if let Some(version) = self.ready_version(id) {
            return Some(format!(
                "Restart the extensions to update to version {version}."
            ));
        }
        let hours = match self.hours_to_wait(id)? {
            1 => "hour".to_owned(),
            hours => format!("{hours} hours"),
        };
        Some(format!(
            "It updates itself after a check in {hours}, because this version is new."
        ))
    }

    /// Fetch the updates that the last check found, for extensions that
    /// update themselves. Without the user's choice this does nothing.
    pub(super) fn update_by_itself(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.gallery.auto.task.is_some()
            || self.gallery.installing.is_some()
            || self.gallery.pending_install.is_some()
            || self.gallery.review_profile
            || self.disable_extensions
            || !self.trust.trusted
            || self.is_metered()
        {
            return;
        }
        self.recall_choices();
        let (now, delay) = (now(), self.update_delay());
        let ids = self
            .installed
            .iter()
            .filter_map(|path| path.file_stem()?.to_str());
        let wanted: BTreeMap<_, _> = ids
            .filter_map(|id| {
                let choice = self.newer_choice(id)?;
                let known = self.gallery.auto.refused.get(id);
                let fits = self.updates_itself(id)
                    && !self.is_deprecated(id)
                    && known.is_none_or(|version| *version != choice.version.to_string())
                    && hours_left(choice, now, delay).is_none();
                fits.then(|| (id.to_ascii_lowercase(), choice.clone()))
            })
            .take(MAX_PACKAGES)
            .collect();
        let done = (wanted.iter())
            .all(|(id, choice)| self.ready_version(id) == Some(&*choice.version.to_string()));
        if done {
            return;
        }
        let project = self.workspace.project.clone();
        let profile = self.gallery.profile.clone();
        let paths = self.installed.clone();
        let session = self.session_ids();
        let disabled = self.gallery.disabled.clone();
        let versions = wanted.iter();
        let versions: HashMap<_, _> = versions
            .map(|(id, choice)| (id.clone(), choice.version.to_string()))
            .collect();
        let fetch = cx.background_spawn(async move {
            let dir = profile.checked_dir(&project.profile()?)?;
            let fetch = |id: &str, _: &semver::Version, dir: &Path| {
                let choice = wanted.get(id);
                choice.map(|choice| choice.fetch(id, dir)).transpose()
            };
            let (plan, mut left) = Plan::quiet(&dir, &paths, session, &disabled, fetch)?;
            let Some(mut plan) = plan else {
                return Ok((None, left));
            };
            let missing = plan.missing()?;
            if missing.is_empty() {
                return Ok((Some(plan), left));
            }
            let reason = format!("These extensions are missing: {}", missing.join(", "));
            left.extend((plan.root_ids()).map(|id| (id.to_owned(), reason.clone())));
            Ok::<_, anyhow::Error>((None, left))
        });
        self.gallery.auto.task = Some(cx.spawn_in(w, async move |this, cx| {
            let result = fetch.await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.gallery.auto.task = None;
                match result {
                    Ok((plan, left)) => {
                        for (id, reason) in left {
                            app.log(format!("{id} did not update itself. {reason}"));
                            if let Some(version) = versions.get(&id) {
                                app.gallery.auto.refused.insert(id, version.clone());
                            }
                        }
                        // Somebody may have changed the packages meanwhile.
                        if let Some(plan) = plan.filter(Plan::is_current) {
                            app.gallery.auto.ready = Some(plan);
                            app.gallery.auto.closed = false;
                            let seen = app.is_in_use(w);
                            app.restart_unseen(seen, w, cx);
                        }
                    }
                    Err(error) => app.log(format!("Extensions did not update. {error:#}")),
                }
                cx.notify();
            });
        }));
    }

    /// Restart the extensions with the versions that are ready.
    pub(in crate::workbench) fn apply_updates(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.gallery.installing.is_some() || !self.can_restart_host(cx) {
            return;
        }
        let Some(plan) = self.gallery.auto.ready.take() else {
            return;
        };
        self.gallery.auto.applying = true;
        if let Err(error) = self.test_install(plan, w, cx) {
            self.gallery.auto.applying = false;
            let text = format!("Could not update the extensions. {error:#}");
            self.message("error", text, cx);
        }
    }

    /// Whether updates start by themselves as soon as the user looks elsewhere.
    pub(in crate::workbench) fn restarts_itself(&self) -> bool {
        self.settings.get(RESTART, "") == true
            && self.trust.trusted
            && self.gallery.installing.is_none()
            && self.hindrance().is_none()
            && !self.has_extension_terminals()
    }

    /// Use what is ready when nobody looks at the window.
    pub(in crate::workbench) fn watch_for_restart(w: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_activation(w, |app, w, cx| {
            if w.is_window_active() || !app.gallery.auto.is_ready() {
                app.gallery.auto.unseen = None;
                return;
            }
            app.gallery.auto.unseen = Some(cx.spawn_in(w, async move |this, cx| {
                cx.background_executor().timer(UNSEEN).await;
                let _ = this.update_here(cx, |app, w, cx| {
                    let seen = app.is_in_use(w);
                    app.restart_unseen(seen, w, cx);
                });
            }));
        })
        .detach();
    }

    pub(in crate::workbench) fn restart_unseen(
        &mut self,
        seen: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !seen && self.gallery.auto.is_ready() && self.restarts_itself() {
            self.apply_updates(w, cx);
        }
    }

    /// An installation has ended. True if it was an update of this kind.
    pub(in crate::workbench) fn updated_itself(
        &mut self,
        changes: Vec<(String, String, String)>,
        worked: bool,
    ) -> bool {
        let applied = std::mem::take(&mut self.gallery.auto.applying);
        if applied && !worked {
            let refused = changes.into_iter().map(|(id, _, version)| (id, version));
            self.gallery.auto.refused.extend(refused);
        }
        applied
    }

    /// Forget packages that no longer fit what is installed.
    pub(in crate::workbench) fn check_ready_updates(&mut self) {
        let ready = &mut self.gallery.auto.ready;
        if ready.as_ref().is_some_and(|plan| !plan.is_current()) {
            *ready = None;
        }
    }

    /// Unused packages must not stay on the disk.
    pub(in crate::workbench) fn drop_ready_updates(&mut self) {
        self.gallery.auto.task = None;
        self.gallery.auto.ready = None;
    }

    fn recall_choices(&mut self) {
        if let Ok(choices) = settings::profile().and_then(|dir| choices::load(&dir)) {
            self.gallery.auto.choices = choices;
        }
    }

    fn keep_choices(&mut self, change: impl FnOnce(&mut Choices), cx: &mut Context<Self>) -> bool {
        match settings::profile().and_then(|dir| choices::change(&dir, change)) {
            Ok(choices) => {
                self.gallery.auto.choices = choices;
                cx.notify();
                true
            }
            Err(error) => {
                let text = format!("Could not save which extensions update. {error:#}");
                self.message("error", text, cx);
                false
            }
        }
    }

    /// Whether the page of an extension has a box for this.
    pub(in crate::workbench) fn can_choose_updates(&self, id: &str) -> bool {
        self.is_installed(id)
            && self.refusal(id).is_none()
            && !(self.auto_updates_on() && self.explicitly_disabled(id))
    }

    /// Entries of the menu of an extension: command, title, whether it is on
    /// and whether it can change.
    pub(super) fn update_choices(
        &mut self,
        id: &str,
    ) -> Vec<(&'static str, &'static str, bool, bool)> {
        if !self.is_installed(id) {
            return vec![];
        }
        self.recall_choices();
        let on = self.auto_updates_on();
        let usable = !on || !self.explicitly_disabled(id);
        let mut rows = vec![(TOGGLE, "Auto Update", self.updates_itself(id), usable)];
        if !on {
            let publisher = id.split_once('.').map_or(id, |parts| parts.0);
            let follows = self.gallery.auto.choices.follows(publisher);
            let title = "Auto Update All (From Publisher)";
            rows.push((TOGGLE_PUBLISHER, title, follows, true));
        }
        rows
    }

    pub(super) fn toggle_auto_update(
        &mut self,
        command: &str,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let choices = self.update_choices(id).into_iter();
        let mut choices = choices.filter(|(own, _, _, usable)| *own == command && *usable);
        let Some((_, _, wanted, _)) = choices.next() else {
            return;
        };
        let (on, wanted) = (self.auto_updates_on(), !wanted);
        let publisher = id.split_once('.').map_or(id, |parts| parts.0);
        let saved = self.keep_choices(
            |choices| match command {
                TOGGLE => choices.choose(on, id, wanted),
                _ => choices.follow(publisher, wanted),
            },
            cx,
        );
        if !saved {
            return;
        }
        if wanted && command == TOGGLE && self.gallery.channels.pinned(id) {
            self.change_channels(|all| all.unpin(id), cx);
        }
        let name = match command {
            TOGGLE => self.local_info(id).map_or(id, |ext| &ext.name).to_owned(),
            _ => format!("all extensions of {publisher}"),
        };
        let state = if wanted { "Enabled" } else { "Disabled" };
        let after = match wanted && !self.gallery.updates.checked {
            true => " They start after a check for updates.",
            false => "",
        };
        let text = format!("{state} automatic updates of {name}.{after}");
        self.message("info", text, cx);
        if wanted {
            self.update_by_itself(w, cx);
        }
    }

    /// Whether the palette offers one of the two commands for all.
    pub(in crate::workbench) fn auto_update_hidden(&self, id: &str) -> bool {
        (id == ENABLE && self.auto_updates_on()) || (id == DISABLE && !self.auto_updates_on())
    }

    /// Ask, and then let all extensions update themselves or none.
    pub(super) fn set_auto_updates(&mut self, on: bool, w: &mut Window, cx: &mut Context<Self>) {
        if on == self.auto_updates_on() {
            return;
        }
        if let Err(error) = self.require_free(AUTO_UPDATE) {
            return self.message("error", error.to_string(), cx);
        }
        let (title, button) = match on {
            true => (
                "Do you want to enable auto update for extensions?",
                "Enable",
            ),
            false => (
                "Do you want to disable auto update for extensions?",
                "Disable",
            ),
        };
        let mut detail =
            "This will reset any auto update settings you have set for individual extensions."
                .to_owned();
        if on {
            detail += " Signed updates of enabled extensions are then downloaded from Open VSX \
                       after each check for updates, and run after you restart the extensions.";
        }
        let buttons = ["Cancel", button];
        let prompt = w.ask(PromptLevel::Info, title, Some(&detail), &buttons, cx);
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(prompt.await, Ok(1)) {
                return;
            }
            let _ = this.update_here(cx, |app, w, cx| {
                let value = json!(if on { "on" } else { "off" });
                if let Err(error) = app.write_preference(false, AUTO_UPDATE, value, cx) {
                    let text = format!("Could not update preferences. {error:#}");
                    return app.message("error", text, cx);
                }
                if app.keep_choices(Choices::reset, cx) && on {
                    let ids = app.installed.iter();
                    let ids: Vec<_> = ids
                        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
                        .collect();
                    app.change_channels(|all| ids.iter().for_each(|id| all.unpin(id)), cx);
                    app.update_by_itself(w, cx);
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
    fn a_new_version_waits_for_the_hours_of_the_setting() {
        let mut choice = Choice {
            version: semver::Version::new(2, 0, 0),
            target: "universal",
            pre_release: false,
            published: Some(100 * HOUR),
        };
        let left = |choice: &Choice, now, delay| hours_left(choice, now * HOUR, delay);
        assert_eq!(left(&choice, 100, 12.), Some(12));
        assert_eq!(left(&choice, 111, 11.5), Some(1));
        assert_eq!(left(&choice, 112, 12.), None);
        assert_eq!(left(&choice, 100, 0.), None);
        assert_eq!(left(&choice, 90, 12.), None, "The clock is wrong");
        choice.published = None;
        assert_eq!(left(&choice, 100, 12.), None);
    }

    #[test]
    fn only_the_user_turns_updates_on() {
        for value in [json!("on"), json!(true), json!("onlyEnabledExtensions")] {
            assert!(is_on(&value));
        }
        for value in [
            json!("off"),
            json!(false),
            json!("onlySelectedExtensions"),
            json!(1),
            Value::Null,
        ] {
            assert!(!is_on(&value));
        }
    }
}
