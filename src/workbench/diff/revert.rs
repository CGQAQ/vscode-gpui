//! Take a change back in the file of a comparison. The file becomes an edited
//! document, so the step can be undone and nothing is saved.
use super::*;
use crate::{document, host};
use std::path::PathBuf;

/// A file and its state when a change is taken back.
pub(super) struct Target {
    version: Option<u64>,
    original: Option<String>,
    pub format: document::TextEncoding,
    text: String,
}

/// Whether a file is on another computer of the network.
pub(super) fn is_share(uri: &str) -> bool {
    let rest = uri.strip_prefix("file://");
    rest.is_some_and(|rest| !rest.starts_with('/'))
}

fn same(a: &str, b: &str) -> bool {
    a == b || a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

impl DiffEditor {
    /// Whether the modified side is a file as it is now.
    pub(in crate::workbench) fn writable(&self) -> bool {
        self.merge_labels.is_none()
            && !matches!(self.git, Some((_, true)))
            && (self.local_document().is_some() || self.is_supplied())
    }

    /// The address of a side.
    pub(super) fn uri(&self, side: Side) -> &str {
        match side {
            Side::Old => &self.original,
            Side::New => &self.modified,
        }
    }

    /// The file of a side.
    pub(super) fn side_path(&self, side: Side) -> Option<PathBuf> {
        let path = crate::address::file(self.uri(side))?;
        Some(crate::workspace::normalize(path))
    }

    pub(in crate::workbench) fn modified_path(&self) -> Option<PathBuf> {
        self.side_path(Side::New)
    }

    /// Whether the original is a file as it is now, and another one than the
    /// modified side.
    pub(super) fn original_writable(&self) -> bool {
        let is_plain = self.merge_labels.is_none()
            && self.git.is_none()
            && self.partial.is_none()
            && self.history.is_none()
            && self.conflict.is_none()
            && self.timeline_path.is_none();
        let path = self.side_path(Side::Old).filter(|_| is_plain);
        path.is_some() && !is_share(&self.original) && path != self.side_path(Side::New)
    }

    /// The modified text as an editor would have it.
    pub(in crate::workbench) fn modified_rope(&self) -> gpui_kit::component::input::Rope {
        gpui_kit::component::input::Rope::from(&*sides::plain(&self.state.new.text))
    }

    /// Whether changes can be taken back. A preview does not have the end of
    /// a very long file, which would be lost.
    pub(super) fn reverts(&self) -> bool {
        let model = self.state.model();
        self.writable() && !model.limited && model.compared.is_none()
    }

    /// What conditions ask about it.
    pub(in crate::workbench) fn about(&self) -> serde_json::Value {
        serde_json::json!({
            "original":self.original, "modified":self.modified, "writable":self.writable(),
            "inline":self.state.layout() == Layout::Unified
        })
    }

    /// The whole text without one of the changes.
    fn without(&self, change: usize) -> Option<anyhow::Result<String>> {
        Some(Selection::whole(self.state.model(), change)?.splice(true))
    }

    /// This comparison with another text on the right.
    fn updated(&self, new: Arc<Source>) -> Self {
        let state = &self.state;
        let rules = state.options.get().rules;
        self.renewed(Prepared(Model::with(state.old.clone(), new, rules)))
    }

    /// This comparison with other texts, at the same place.
    pub(in crate::workbench) fn renewed(&self, Prepared(model): Prepared) -> Self {
        let state = &self.state;
        let model = Arc::new(model);
        let next = State {
            viewport: Cell::new(state.viewport.get()),
            sight: Cell::new(state.sight.get()),
            font: state.font.clone(),
            rows: RefCell::new(state.rows.borrow().clone()),
            old: model.old.clone(),
            new: model.new.clone(),
            model: RefCell::new(state.model()),
            wanted: Cell::new(None),
            options: state.options.clone(),
            regions: RefCell::new(state.all_regions()),
            selected: Cell::new(None),
            scroll: state.scroll.clone(),
            goal: Cell::new(None),
            glide: Default::default(),
            measured: state.measured.clone(),
            stuck: Default::default(),
            reach: state.reach.clone(),
            origin: state.origin.clone(),
            width: state.width.clone(),
            split: state.split.clone(),
            icons: Cell::new(state.icons.get()),
            talks: Cell::new(state.talks.get()),
            steady: state.steady.clone(),
            decided: state.decided.clone(),
            kept: state.kept.clone(),
            horizontal: state.horizontal.clone(),
            current: state.current.clone(),
            side: state.side.clone(),
            height: state.height.clone(),
            after: state.after.clone(),
            cursors: state.cursors.clone(),
            colors: Default::default(),
            brackets: Default::default(),
            hints: Default::default(),
            strips: Default::default(),
            viewer: state.viewer.next(),
            lenses: RefCell::new(state.lenses.borrow().kept()),
            find_rows: Cell::new(state.find_rows.get()),
            find_keeps: Default::default(),
            tools: state.tools.clone(),
            select: Default::default(),
            moving: Default::default(),
            open: Default::default(),
            outer: Default::default(),
        };
        next.replace(model);
        Self {
            title: self.title.clone(),
            original: self.original.clone(),
            modified: self.modified.clone(),
            encoding: self.encoding,
            version: 0,
            git: self.git.clone(),
            timeline_path: self.timeline_path.clone(),
            merge_labels: self.merge_labels.clone(),
            history: self.history.clone(),
            conflict: self.conflict.clone(),
            // Git looks at the new text first.
            partial: None,
            unsaved: false,
            cells: None,
            as_text: false,
            lent: Default::default(),
            known: [None, None],
            subjects: [None, None],
            texts: None,
            right: None,
            waiting: None,
            state: Rc::new(next),
        }
    }
}

impl Workbench {
    pub(super) fn revert_target(&self, path: &std::path::Path) -> anyhow::Result<Target> {
        if let Some(ix) = self.index(path) {
            let doc = self.tabs[ix].doc();
            let doc = doc.ok_or_else(|| anyhow::anyhow!("The file is open in another editor."))?;
            return Ok(Target {
                version: Some(doc.version),
                original: None,
                format: doc.format(),
                text: doc.text.to_string(),
            });
        }
        let fallback = self.settings.default_encoding(Some(path)).encoding;
        let file = document::read_as(path, None, fallback)?;
        Ok(Target {
            version: None,
            original: Some(file.original.to_string()),
            format: file.format(),
            text: file.text.to_string(),
        })
    }

    pub(in crate::workbench) fn revert_comparison_change(
        &mut self,
        version: u64,
        change: usize,
        w: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        // The change is taken back in the editor of the modified side.
        let version = self.type_modified(version, w, cx);
        let Some(diff) = self.comparison(version) else {
            return;
        };
        if !diff.reverts() {
            return self.message("info", "This comparison cannot change a file.", cx);
        }
        if diff.is_supplied() {
            return self.revert_supplied(version, change, w, cx);
        }
        let (Some(path), Some(text)) = (diff.modified_path(), diff.without(change)) else {
            return;
        };
        let shown = diff.state.new.clone();
        let result = text.and_then(|text| {
            let target = self.revert_target(&path)?;
            if !same(&target.text, &shown.text) {
                return Ok((target.text, false));
            }
            let edit = host::Change {
                tab_id: None,
                crlf: None,
                tabstops: Vec::new(),
                path: path.clone(),
                version: target.version,
                original: target.original,
                encoding: target.format.encoding,
                text: text.clone(),
                selection: None,
                spans: Vec::new(),
                format: None,
            };
            let staged = self.stage_changes(vec![edit], None, cx)?;
            self.apply_changes(staged, w, cx);
            Ok((text, true))
        });
        match result {
            Err(error) => self.message(
                "warn",
                format!("Could not revert the change. {error:#}"),
                cx,
            ),
            Ok((text, applied)) => {
                if !applied {
                    self.message(
                        "info",
                        "The file changed since it was compared. Its current text is shown now.",
                        cx,
                    );
                }
                self.refresh_comparison(version, text, cx);
            }
        }
    }

    /// The text of an extension has its editor in the comparison.
    fn revert_supplied(
        &mut self,
        version: u64,
        change: usize,
        w: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let ix = self.supplied_index(&diff.modified);
        let (Some(ix), Some(text)) = (ix, diff.without(change)) else {
            return;
        };
        let is_shown = |doc: &document::Document| same(&doc.text, &diff.state.new.text);
        match text {
            Ok(text) if self.tabs[ix].text().is_some_and(is_shown) => {
                self.edit_for_extension(ix, &text, &[], None, w, cx);
                self.virtual_changed(ix, None, w, cx);
            }
            // The comparison follows the editor in a moment.
            Ok(_) => {}
            Err(error) => self.message(
                "warn",
                format!("Could not revert the change. {error:#}"),
                cx,
            ),
        }
    }

    /// Compare with a newer text of the same file, and keep the place.
    fn refresh_comparison(&mut self, version: u64, text: String, cx: &mut Context<Self>) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        // One that can be edited follows the text of its file.
        if diff.types_modified() {
            return cx.notify();
        }
        let next = diff.updated(Arc::new(Source::new(text)));
        self.replace_comparison(version, next);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(old: &str, new: &str) -> DiffEditor {
        DiffEditor::new(
            "Example".into(),
            "code-gpui-saved:///a".into(),
            url::Url::from_file_path(std::env::temp_dir().join("a.txt"))
                .unwrap()
                .into(),
            Prepared::new(old.into(), new.into()),
        )
    }

    #[test]
    fn one_change_is_taken_back_and_the_others_stay() {
        let diff = editor("a\nb\nc\nd\n", "a\r\nB\r\nc\r\nx\r\nd\r\n");
        assert!(diff.writable());
        assert_eq!(
            diff.without(0).unwrap().unwrap(),
            "a\r\nb\r\nc\r\nx\r\nd\r\n"
        );
        assert_eq!(diff.without(1).unwrap().unwrap(), "a\r\nB\r\nc\r\nd\r\n");
        assert!(diff.without(2).is_none());
        diff.state.current.set(1);
        let text = diff.without(1).unwrap().unwrap();
        let next = diff.updated(Arc::new(Source::new(text)));
        assert_eq!(next.state.model().changes.len(), 1);
        assert_eq!(next.state.current.get(), 0);
        assert!(same(&next.state.new.text, "a\nB\nc\nd\n"));
    }

    #[test]
    fn staged_historic_and_foreign_texts_are_not_written() {
        let mut diff = editor("a", "b");
        diff.git = Some(("a.txt".into(), true));
        assert!(!diff.writable());
        diff.git = Some(("a.txt".into(), false));
        assert!(diff.writable());
        diff.modified = "code-gpui-index:///a.txt".into();
        assert!(!diff.writable());
        diff.modified = "file://server/a.txt".into();
        assert!(!diff.writable());
        let long = editor("a\n", &"b\n".repeat(LINE_LIMIT + 1));
        assert!(long.writable() && !long.reverts());
    }
}
