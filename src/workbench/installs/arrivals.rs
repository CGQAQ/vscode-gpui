//! New extensions, and those that the user turns on, start while the others
//! run. The extension host can refuse that. Then all of them restart.
use super::*;
use crate::host::Roots;
use crate::installed::enablement;

/// Extensions that the user has turned on. The host has not answered yet.
pub(in crate::workbench) struct TurnedOn {
    ids: Vec<String>,
    /// All that stay off.
    off: enablement::Disabled,
    _timeout: Task<()>,
}

/// What a question says about the extensions that run already.
pub(in crate::workbench) const GO_ON: &str = "Your other extensions keep running. A few kinds of extensions need a restart of the extension host, which closes its panels and terminals.";
pub(in crate::workbench) const RESTARTS: &str =
    "The extension host will restart and close its panels and terminals.";

impl Workbench {
    /// Whether more extensions can start while those here run.
    pub(in crate::workbench) fn takes_extensions(&self) -> bool {
        self.host.as_ref().is_some_and(|host| host.is_ready())
            && !self.disable_extensions
            && self.trust.trusted
            && !self.is_off_disk()
            && self.gallery.profile.approved().is_none()
            && self.gallery.pending_install.is_none()
            && self.gallery.turned_on.is_none()
    }

    /// Whether these packages can start so. An update takes the place of
    /// something that runs, and some are only installed.
    pub(super) fn can_join(&self, plan: &Plan) -> bool {
        let policy = installed::policy::current();
        let off = |id: &str| {
            let id = id.to_ascii_lowercase();
            self.gallery.disabled.contains(&id)
                || self.developer.hidden().contains(&id)
                || crate::cli::session().without.contains(&id)
        };
        self.takes_extensions()
            && plan.update_count() == 0
            && plan.offline_trial().is_none()
            && (plan.arrivals())
                .all(|(id, path)| !off(id) && policy.allowed.refusal_of(path).is_none())
    }

    /// Unpack them, and give them to the extension host that runs.
    pub(super) fn join_packages(
        &mut self,
        paths: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let data = installed::data_for(&self.workspace.root)?;
        let process = self.host.as_ref().and_then(|host| host.process_id());
        cx.spawn_in(w, async move |this, cx| {
            let roots = cx.background_spawn(async move { Roots::open(&data, &paths) });
            let roots = roots.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let same = app.host.as_ref().and_then(|host| host.process_id()) == process;
                if !same || app.gallery.pending_install.is_none() {
                    return;
                }
                let roots = match roots {
                    Ok(roots) => roots,
                    Err(error) => {
                        app.gallery.pending_install = None;
                        app.gallery.installing = None;
                        return app.message("error", format!("Install failed. {error:#}"), cx);
                    }
                };
                for text in roots.problems() {
                    app.log(text);
                }
                let timeout = app.install_timeout(w, cx);
                if let Some(pending) = &mut app.gallery.pending_install {
                    pending._timeout = timeout;
                }
                if let Some(host) = &mut app.host {
                    host.add(roots);
                }
            });
        })
        .detach();
        Ok(())
    }

    /// Start these installed extensions. `off` are all that stay off.
    pub(super) fn turn_on(
        &mut self,
        ids: &[&str],
        off: enablement::Disabled,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.send(json!({"type":"addExtensions", "roots":[], "ids":ids}));
        let timeout = cx.spawn_in(w, async move |this, cx| {
            let limit = Duration::from_secs(30);
            cx.background_executor().timer(limit).await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.restart_for_turned_on(w, cx);
            });
        });
        self.gallery.turned_on = Some(TurnedOn {
            ids: ids.iter().map(|id| (*id).to_owned()).collect(),
            off,
            _timeout: timeout,
        });
    }

    /// They run now.
    pub(in crate::workbench) fn finish_turning_on(&mut self) {
        if let Some(turned) = self.gallery.turned_on.take() {
            self.gallery.disabled = turned.off;
        }
    }

    /// The extension host only takes them at its start.
    pub(in crate::workbench) fn extensions_refused(
        &mut self,
        reason: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(host) = &mut self.host {
            host.drop_added();
        }
        self.log(format!("The extensions have to restart: {reason}."));
        self.restart_for_turned_on(w, cx);
        if let Some(pending) = self.gallery.pending_install.take() {
            self.gallery.installing = None;
            cx.notify();
            if let Err(error) = self.test_with_restart(pending.plan, w, cx) {
                self.message("error", format!("Install failed. {error:#}"), cx);
            }
        }
    }

    /// Returns whether all restarted.
    pub(in crate::workbench) fn restart_for_turned_on(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(turned) = self.gallery.turned_on.take() else {
            return false;
        };
        if self.start_host(w, cx) {
            return true;
        }
        // A message says why they can't restart now, so they stay off.
        let back = || -> Result<()> {
            let workspace = self.workspace.project.profile()?;
            let active = &self.gallery.profile;
            let _binding = active.lock(&workspace)?;
            let (dir, _lock) = active.lock_dir(&workspace)?;
            let ids: Vec<_> = turned.ids.iter().map(String::as_str).collect();
            enablement::change_all(&dir, &turned.off, &ids, false)?;
            Ok(())
        };
        if let Err(error) = back() {
            self.log(format!("{error:#}"));
        }
        cx.notify();
        false
    }
}
