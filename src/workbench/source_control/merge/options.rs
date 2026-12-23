//! VS Code's `mergeEditor.*` settings.
use super::*;
use crate::{host::Preference, workbench::settings::Settings};

const ALGORITHM: &str = "mergeEditor.diffAlgorithm";
const DELETIONS: &str = "mergeEditor.showDeletionMarkers";

/// Whether the texts are compared with the newer algorithm.
pub(super) fn advanced(settings: &Settings) -> bool {
    // "smart" is an older name.
    let value = settings.get(ALGORITHM, "");
    !matches!(value.as_str(), Some("legacy" | "smart"))
}

/// Whether there are bars where a side has less text.
pub(super) fn deletions(settings: &Settings) -> bool {
    settings.get(DELETIONS, "").as_bool().unwrap_or(true)
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    let row = |key: &str, title: &str, help: &str, choices: Vec<Value>| Preference {
        key: key.into(),
        title: title.into(),
        help: help.into(),
        default: choices[0].clone(),
        kind: "native".into(),
        scope: "window".into(),
        choices,
        ..Default::default()
    };
    [
        row(
            ALGORITHM,
            "Merge Editor · Diff Algorithm",
            "The advanced comparison marks whole words and keeps related lines together. The legacy one finds the fewest changed lines.",
            ["advanced", "legacy", "advanced-external", "advanced-wasm"]
                .map(Value::from)
                .into(),
        ),
        row(
            DELETIONS,
            "Merge Editor · Show Deletion Markers",
            "Show a bar where the base or one of the sides has less text.",
            vec![json!(true), json!(false)],
        ),
    ]
    .into_iter()
}

impl Workbench {
    /// Find the changes of open merges again if the algorithm is another one.
    pub(in crate::workbench) fn refresh_merges(&mut self, cx: &mut Context<Self>) {
        let advanced = advanced(&self.settings);
        for (&key, merge) in &mut self.git_merges {
            merge.rebuild = None;
            let old = merge.panes.sight.model.clone();
            if old.advanced == advanced {
                continue;
            }
            let model = Model::clone(&old);
            merge.rebuild = Some(cx.spawn(async move |owner, cx| {
                let next = cx.background_spawn(async move { model.compared_with(advanced) });
                let next = next.await;
                let _ = owner.update(cx, |app, cx| {
                    let Some(merge) = app.git_merges.get_mut(&key) else {
                        return;
                    };
                    let now = merge.model();
                    if now.result.raw() != old.result.raw() || now.handled != old.handled {
                        return app.refresh_merges(cx);
                    }
                    merge.panes.edit(|model| *model = next);
                    merge.picked = None;
                    merge.refresh(cx);
                    cx.notify();
                });
            }));
        }
    }
}
