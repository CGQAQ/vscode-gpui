//! Explicit native review for named, shared extension installations.
use super::*;
use installed::profiles::{self, DEFAULT, Review, Source};

pub(in crate::workbench) const PROFILES: &str = "codeGPUI.extensions.switchProfile";

impl Workbench {
    fn profile_action_allowed(&mut self, cx: &mut Context<Self>) -> bool {
        if self.disable_extensions {
            self.message(
                "info",
                "Reopen without --disable-extensions to manage extension profiles.",
                cx,
            );
            return false;
        }
        if self.gallery.installing.is_some() || self.folder_changes.pending {
            self.message(
                "info",
                "Finish the extension or workspace change first.",
                cx,
            );
            return false;
        }
        self.can_restart_host(cx)
    }

    pub(in crate::workbench) fn choose_extension_profile(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .profiles
            .has_own(crate::workbench::profiles::Part::Extensions)
        {
            let id = self.profiles.id().to_owned();
            self.show_profiles(Some(id), w, cx);
            let text = "This profile has its own extensions. Choose Default beside Extensions to use those of the folder.";
            return self.message("info", text, cx);
        }
        if !self.profile_action_allowed(cx) {
            return;
        }
        let names = self
            .workspace
            .project
            .profile()
            .and_then(|path| profiles::names(&path));
        match names {
            Ok(names) => self.pick(Picker::ExtensionProfiles(names), w, cx),
            Err(error) => {
                self.message(
                    "error",
                    format!("Cannot list extension profiles. {error:#}"),
                    cx,
                );
                // A broken shared catalogue must not prevent returning to local installs.
                self.pick(Picker::ExtensionProfiles(vec![]), w, cx);
            }
        }
    }

    pub(in crate::workbench) fn review_profile(
        &mut self,
        source: Source,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.profile_action_allowed(cx) {
            return;
        }
        let project = self.workspace.project.clone();
        let workspace = project.description();
        let current = self.gallery.profile.clone();
        let task = cx.background_spawn(async move {
            let root = project.profile()?;
            let review = Review::prepare(&root, &current, source)?;
            Ok::<_, anyhow::Error>((root, review, current))
        });
        self.gallery.installing = Some("extension profile".into());
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result: Result<_> = async {
                let (root, review, previous) = task.await?;
                let name = review.next.name().unwrap_or(DEFAULT);
                let scope = if review.next.name().is_some() {
                    "This profile shares packages and enablement across workspaces. \
                     Changes made elsewhere require fresh approval here."
                } else {
                    "This restores the original packages and enablement for this workspace."
                };
                let details = format!(
                    "{workspace}\n\n{}\n\n{scope} Enabled extensions can run code as your user \
                     when this trusted workspace opens. Trust decisions stay with each workspace. \
                     Switching restarts the extension host and closes its panels and terminals.",
                    review.snapshot.summary()
                );
                let prompt = cx.update(|w, cx| {
                    w.ask(
                        PromptLevel::Warning,
                        &format!("Use extension profile “{name}”?"),
                        Some(&details),
                        &["Cancel", "Approve and Switch"],
                        cx,
                    )
                })?;
                Ok(matches!(prompt.await, Ok(1)).then_some((root, review, previous)))
            }
            .await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.gallery.installing = None;
                let applied = result.and_then(|choice| {
                    if let Some((root, review, previous)) = choice
                        && app.profile_action_allowed(cx)
                    {
                        ensure!(
                            app.workspace.project.profile()? == root
                                && app.gallery.profile == previous,
                            "Workspace or selected profile changed during review"
                        );
                        app.activate_profile(&root, review, w, cx)?;
                    }
                    Ok(())
                });
                if let Err(error) = applied {
                    app.message(
                        "error",
                        format!("Cannot switch extension profiles. {error:#}"),
                        cx,
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn activate_profile(
        &mut self,
        workspace: &Path,
        mut review: Review,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let previous = self.gallery.profile.clone();
        let _lock = previous.lock(workspace)?;
        let (packages, _) = review.publish(workspace)?;
        previous.replace(workspace, &review.next)?;
        self.gallery.profile = review.next;
        let old = std::mem::replace(&mut self.installed, packages);
        let stale = self.gallery.review_profile;
        self.gallery.review_profile = false;
        if !self.start_verified_host(Some(&review.snapshot), w, cx) {
            self.installed = old;
            self.gallery.review_profile = stale;
            let requested = std::mem::replace(&mut self.gallery.profile, previous);
            requested.replace(workspace, &self.gallery.profile)?;
            anyhow::bail!(
                "The new extension host could not start. Kept the original installations."
            );
        }
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| matches!(tab,Tab::Extension(page) if page.local))
        {
            self.close(index, w, cx);
        }
        self.show_side(Sidebar::Extensions, w, cx);
        self.message(
            "info",
            format!(
                "Using extension profile “{}”.",
                self.gallery.profile.name().unwrap_or(DEFAULT)
            ),
            cx,
        );
        Ok(())
    }
}
