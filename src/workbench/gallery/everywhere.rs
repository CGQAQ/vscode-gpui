//! Extensions that all profiles have, in every folder.
use super::*;
use crate::installed::everywhere;

pub(in crate::workbench) const TOGGLE: &str =
    "workbench.extensions.action.toggleApplyToAllProfiles";
pub(super) const TITLE: &str = "Apply Extension to all Profiles";

impl Workbench {
    pub(in crate::workbench) fn is_everywhere(&self, id: &str) -> bool {
        self.gallery.everywhere.contains(&id.to_ascii_lowercase())
    }

    /// Whose extension it is, for the user.
    pub(in crate::workbench) fn extension_scope(&self, id: &str) -> String {
        match self.is_everywhere(id) {
            true => "all profiles".to_owned(),
            false => self.gallery.profile.scope(),
        }
    }

    pub(super) fn can_be_everywhere(&self, id: &str) -> bool {
        self.gallery.profile.takes_all() && self.is_installed(id)
    }

    /// Bring the packages of this window up to date before it reads them.
    pub(in crate::workbench) fn adopt_extensions(&mut self, workspace: &Path) {
        let adopted = self.gallery.profile.adopt(workspace);
        let all = adopted.and_then(|_| everywhere::ids(workspace));
        match all {
            Ok(ids) => self.gallery.everywhere = ids,
            // The window tries it again in the background.
            Err(error) => self.log(format!("Extensions of all profiles: {error:#}")),
        }
    }

    /// Give an extension to all profiles, or take it back.
    pub(super) fn toggle_everywhere(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.disable_extensions
            || self.gallery.installing.is_some()
            || !self.can_be_everywhere(id)
        {
            return false;
        }
        if self.is_everywhere(id) {
            let mut ids = self.members_of(id);
            ids.extend(self.dependents_of(id));
            ids.retain(|id| self.is_everywhere(id));
            ids.push(id.to_owned());
            self.put_everywhere(ids, false, cx);
            return true;
        }
        let ids = self.needed_with(id);
        let more = match ids.len() {
            1 => String::new(),
            _ => format!("\n\nThis includes:\n{}", ids[1..].join("\n")),
        };
        let name = self.local_info(id).map_or(id, |ext| &ext.name);
        let answer = w.ask(
            PromptLevel::Warning,
            &format!("Apply {name} to all profiles?"),
            Some(&format!(
                "It will run in every folder that you trust, with every profile, in the version \
                 that you have here. Its updates go there too. Other windows ask before they \
                 restart their extensions. Named extension profiles leave it out.{more}"
            )),
            &["Cancel", "Apply to all Profiles"],
            cx,
        );
        let profile = self.gallery.profile.clone();
        cx.spawn_in(w, async move |this, cx| {
            if matches!(answer.await, Ok(1)) {
                let _ = this.update(cx, |app, cx| {
                    if app.gallery.profile == profile {
                        app.put_everywhere(ids, true, cx);
                    }
                });
            }
        })
        .detach();
        true
    }

    fn put_everywhere(&mut self, ids: Vec<String>, on: bool, cx: &mut Context<Self>) {
        let set = self.gallery.profile.clone();
        let project = self.workspace.project.clone();
        let own = ids.clone();
        let change = cx.background_spawn(async move {
            let workspace = project.profile()?;
            let _binding = set.lock(&workspace)?;
            let (dir, _lock) = set.lock_dir(&workspace)?;
            let ids: Vec<_> = own.iter().map(String::as_str).collect();
            match on {
                true => everywhere::share(&workspace, &dir, &ids)?,
                false => everywhere::unshare(&workspace, &dir, &ids)?,
            }
            everywhere::ids(&workspace)
        });
        cx.spawn(async move |this, cx| {
            let changed = change.await;
            let _ = this.update(cx, |app, cx| {
                match changed {
                    Ok(all) => {
                        app.gallery.everywhere = all;
                        if !on {
                            let scope = app.gallery.profile.scope();
                            let text = format!(
                                "{} stays in {scope}, and where it was before. Other windows lose it when their extensions restart.",
                                ids.join(", ")
                            );
                            app.message("info", text, cx);
                        }
                    }
                    Err(error) => {
                        let text = format!("Could not change the extensions of all profiles. {error:#}");
                        app.message("error", text, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// These packages have other versions now, which may need more extensions.
    pub(in crate::workbench) fn spread_updates(&self, ids: Vec<String>, cx: &mut Context<Self>) {
        if !self.gallery.profile.takes_all() || !ids.iter().any(|id| self.is_everywhere(id)) {
            return;
        }
        // The window first has to know the new packages.
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |app, cx| {
                let mut all: Vec<String> = vec![];
                for id in ids.iter().filter(|id| app.is_everywhere(id)) {
                    let new = app.needed_with(id).into_iter();
                    let new: Vec<_> = new.filter(|id| !all.contains(id)).collect();
                    all.extend(new);
                }
                app.put_everywhere(all, true, cx);
            });
        })
        .detach();
    }

    /// Removed packages. The caller has the lock of their folder.
    pub(in crate::workbench) fn take_from_all(
        &mut self,
        workspace: &Path,
        dir: &Path,
        ids: &[&str],
        cx: &mut Context<Self>,
    ) {
        let ids: Vec<_> = (ids.iter().copied())
            .filter(|id| self.is_everywhere(id))
            .collect();
        if ids.is_empty() || !self.gallery.profile.takes_all() {
            return;
        }
        let left = everywhere::unshare(workspace, dir, &ids);
        match left.and_then(|()| everywhere::ids(workspace)) {
            Ok(all) => self.gallery.everywhere = all,
            Err(error) => {
                let ids = ids.join(", ");
                let text = format!("{ids} is still in other profiles. {error:#}");
                self.message("warn", text, cx);
            }
        }
    }
}
