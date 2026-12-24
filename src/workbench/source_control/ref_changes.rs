//! What differs between two branches, tags or commits, in one tab.
use super::*;
use diff::many::{Entry, Opening};
use flow::{Flow, Step};
use repository::{apart::apart, versions::Version};
use several::Origin;

/// One of the two that are compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct End {
    pub commit: String,
    pub name: String,
}

fn address(root: &Path, ends: &[End; 2]) -> String {
    let root = url::Url::from_file_path(root).map(String::from);
    let root = root.unwrap_or_default();
    let root = root.trim_start_matches("file://");
    let [one, other] = ends.each_ref().map(|end| &end.commit);
    format!("git-ref-compare:{root}/{one}..{other}")
}

impl Workbench {
    /// Show what the second one has changed since it left the first one.
    pub(super) fn compare_ends(
        &mut self,
        root: PathBuf,
        ends: [End; 2],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust(cx) {
            return;
        }
        let similarity = self.reading(&root).similarity;
        let load = cx.background_spawn(async move {
            let [one, other] = &ends;
            let files = apart(&root, &one.commit, &other.commit, similarity).map(|files| {
                let side =
                    |end: &End, path: &Path| Version::Commit(end.commit.clone()).address(path);
                let entry = |(file, before): (repository::graph::Changed, bool)| Entry {
                    original: before.then(|| side(one, &file.before)).flatten(),
                    modified: (file.status != "D")
                        .then(|| side(other, &file.path))
                        .flatten(),
                    open: None,
                };
                files.into_iter().map(entry).collect::<Vec<_>>()
            });
            (files, root, ends)
        });
        self.git_diff = Some(cx.spawn_in(w, async move |this, cx| {
            let (files, root, ends) = load.await;
            let [one, other] = ends.each_ref().map(|end| &end.name);
            let _ = this.update_here(cx, |app, w, cx| match files {
                Ok(files) if files.is_empty() => {
                    let text = format!("There are no changes between \"{one}\" and \"{other}\".");
                    app.message("info", text, cx);
                }
                Ok(files) => {
                    let opening = Opening {
                        address: Some(address(&root, &ends)),
                        label: format!("{one} ↔ {other}"),
                        files,
                        reveal: None,
                        git: Some(Origin::fixed(root)),
                    };
                    app.show_multi_diff(opening, host::Placement::default(), w, cx);
                }
                Err(error) => {
                    let text = format!(
                        "Failed to open changes between \"{one}\" and \"{other}\": {error:#}"
                    );
                    app.message("error", text, cx);
                }
            });
        }));
    }
}

impl Flow {
    /// Compare something with a branch or a tag that somebody chooses.
    pub(super) async fn compare_with_chosen(&mut self, end: End) -> Step {
        let (look, mut refs) = (self.look()?, self.refs().await?);
        let rows = look.rows(&refs, &branches::ALL, |item| !item.is_remote_head());
        let placeholder = "Select a reference to compare with";
        let (row, _) = self.choose(placeholder, rows).await?;
        let chosen = refs.swap_remove(row);
        let chosen = End {
            commit: chosen.commit,
            name: chosen.name,
        };
        let root = self.root.clone();
        self.app(|app, w, cx| app.compare_ends(root, [chosen, end], w, cx))
    }
}
