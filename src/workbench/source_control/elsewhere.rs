//! A changed file of a worktree beside the same file in the main one.
use super::*;
use crate::remote;
use crate::{
    document::TextEncoding,
    workbench::{
        comparing::Side,
        custom::compared::is_binary,
        diff::{DiffEditor, Prepared},
        media::viewer::Source,
    },
};
use repository::discovery::Kind;

pub(in crate::workbench) const COMPARE: &str = "git.compareWithWorkspace";

impl Workbench {
    /// The same file in the folder that this worktree was made from.
    fn file_in_main(&self, path: &Path) -> Option<PathBuf> {
        let place = &self.repositories.around(path)?.place;
        let main = place.parent.as_ref()?;
        let relative = path.strip_prefix(&place.root).ok()?;
        (place.kind == Kind::Worktree).then(|| main.join(relative))
    }

    /// The change that is selected in the list, if it has such a file.
    pub(in crate::workbench) fn change_of_worktree(&self) -> Option<Change> {
        let changes::Key::File(group, path) = self.changes.selected.as_ref()? else {
            return None;
        };
        let is_here = self.changes.together.holds(self.shown_repository());
        let fits = matches!(*group, groups::STAGED | groups::CHANGES);
        if self.scm.active.is_some() || !is_here || !fits {
            return None;
        }
        self.file_in_main(path)?;
        let grouping = self.grouping();
        let mut changes = self.git.changes.iter();
        changes
            .find(|change| change.path == *path && grouping(change) == Some(*group))
            .cloned()
    }

    pub(super) fn compare_with_main(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(change) = self.change_of_worktree() else {
            let text = "Select a changed file of a worktree in Source Control first.";
            return self.message("info", text, cx);
        };
        let main = self.file_in_main(&change.path);
        let Some(main) = main.filter(|file| remote::is(file) || file.is_file()) else {
            return self.open_change(&change, w, cx);
        };
        let side = Side::File(main.clone());
        let (Some(left), Some((title, [_, modified])), Some(original)) =
            (self.source(&side), named(&change), side.uri())
        else {
            return self.message("error", "Cannot compare these file paths.", cx);
        };
        let pictures = self.compares_images(&change.path);
        let editors = self.page_editors(&change.path);
        let fallback = self.comparison_encoding(&change.path);
        let rules = self.diff_rules(&change.path);
        let doc = self.index(&change.path).and_then(|ix| self.tabs[ix].doc());
        let unsaved = doc.filter(|doc| !change.staged && doc.dirty());
        let unsaved = unsaved.map(|doc| (doc.text.to_string(), doc.format()));
        // Pictures have no lines to compare.
        type Kept = ([Option<Source>; 2], Option<String>);
        type Read = std::result::Result<(Prepared, TextEncoding), Kept>;
        let own = change.clone();
        let read: Task<anyhow::Result<Option<Read>>> = cx.background_spawn(async move {
            if remote::is(&main) && !ground::files::is_file(&main) {
                return Ok(None);
            }
            let kept = |editor| {
                let [_, after] = change.pictures()?;
                anyhow::Ok(Some(Err(([Some(Source::File(main)), after], editor))))
            };
            if pictures || editors.usual.is_some() {
                return kept(editors.usual);
            }
            let texts = || {
                let (before, _) = left.read()?;
                let (_, after, encoding) = change.compare_as(unsaved, fallback)?;
                anyhow::Ok((Prepared::with(before, after, rules), encoding))
            };
            match texts() {
                Err(error) if editors.binary.is_some() && is_binary(&error) => kept(editors.binary),
                texts => Ok(Some(Ok(texts?))),
            }
        });
        self.git_diff = Some(cx.spawn_in(w, async move |this, cx| {
            let result = read.await;
            let _ = this.update_here(cx, |app, w, cx| match result {
                Ok(None) => app.open_change(&own, w, cx),
                Ok(Some(Ok((prepared, encoding)))) => {
                    let mut editor = DiffEditor::new(title, original, modified, prepared);
                    editor.encoding = encoding;
                    app.show_diff(editor, Default::default(), w, cx);
                }
                Ok(Some(Err((sources, editor)))) => {
                    let versions = Versions {
                        title,
                        addresses: [original, modified],
                        sources,
                        origin: Default::default(),
                    };
                    app.show_versions(versions, editor, Default::default(), w, cx);
                }
                Err(error) => app.message("error", format!("{error:#}"), cx),
            });
        }));
    }
}
