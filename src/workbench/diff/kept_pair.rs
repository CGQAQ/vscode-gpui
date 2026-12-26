//! Comparisons after a restart that show no text: pictures, sounds and videos,
//! and pages of an extension.
use super::*;
use crate::workbench::{
    Tab,
    bound::UpdateHere as _,
    custom::compared::Pages,
    diff::kept::{Kept, Raw},
    media::{
        compare::{Versions, compared_path},
        pair::{Origin, Pair},
        viewer::Source,
    },
};
use gpui::{Task, Window};
use serde::{Deserialize, Serialize};

/// What shows both versions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(in crate::workbench) struct Shown {
    /// The editor of an extension. The window shows pictures itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    editor: Option<String>,
    /// A version is missing if the file was new or deleted.
    present: [bool; 2],
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    provided: bool,
}

impl Shown {
    pub(super) fn pictures() -> Self {
        Self {
            editor: None,
            present: [true; 2],
            provided: false,
        }
    }
}

impl Pair {
    /// What a restart needs. Pictures that are nowhere else are not kept.
    pub(in crate::workbench) fn kept(&self) -> Option<(Kept, Shown)> {
        let kept = self.place();
        let editor = self
            .pages
            .as_ref()
            .map(|pages| pages.view_type().to_owned());
        (editor.is_some() || kept.is_known()).then(|| {
            let shown = Shown {
                editor,
                present: self.present(),
                provided: self.origin.provided,
            };
            (kept, shown)
        })
    }
}

impl Workbench {
    /// Add the tab of a comparison that was open before, unless it is there.
    pub(in crate::workbench) fn add_kept_pair(
        &mut self,
        kept: Kept,
        shown: Shown,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let Some(editor) = shown.editor else {
            let ix = self.add_kept(kept)?;
            self.await_pictures(ix);
            return Some(ix);
        };
        let same = |tab: &Tab| {
            matches!(tab, Tab::Images(pair) if pair.original == kept.original
                && pair.modified == kept.modified
                && pair.pages.as_ref().is_some_and(|pages| pages.view_type() == editor))
        };
        if self.tabs.iter().any(same) {
            return None;
        }
        let origin = Origin {
            provided: shown.provided,
            ..kept.origin()
        };
        let versions = Versions {
            title: kept.title,
            addresses: [kept.original, kept.modified],
            sources: [None, None],
            origin,
        };
        let pages = Pages::new(editor, shown.present);
        let ix = self.add_pair(versions, Some(pages), Default::default(), w, cx);
        // Otherwise the extensions still start, and the pages come after that.
        if !self.editor_types.is_empty() {
            self.ask_for_pages(self.tabs[ix].tab_id(), w, cx);
        }
        Some(ix)
    }

    /// Read both versions of a comparison that is in sight now.
    pub(super) fn read_kept_pictures(
        &self,
        id: u64,
        kept: Kept,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<Task<()>> {
        let raw = self.raw_sides(&kept)?;
        let read = cx.background_spawn(async move {
            let [before, after] = raw.map(Raw::read);
            anyhow::Ok([before?, after?])
        });
        Ok(cx.spawn_in(w, async move |this, cx| {
            let sources = read.await;
            let _ = this.update_here(cx, |app, w, cx| {
                match sources {
                    Ok(sources) => app.show_kept_pictures(id, kept, sources, w, cx),
                    Err(why) => app.keep_waiting(id, format!("{why:#}"), w, cx),
                }
                cx.notify();
            });
        }))
    }

    fn show_kept_pictures(
        &mut self,
        id: u64,
        kept: Kept,
        sources: [Option<Source>; 2],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.diff_index(id) else {
            return;
        };
        let path = compared_path(&kept.modified);
        let kind = self.compared_kind(&path).unwrap_or_default();
        let options = self.player_options(&path, kind, false);
        let versions = Versions {
            origin: kept.origin(),
            title: kept.title,
            addresses: [kept.original, kept.modified],
            sources,
        };
        // It takes the place of the tab that has waited.
        let own = self.add_pair(versions, None, options, w, cx);
        self.tabs.swap(ix, own);
        self.tabs.pop();
        if self.active == ix {
            // Whoever is in a list stays there.
            let focus = w.focused(cx).filter(|focus| *focus != self.focus);
            self.activate(ix, w, cx);
            if let Some(focus) = focus {
                w.focus(&focus, cx);
            }
        }
        self.sync_tabs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earlier_versions_can_still_read_a_session() {
        let pictures = serde_json::to_value(Shown::pictures()).unwrap();
        assert_eq!(pictures, serde_json::json!({ "present": [true, true] }));
        let pages = Shown {
            editor: Some("table".into()),
            present: [false, true],
            provided: true,
        };
        let text = serde_json::to_string(&pages).unwrap();
        assert_eq!(serde_json::from_str::<Shown>(&text).unwrap(), pages);
    }
}
