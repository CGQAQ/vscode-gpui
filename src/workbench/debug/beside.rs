//! What the column beside the numbers says about breakpoints, and a click
//! there, in every editor that shows the text.
use super::{
    points::{Target, Words},
    *,
};
use gpui::{EntityId, Pixels, Point};
use gpui_kit::component::input::{GutterColumn, InputHitArea};

/// What the tips beside the lines say.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Beside {
    /// The rows with a breakpoint, counted from 0.
    pub points: Vec<(usize, String)>,
    /// The program stands in this row, and has its own icon there.
    pub stop: Option<usize>,
    /// Other lines can have one, too.
    pub adds: bool,
}

/// The line beside the mouse, and whether it is over the numbers.
pub(in crate::workbench) fn line_at(
    editor: &EditorState,
    at: Point<Pixels>,
) -> Option<(usize, bool)> {
    let hit = editor.hit_test(at)?;
    let InputHitArea::Gutter { column, .. } = hit.area else {
        return None;
    };
    let is_number = column? == GutterColumn::LineNumbers;
    (is_number || column? == GutterColumn::Icons).then_some((hit.row?, is_number))
}

/// The line of a press that is about breakpoints or the menu of the line.
pub(super) fn pressed(editor: &EditorState, event: &MouseDownEvent) -> Option<(usize, bool)> {
    let (row, is_number) = line_at(editor, event.position)?;
    let is_ours = match event.button {
        MouseButton::Left | MouseButton::Middle => !is_number,
        // The menu is the same over the numbers.
        MouseButton::Right => true,
        MouseButton::Navigate(_) => false,
    };
    is_ours.then_some((row, is_number))
}

/// The tips of breakpoints in the same line stand below each other.
fn by_row(tips: impl Iterator<Item = (usize, String)>) -> Vec<(usize, String)> {
    let mut rows = Vec::<(usize, String)>::new();
    for (line, tip) in tips {
        let row = line.saturating_sub(1);
        match rows.iter_mut().find(|(other, _)| *other == row) {
            Some((_, all)) if all.lines().eq(tip.lines()) => {}
            Some((_, all)) => {
                all.push('\n');
                all.push_str(&tip);
            }
            None => rows.push((row, tip)),
        }
    }
    rows
}

impl Debugger {
    /// What a running debugger always says about breakpoints that don't work.
    fn unverified(&self, language: &str) -> Option<&str> {
        let mut notes = self.sessions.iter().filter_map(|s| s.unverified.as_ref());
        let note = notes.find(|note| note.languages.iter().any(|one| one == language))?;
        Some(&note.text)
    }
}

impl Workbench {
    /// The tab with the text of an editor. Second editors of a file only
    /// follow it.
    pub(super) fn tab_behind(&self, editor: EntityId) -> Option<&Tab> {
        let own = self.source_behind(editor).unwrap_or(editor);
        let mut tabs = self.tabs.iter();
        tabs.find(|tab| {
            matches!(tab, Tab::Doc(_) | Tab::Virtual(_))
                && tab.editor().is_some_and(|other| other.entity_id() == own)
        })
    }

    /// What there is to say about a breakpoint, with the name of the one that
    /// it waits for.
    pub(in crate::workbench) fn point_words<'a>(&self, point: &'a Breakpoint) -> Words<'a> {
        let other = point.triggered_by.as_deref();
        let other = other.and_then(|id| self.debug.point(id));
        let place = |other: &Breakpoint| {
            let label = |path: &Path| self.workspace.project.label(path);
            let path = self.debug.source_label(&other.path, label);
            format!("{path}: {}", other.line)
        };
        Words {
            after: other.map(place),
            ..point.words()
        }
    }

    pub(in crate::workbench) fn points_beside(&self, editor: EntityId) -> Option<Beside> {
        let (doc, target) = match self.tab_behind(editor) {
            Some(tab) => (tab.open_text()?, Target::of(tab, self)?),
            None => {
                let doc = self.cell_behind(editor)?;
                (doc, Target::File(doc.source()?.to_owned()))
            }
        };
        let is_off = self.debug.is_inactive;
        let frame = self.debug.active_frame();
        Some(match target {
            Target::File(path) => {
                let place = self.debug.source_label(&path, workspace::full_label);
                let points = self.debug.points.iter();
                let points = points.filter(|point| point.path == path);
                let tips = points.map(|point| {
                    let mut tip = self.point_words(point).tip(is_off, &place);
                    if point.enabled
                        && !is_off
                        && point.works() == Some(false)
                        && let Some(note) = self.debug.unverified(doc.language())
                    {
                        tip.push('\n');
                        tip.push_str(note);
                    }
                    (point.line, tip)
                });
                Beside {
                    points: by_row(tips),
                    stop: frame
                        .filter(|frame| frame.path.as_ref() == Some(&path))
                        .map(|frame| frame.line.saturating_sub(1)),
                    adds: self.can_break_in(doc),
                }
            }
            Target::Generated { uri, session, .. } => {
                let points = self.debug.generated.iter();
                let points = points.filter(|point| point.uri == uri && point.session == session);
                let tips = points.map(|point| {
                    let tip = point.binding.words().tip(is_off, &point.title);
                    (point.binding.line, tip)
                });
                Beside {
                    points: by_row(tips),
                    stop: frame
                        .filter(|frame| frame.uri.as_ref() == Some(&uri))
                        .map(|frame| frame.line.saturating_sub(1)),
                    adds: true,
                }
            }
        })
    }

    /// A press beside a line in an editor that only follows the text. Other
    /// presses wait until the mouse is up, and this one makes it the editor
    /// with the keyboard first.
    pub(in crate::workbench) fn press_beside(
        &mut self,
        editor: &Entity<EditorState>,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(line) = pressed(editor.read(cx), event)
            && self.points_beside(editor.entity_id()).is_some()
            // Buttons of tests are pressed there without going to the editor.
            && self.tests_take(editor, line.0, cx) != Some(true)
            && self.enter_editor(editor.entity_id(), w, cx)
        {
            self.press_line(line, event, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breakpoints_of_one_line_share_a_tip() {
        let tips = [
            (3, "a.js"),
            (3, "a.js"),
            (5, "Condition: x"),
            (3, "Hit Count: 2"),
        ];
        let rows = by_row(tips.into_iter().map(|(line, tip)| (line, tip.to_owned())));
        assert_eq!(
            rows,
            [
                (2, "a.js\nHit Count: 2".to_owned()),
                (4, "Condition: x".into())
            ]
        );
    }

    #[test]
    fn a_debugger_explains_breakpoints_only_in_its_languages() {
        let mut debug = Debugger::default();
        assert_eq!(debug.unverified("js"), None);
        debug.sessions = serde_json::from_value(json!([
            {"id":"a", "name":"A", "status":"running"},
            {"id":"b", "name":"B", "status":"running",
             "unverified":{"languages":["js"], "text":"Not loaded yet"}}
        ]))
        .unwrap();
        assert_eq!(debug.unverified("js"), Some("Not loaded yet"));
        assert_eq!(debug.unverified("rust"), None);
    }
}
