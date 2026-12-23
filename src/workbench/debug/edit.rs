//! The input that asks for what a breakpoint needs before it stops. The other
//! kinds of input are in the list below, and keep what was typed in them.
use super::*;
use points::Target;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Field {
    Condition,
    HitCondition,
    LogMessage,
    /// Another breakpoint that has to be hit first.
    Trigger,
}

const FIELDS: [Field; 4] = [
    Field::Condition,
    Field::HitCondition,
    Field::LogMessage,
    Field::Trigger,
];
/// Rows after the ones for the fields: no other breakpoint, then all of them.
const NONE: usize = FIELDS.len();

impl Field {
    fn current(self, bp: &SourceBinding) -> Option<&str> {
        match self {
            Self::Condition => bp.condition.as_deref(),
            Self::HitCondition => bp.hit_condition.as_deref(),
            Self::LogMessage => bp.log_message.as_deref(),
            Self::Trigger => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Condition => "Breakpoint Condition",
            Self::HitCondition => "Hit Count",
            Self::LogMessage => "Log Message",
            Self::Trigger => "Wait for Breakpoint",
        }
    }

    fn row(self) -> &'static str {
        match self {
            Self::Condition => "Expression…",
            Self::HitCondition => "Hit Count…",
            Self::LogMessage => "Log Message…",
            Self::Trigger => "Wait for Breakpoint…",
        }
    }

    /// What an existing breakpoint is mostly about.
    fn of(point: &Breakpoint) -> Self {
        if point.triggered_by.is_some() {
            Self::Trigger
        } else if point.condition.is_some() {
            Self::Condition
        } else if point.hit_condition.is_some() {
            Self::HitCondition
        } else if point.log_message.is_some() {
            Self::LogMessage
        } else {
            Self::Condition
        }
    }
}

/// A breakpoint that the edited one can wait for.
#[derive(Clone, Debug, PartialEq)]
struct Other {
    id: String,
    place: String,
    text: String,
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct BreakpointEdit {
    target: Target,
    line: usize,
    column: Option<usize>,
    /// None is what the breakpoint is mostly about.
    field: Option<Field>,
    /// The breakpoint to change. Without one, the input makes a new one.
    expected_id: Option<String>,
    texts: [String; 3],
    others: Vec<Other>,
}

impl BreakpointEdit {
    fn new(target: Target, line: usize, field: Option<Field>) -> Self {
        Self {
            target,
            line,
            column: None,
            field,
            expected_id: None,
            texts: Default::default(),
            others: vec![],
        }
    }

    pub(super) fn from_command(action: &str, target: Target, line: usize) -> Self {
        let field = match action {
            "condition" => Field::Condition,
            "hitCondition" => Field::HitCondition,
            "logMessage" => Field::LogMessage,
            _ => Field::Trigger,
        };
        Self::new(target, line, Some(field))
    }

    /// Make the breakpoint at a place on the line.
    pub(super) fn at(self, column: Option<usize>) -> Self {
        Self { column, ..self }
    }

    /// Change a breakpoint of a file.
    pub(super) fn of(point: &Breakpoint) -> Self {
        Self {
            column: point.column,
            expected_id: Some(point.id.clone()),
            ..Self::new(Target::File(point.path.clone()), point.line, None)
        }
    }

    fn field(&self) -> Field {
        self.field.unwrap_or(Field::Condition)
    }

    pub(in crate::workbench) fn prompt(&self) -> &'static str {
        match self.field() {
            Field::Condition => "Expression that must evaluate to true",
            Field::HitCondition => "Hit count or expression supported by your debugger",
            Field::LogMessage => "Log without stopping. Insert expressions in {braces}",
            Field::Trigger => "Choose the breakpoint that has to be hit first",
        }
    }

    pub(in crate::workbench) fn title(&self) -> String {
        let file = match &self.target {
            Target::File(path) => name(path),
            Target::Generated { title, .. } => title.clone(),
        };
        let place = match self.column {
            Some(column) => format!("{file}:{}:{column}", self.line),
            None => format!("{file}:{}", self.line),
        };
        let label = self.field().label();
        if self.field() == Field::Trigger {
            format!("{label} · {place}")
        } else {
            format!("{label} · {place}  —  Leave empty to clear")
        }
    }

    /// The rows below the input, and the one that Enter takes. Enter belongs
    /// to a typed text until the user walks to a row.
    pub(in crate::workbench) fn rows(&self, query: &str) -> (Vec<picker::Choice>, usize) {
        let row = |index: usize, title: &str, detail: &str| picker::Choice {
            index,
            title: title.to_owned(),
            detail: detail.lines().next().unwrap_or_default().to_owned(),
            ..Default::default()
        };
        if !matches!(self.target, Target::File(_)) {
            return (vec![], 0);
        }
        let field = self.field();
        let kinds = (FIELDS.iter().enumerate())
            .filter(|(_, other)| **other != field)
            .map(|(i, other)| {
                let text = self.texts.get(i).map(String::as_str).unwrap_or_default();
                row(i, other.row(), text)
            });
        if field != Field::Trigger {
            let rows: Vec<_> = kinds.collect();
            let count = rows.len();
            return (rows, count);
        }
        let query = query.trim().to_lowercase();
        let mut rows = vec![];
        if query.is_empty() {
            rows.push(row(NONE, "None", "Stop every time"));
        }
        for (i, other) in self.others.iter().enumerate() {
            if other.place.to_lowercase().contains(&query)
                || other.text.to_lowercase().contains(&query)
            {
                rows.push(row(NONE + 1 + i, &other.place, &other.text));
            }
        }
        rows.extend(kinds);
        (rows, 0)
    }

