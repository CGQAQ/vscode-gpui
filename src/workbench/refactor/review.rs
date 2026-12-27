//! The comparison that rows of the preview open: all files in one tab, with
//! the checked changes. It closes when the refactoring has its answer.
use super::*;
use diff::many::{self, Entry, Page};

/// The address of the tab, and the scheme of what the files become.
const PREVIEW: &str = "vscode-bulkeditpreview-editor:";

/// Nobody can come back to this tab later.
pub(in crate::workbench) fn is_preview(page: &Page) -> bool {
    page.address == PREVIEW
}

impl model::File {
    pub fn name(&self) -> String {
        match &self.place.path {
            Some(path) => name(path),
            None => self.place.uri.rsplit('/').next().unwrap_or_default().into(),
        }
    }

    fn preview_uri(&self) -> String {
        let there = self.place.path.as_deref();
        let there = there.filter(|path| crate::remote::authority(path).is_some());
        if let Some(uri) = there.and_then(|path| crate::address::with(PREVIEW, path)) {
            return uri;
        }
        let (_, path) = self.place.uri.split_once(':').unwrap_or_default();
        format!("{PREVIEW}{path}")
    }
}

impl Model {
    fn compared(&self, file: usize) -> Entry {
        let (place, preview) = (&self.files[file].place, self.files[file].preview_uri());
        let uri = || Some(place.uri.clone());
        let (original, modified) = match self.operation(None, file) {
            Some(Kind::Create) => return Entry::new(None, Some(preview)),
            Some(Kind::Delete) => (Some(preview), None),
            _ => (uri(), Some(preview)),
        };
        Entry {
            open: uri(),
            ..Entry::new(original, modified)
        }
    }
}

impl Workbench {
    /// Compare the file of the row with the cursor.
    pub(super) fn open_refactored(&mut self, how: Opening, w: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = &self.refactor.live else {
            return;
        };
        let (file, edit) = match live.cursor() {
            Some(Row::File(category, file)) => {
                (file, live.model.texts_of(category, file).first().copied())
            }
            Some(Row::Text(_, file, edit)) => (file, Some(edit)),
            _ => return,
        };
        let line = edit.map(|edit| live.model.line_after(file, edit));
        let order = live.model.sorted();
        let at = order.iter().position(|ix| *ix == file).unwrap_or_default();
        let opening = many::Opening {
            label: "Refactor Preview".into(),
            address: Some(PREVIEW.into()),
            files: order.iter().map(|ix| live.model.compared(*ix)).collect(),
            reveal: Some((at, line)),
            git: None,
        };
        let mut tabs = self.tabs.iter();
        let is_open = tabs.any(|tab| matches!(tab, Tab::Changes(page) if is_preview(page)));
        let placement = host::Placement {
            preview: Some(!how.keep),
            preserve_focus: !how.focus,
            column: (how.side && !is_open).then_some(-2),
            ..Default::default()
        };
        self.show_multi_diff(opening, placement, w, cx);
    }

    /// A file before and after the checked changes.
    pub(in crate::workbench) fn refactored_texts(
        &self,
        page: &Page,
        entry: &Entry,
    ) -> Option<[String; 2]> {
        let live = self.refactor.live.as_ref().filter(|_| is_preview(page))?;
        let mut files = 0..live.model.files.len();
        let file = files.find(|file| live.model.files[*file].preview_uri() == entry.uri())?;
        Some(live.model.texts(file).into())
    }

    /// Holding an arrow key passes over many changes.
    pub(super) fn open_refactored_soon(&mut self, w: &Window, cx: &mut Context<Self>) {
        let opening = cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(75))
                .await;
            let _ = this.update_here(cx, |app, w, cx| {
                if app.refactor_focused(w) {
                    app.open_refactored(Opening::default(), w, cx);
                }
            });
        });
        if let Some(live) = &mut self.refactor.live {
            live.opening = Some(opening);
        }
    }

    /// The comparison follows what is checked.
    pub(super) fn refresh_refactor_comparison(&self) {
        for tab in &self.tabs {
            if let Tab::Changes(page) = tab
                && is_preview(page)
            {
                page.list.files.iter().for_each(many::File::ask);
            }
        }
    }

    pub(super) fn close_refactor_comparison(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut tabs = self.tabs.iter();
        let found = tabs.position(|tab| matches!(tab, Tab::Changes(page) if is_preview(page)));
        if let Some(ix) = found {
            self.remove_tabs(vec![ix], &[], true, w, cx);
        }
    }

    /// Files that only opened for the changes can go once these are saved.
    /// Nobody closed them, so they can't be reopened as closed editors.
    pub(in crate::workbench) fn close_refactored(
        &mut self,
        paths: &[PathBuf],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for path in paths {
            if let Some(ix) = self.index(path)
                && ix != self.active
                && !self.tabs[ix].dirty()
            {
                self.active = self.discard_tab(ix, w, cx);
            }
        }
        self.sync_tabs();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sides_say_what_happens_to_a_file() {
        let edit = |kind: &str, name: &str| {
            serde_json::from_value(json!({
                "index": 0, "kind": kind, "uri": format!("file:///{name}"), "path": name,
                "confirm": false, "target": {"uri": "file:///next", "path": "next"},
            }))
            .unwrap()
        };
        let kinds = ["create", "delete", "rename"];
        let model = Model::new(kinds.map(|kind| edit(kind, kind)).into(), vec![]);
        let file = |name: &str| Some(format!("file:///{name}"));
        let preview = |name: &str| Some(format!("{PREVIEW}///{name}"));
        let found = |name: &str| {
            let ix = model.files.iter().position(|file| file.name() == name);
            let entry = model.compared(ix.unwrap());
            (entry.original, entry.modified, entry.open)
        };
        assert_eq!(found("create"), (None, preview("create"), None));
        assert_eq!(found("delete"), (preview("delete"), None, file("delete")));
        let rename = (file("rename"), preview("rename"), file("rename"));
        assert_eq!(found("rename"), rename);
    }
}
