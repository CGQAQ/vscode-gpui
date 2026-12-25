//! Texts with hovers that are not in the editor of a tab: the output, a peek,
//! and a list of changed files.
use super::*;
use crate::workbench::more_editors::Elsewhere;
use gpui::Bounds;

/// Where a text is scrolled to: the first file of a list, and how far.
pub(in crate::workbench) type Scrolled = (usize, Point<Pixels>);

/// What shows a text whose editor is out of sight.
pub(in crate::workbench) trait Surface {
    /// The letter under the mouse.
    fn letter(&self, text: &Rope, at: Point<Pixels>) -> Option<Range<usize>>;
    /// The upper left corner of a letter, if it is on the screen.
    fn place(&self, text: &Rope, offset: usize) -> Option<Point<Pixels>>;
    fn area(&self) -> Bounds<Pixels>;
    fn line_height(&self) -> Pixels;
    /// Changes whenever the text moves on the screen.
    fn scrolled(&self) -> Scrolled;
}

/// A text that a hover is about.
pub(super) struct Subject<'a> {
    /// What the extension host calls it.
    pub key: PathBuf,
    pub version: u64,
    pub options: Options,
    pub visible: bool,
    pub doc: Option<&'a Document>,
}

impl Workbench {
    pub(super) fn subject(&self, editor: &Entity<EditorState>) -> Option<Subject<'_>> {
        if let Some((ix, doc)) = self.hovered(editor) {
            return Some(Subject {
                key: doc.key()?.to_owned(),
                version: doc.version,
                options: self.settings.hovering(doc.path.as_deref(), doc.language()),
                visible: self.groups.visible(ix),
                doc: Some(doc),
            });
        }
        let Elsewhere {
            id,
            version,
            path,
            language,
            doc,
        } = self.elsewhere(editor)?;
        Some(Subject {
            key: id.into(),
            version,
            options: self.settings.hovering(path.as_deref(), language),
            visible: true,
            doc,
        })
    }

    /// What shows the text of this editor, unless the editor does that itself.
    pub(in crate::workbench) fn surface_of(
        &self,
        editor: &Entity<EditorState>,
    ) -> Option<Box<dyn Surface + '_>> {
        let pane = self.pane_of(editor)?;
        Some(Box::new(pane))
    }

    /// The text for a hover at the cursor.
    pub(super) fn hover_target(&self, cx: &App) -> Option<(Entity<EditorState>, usize)> {
        if let Some(front) = self.front_elsewhere(cx) {
            return Some(front);
        }
        let editor = match self.tabs.get(self.active)? {
            tab @ Tab::Diff(..) => &tab.read_text()?.editor,
            tab => tab.text_editor()?,
        };
        self.hovered(editor)?;
        Some((editor.clone(), editor.read(cx).cursor()))
    }
}