    /// The breakpoint with the entered texts.
    fn result(&self, old: Option<&Breakpoint>, trigger: Option<String>) -> Option<Breakpoint> {
        let Target::File(path) = &self.target else {
            return None;
        };
        let mut point = match old {
            Some(old) => old.clone(),
            None => Breakpoint {
                column: self.column,
                ..Breakpoint::new(path.clone(), self.line)
            },
        };
        let [condition, hit, log] = if self.field() == Field::Trigger {
            Default::default()
        } else {
            self.texts
                .clone()
                .map(|text| (!text.trim().is_empty()).then_some(text))
        };
        point.condition = condition;
        point.hit_condition = hit;
        point.log_message = log;
        point.triggered_by = trigger;
        Some(point)
    }
}

/// The three texts of a breakpoint in a source that a program made.
pub(super) fn generated_menu(target: &Target, line: usize) -> NativeMenu {
    let mut menu = NativeMenu::new();
    for field in &FIELDS[..3] {
        menu = menu.menu(
            format!("{}…", field.label()),
            Box::new(BreakpointEdit::new(target.clone(), line, Some(*field))),
        );
    }
    menu
}

impl Workbench {
    /// The text of a line, from its editor or from the disk.
    fn line_text(&self, path: &Path, line: usize, cx: &App) -> String {
        if let Some(doc) = self.index(path).and_then(|ix| self.tabs[ix].doc()) {
            let text = doc.editor.read(cx).text();
            return if line <= text.lines_len() {
                text.slice_line(line - 1).to_string().trim().to_owned()
            } else {
                String::new()
            };
        }
        let small = std::fs::metadata(path).is_ok_and(|file| file.len() < 1 << 20);
        let text = small.then(|| std::fs::read(path).ok()).flatten();
        let text = String::from_utf8_lossy(text.as_deref().unwrap_or_default());
        let line = text.lines().nth(line - 1);
        line.unwrap_or_default().trim().to_owned()
    }

    fn others(&self, edit: &BreakpointEdit, cx: &App) -> Vec<Other> {
        let points = self.debug.points.iter();
        points
            .filter(|point| {
                Some(&point.id) != edit.expected_id.as_ref() && point.log_message.is_none()
            })
            .map(|point| Other {
                id: point.id.clone(),
                place: format!(
                    "{}: {}",
                    self.workspace.project.relative(&point.path).display(),
                    point.line
                ),
                text: self.line_text(&point.path, point.line.max(1), cx),
            })
            .collect()
    }

    pub(in crate::workbench) fn edit_point(
        &mut self,
        action: &BreakpointEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut edit = action.clone();
        let mut chosen = None;
        match &action.target {
            Target::File(path) => {
                let point = match &action.expected_id {
                    Some(id) => match self.debug.point(id) {
                        Some(point) => Some(point),
                        None => return,
                    },
                    None if action.column.is_some() => None,
                    None => self.debug.on_line(path, action.line).next(),
                };
                if let Some(point) = point {
                    edit.expected_id = Some(point.id.clone());
                    edit.column = point.column;
                    edit.field.get_or_insert(Field::of(point));
                    edit.texts = [Field::Condition, Field::HitCondition, Field::LogMessage]
                        .map(|field| field.current(point).unwrap_or_default().to_owned());
                    chosen.clone_from(&point.triggered_by);
                }
                edit.others = self.others(&edit, cx);
            }
            Target::Generated { uri, session, .. } => {
                if Target::current(self).as_ref() != Some(&action.target) {
                    return;
                }
                let point = self.debug.generated.iter().find(|bp| {
                    &bp.session == session && &bp.uri == uri && bp.binding.line == action.line
                });
                edit.expected_id = point.map(|bp| bp.id.clone());
                if let Some(point) = point {
                    let field = edit.field();
                    edit.texts[field as usize] =
                        field.current(&point.binding).unwrap_or_default().to_owned();
                }
            }
        }
        let chosen = edit
            .others
            .iter()
            .position(|other| Some(&other.id) == chosen.as_ref());
        self.ask_point(edit, window, cx);
        if let Some(chosen) = chosen {
            self.selected = chosen + 1;
        }
    }

    fn ask_point(&mut self, edit: BreakpointEdit, window: &mut Window, cx: &mut Context<Self>) {
        let index = edit.field() as usize;
        let text = edit.texts.get(index).cloned().unwrap_or_default();
        self.pick_with_query(Picker::Breakpoint(edit), &text, window, cx);
    }

