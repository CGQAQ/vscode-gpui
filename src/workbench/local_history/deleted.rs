//! A deleted folder takes its files along. Their last texts become entries.
use super::*;
use workspace::kept::Kept;

/// Hardly anybody writes more than that by hand.
const MOST: usize = 1_000;

impl Workbench {
    /// Keep the texts of these folders, as far as Undo has them.
    pub(in crate::workbench) fn folders_deleted<'a>(
        &self,
        kept: impl IntoIterator<Item = &'a Kept>,
        cx: &mut Context<Self>,
    ) {
        let folders = kept.into_iter().filter(|kept| kept.folder());
        let texts = folders
            .flat_map(Kept::files)
            .filter_map(|(path, contents)| {
                let text = std::str::from_utf8(contents).ok()?;
                let is_kept = store::eligible(text)
                    && self.history_size_allowed(&path, text.len())
                    && self.history_enabled(&path);
                let store = is_kept.then(|| self.history_for(&path))?.ok()?;
                Some((store, path, text.to_owned()))
            });
        let texts: Vec<_> = texts.take(MOST).collect();
        if texts.is_empty() {
            return;
        }
        let record = cx.background_spawn(async move {
            for (store, path, text) in &texts {
                store.record(path, &[(Event::Deleted, text)])?;
            }
            anyhow::Ok(())
        });
        cx.spawn(async move |this, cx| {
            let result = record.await;
            let _ = this.update(cx, |app, cx| {
                if let Err(err) = result {
                    app.log(format!("Could not add local history entry. {err}"));
                }
                app.history_changed();
                cx.notify();
            });
        })
        .detach();
    }
}
