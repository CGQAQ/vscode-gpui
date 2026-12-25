//! Repositories with more changes than anybody wants to wait for.
use super::*;
use repository::Reading;
use std::collections::BTreeSet;

const IGNORED: &str = "git.ignoreLimitWarning";
const NEVER: &str = "Don't Show Again";
/// Often too large, and nobody wants it in a commit.
const LARGE: &str = "node_modules";

/// A warning about one repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Warning {
    root: PathBuf,
    /// Such a folder, if Git does not ignore it yet.
    folder: Option<PathBuf>,
}

#[derive(Default)]
pub(in crate::workbench) struct Limits {
    told: BTreeSet<PathBuf>,
    pub warning: Option<Warning>,
}

impl Warning {
    pub fn text(&self) -> String {
        let text = format!(
            "The git repository at \"{}\" has too many active changes, only a subset of Git features will be enabled.",
            crate::remote::label(&self.root)
        );
        match &self.folder {
            Some(folder) => format!(
                "{text} Would you like to add \"{}\" to .gitignore?",
                name(folder)
            ),
            None => text,
        }
    }

    pub fn answers(&self) -> &'static [&'static str] {
        match self.folder {
            Some(_) => &["Yes", "No", NEVER],
            None => &["OK", NEVER],
        }
    }
}

impl Workbench {
    /// What the settings say about reading a repository.
    pub(super) fn reading(&self, root: &Path) -> Reading {
        let usual = Reading::default();
        let number = |key| {
            let value = self.git_setting_in(root, key).as_f64();
            // Everything below nothing is nothing too.
            value.map(|value| value.max(0.) as usize)
        };
        Reading {
            most: number("statusLimit").unwrap_or(usual.most),
            similarity: number("similarityThreshold")
                .map_or(usual.similarity, |percent| percent.min(100) as u8),
            submodules: self.git_setting_in(root, "ignoreSubmodules") != &json!(true),
        }
    }

    /// Whether a repository was read with other settings than there are now.
    pub(super) fn reads_differently(&self) -> bool {
        let mut all = self.repositories.all.iter();
        all.any(|known| {
            let git = self.state_of(known);
            // Without a branch nothing was read yet.
            !git.branch.is_empty() && git.reading != self.reading(&known.place.root)
        })
    }

    /// Warn once if a repository has too many changes.
    pub(super) fn check_limit(&mut self, root: &Path, git: &Repository, cx: &mut Context<Self>) {
        if git.limited.is_none()
            || self.settings.get(IGNORED, "") == true
            || !self.git_limits.told.insert(root.to_owned())
        {
            return;
        }
        let root = root.to_owned();
        let look = cx.background_spawn(async move {
            let folder = Some(root.join(LARGE)).filter(|folder| ground::files::exists(folder));
            let folder = folder.filter(|folder| !repository::ignores(&root, folder));
            Warning { root, folder }
        });
        cx.spawn(async move |this, cx| {
            let warning = look.await;
            let _ = this.update(cx, |app, cx| {
                app.git_limits.warning = Some(warning);
                cx.notify();
            });
        })
        .detach();
    }

    /// Somebody only closed the warning.
    pub(in crate::workbench) fn close_limit(&mut self) {
        self.git_limits.warning = None;
    }

    pub(in crate::workbench) fn answer_limit(
        &mut self,
        answer: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(warning) = self.git_limits.warning.take() else {
            return;
        };
        cx.notify();
        match (answer, warning.folder) {
            ("Yes", Some(folder)) => {
                let root = warning.root;
                self.git_flow(w, cx, async move |flow| {
                    flow.root = root.clone();
                    flow.ignore(folder).await?;
                    // Other folders can be too large as well.
                    flow.app(|app, _, _| app.git_limits.told.remove(&root))?;
                    Ok(())
                });
            }
            (NEVER, _) => self.set_preference(false, IGNORED, json!(true), cx),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_warning_offers_to_ignore_what_is_large() {
        let mut warning = Warning {
            root: "/work".into(),
            folder: None,
        };
        assert_eq!(warning.answers(), ["OK", "Don't Show Again"]);
        assert!(warning.text().ends_with("Git features will be enabled."));
        warning.folder = Some("/work/node_modules".into());
        assert_eq!(warning.answers(), ["Yes", "No", "Don't Show Again"]);
        let question = "Would you like to add \"node_modules\" to .gitignore?";
        assert!(warning.text().ends_with(question));
    }
}