    pub(in crate::workbench) fn submit_point(
        &mut self,
        mut edit: BreakpointEdit,
        row: Option<usize>,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = edit.field() as usize;
        if let Some(text) = edit.texts.get_mut(index) {
            value.clone_into(text);
        }
        if let Some(field) = row.and_then(|row| FIELDS.get(row)) {
            edit.field = Some(*field);
            return self.ask_point(edit, window, cx);
        }
        if matches!(edit.target, Target::Generated { .. }) {
            if self.host.is_none()
                || Target::current(self).as_ref() != Some(&edit.target)
                || !self.require_trust(cx)
            {
                return;
            }
            let mut event = edit.target.event("edit", edit.line);
            event["expectedId"] = json!(edit.expected_id);
            event["field"] = json!(edit.field());
            event["value"] = json!(value);
            self.send(event);
            return;
        }
        let trigger = match row {
            Some(row) => edit.others.get(row.wrapping_sub(NONE + 1)),
            None => None,
        };
        // Nothing in the list has the typed text.
        if edit.field() == Field::Trigger && row.is_none() {
            return;
        }
        let trigger = trigger.map(|other| other.id.clone());
        // One of them can be gone by now.
        if trigger
            .as_ref()
            .is_some_and(|id| self.debug.point(id).is_none())
        {
            return;
        }
        let old = edit.expected_id.as_deref().map(|id| self.debug.point(id));
        let change = match old {
            Some(None) => return,
            Some(Some(old)) => edit.result(Some(old), trigger).map(Change::update),
            None => edit
                .result(None, trigger)
                .filter(Breakpoint::has_text)
                .map(Change::add),
        };
        if let Some(change) = change {
            self.change_points(&change, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(field: Field, texts: [&str; 3]) -> BreakpointEdit {
        BreakpointEdit {
            texts: texts.map(str::to_owned),
            others: ["one", "two"]
                .map(|id| Other {
                    id: id.into(),
                    place: format!("{id}.js: 4"),
                    text: format!("call({id})"),
                })
                .into(),
            ..BreakpointEdit::new(Target::File("/a.js".into()), 2, Some(field))
        }
    }

    #[test]
    fn an_input_changes_all_its_texts_at_once() {
        let new = edit(Field::Condition, ["v > 2", " ", "Value {v}"]);
        let mut point = new.result(None, None).unwrap();
        assert_eq!(point.condition.as_deref(), Some("v > 2"));
        assert_eq!(point.hit_condition, None);
        assert_eq!(point.log_message.as_deref(), Some("Value {v}"));
        assert_eq!(point.marker(), "debug/logpoint.svg");
        point.enabled = false;
        let waits = edit(Field::Trigger, ["v > 2", "", ""]);
        let waits = waits.result(Some(&point), Some("one".into())).unwrap();
        assert_eq!(waits.id, point.id);
        assert_eq!(waits.triggered_by.as_deref(), Some("one"));
        assert!(!waits.enabled && waits.condition.is_none() && waits.log_message.is_none());
        let again = edit(Field::HitCondition, ["", ">= 3", ""]);
        let again = again.result(Some(&waits), None).unwrap();
        assert_eq!(again.triggered_by, None);
        assert_eq!(again.hit_condition.as_deref(), Some(">= 3"));
    }

    #[test]
    fn a_typed_text_owns_enter_and_a_list_of_breakpoints_does_not() {
        let titles = |rows: &[picker::Choice]| {
            rows.iter()
                .map(|row| (row.index, row.title.clone()))
                .collect::<Vec<_>>()
        };
        let (rows, selected) = edit(Field::HitCondition, ["x", "", ""]).rows("3");
        assert_eq!(selected, 3);
        let kinds = [
            (0, "Expression…".to_owned()),
            (2, "Log Message…".to_owned()),
            (3, "Wait for Breakpoint…".to_owned()),
        ];
        assert_eq!(titles(&rows), kinds);
        assert_eq!(rows[0].detail, "x");
        let waits = edit(Field::Trigger, ["", "", ""]);
        let (rows, selected) = waits.rows("");
        assert_eq!(selected, 0);
        assert_eq!(
            titles(&rows)[..3],
            [
                (4, "None".to_owned()),
                (5, "one.js: 4".to_owned()),
                (6, "two.js: 4".to_owned()),
            ]
        );
        let (rows, _) = waits.rows("CALL(two");
        assert_eq!(rows[0].index, 6);
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn editing_starts_with_what_the_breakpoint_is_about() {
        let mut point = Breakpoint::new("/a.js".into(), 2);
        assert_eq!(Field::of(&point), Field::Condition);
        point.log_message = Some("x".into());
        assert_eq!(Field::of(&point), Field::LogMessage);
        point.hit_condition = Some("2".into());
        assert_eq!(Field::of(&point), Field::HitCondition);
        point.condition = Some("x".into());
        assert_eq!(Field::of(&point), Field::Condition);
        point.triggered_by = Some("a".into());
        assert_eq!(Field::of(&point), Field::Trigger);
        point.column = Some(7);
        let edit = BreakpointEdit::of(&point);
        assert!(edit.title().contains("a.js:2:7"));
    }
}
