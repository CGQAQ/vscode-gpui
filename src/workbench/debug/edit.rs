//! The widget below a line that asks when its breakpoint stops the program.
//! Each kind of question keeps what was typed for it.
use super::*;
use gpui::{Bounds, FocusHandle, KeyDownEvent, Pixels, Point, point, px};
use gpui_kit::component::input::TextareaState;
use points::Target;
use std::cell::Cell;

pub(crate) const ACCEPT: &str = "breakpointWidget.action.acceptInput";
pub(crate) const CLOSE: &str = "closeBreakpointWidget";
/// These work in the widget. The ones that close it work around it too.
pub(crate) const KEYS: [(&str, &str); 3] = [
    (ACCEPT, "enter"),
    (CLOSE, "escape"),
    (CLOSE, "shift-escape"),
];
pub(crate) const CONTEXT: &str = "BreakpointWidget";
/// The widget and the text that it is in.
pub(crate) const AROUND: &str = "AroundBreakpointWidget";

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::workbench) enum Field {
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

impl Field {
    fn current(self, bp: &SourceBinding) -> Option<&str> {
        match self {
            Self::Condition => bp.condition.as_deref(),
            Self::HitCondition => bp.hit_condition.as_deref(),
            Self::LogMessage => bp.log_message.as_deref(),
            Self::Trigger => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Condition => "Expression",
            Self::HitCondition => "Hit Count",
            Self::LogMessage => "Log Message",
            Self::Trigger => "Wait for Breakpoint",
        }
    }

    fn entry(self) -> &'static str {
        match self {
            Self::Condition => "Breakpoint Condition…",
            Self::HitCondition => "Hit Count…",
            Self::LogMessage => "Log Message…",
            Self::Trigger => "Wait for Breakpoint…",
        }
    }

    /// What the input says while it is empty.
    pub fn hint(self, accept: &str, close: &str) -> String {
        let what = match self {
            Self::HitCondition => "Break when hit count condition is met.",
            Self::LogMessage => {
                "Message to log when breakpoint is hit. Expressions within {} are interpolated."
            }
            _ => "Break when expression evaluates to true.",
        };
        format!("{what} '{accept}' to accept, '{close}' to cancel.")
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

/// The breakpoint that a menu or a command wants to change.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct BreakpointEdit {
    target: Target,
    line: usize,
    column: Option<usize>,
    /// None is what the breakpoint is mostly about.
    field: Option<Field>,
    /// Without one, the widget makes a new breakpoint.
    point: Option<String>,
}

impl BreakpointEdit {
    fn new(target: Target, line: usize, field: Option<Field>) -> Self {
        Self {
            target,
            line,
            column: None,
            field,
            point: None,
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
    pub(in crate::workbench) fn of(point: &Breakpoint) -> Self {
        Self {
            column: point.column,
            point: Some(point.id.clone()),
            ..Self::new(Target::File(point.path.clone()), point.line, None)
        }
    }
}

/// The three texts of a breakpoint in a source that a program made.
pub(super) fn generated_menu(target: &Target, line: usize) -> NativeMenu {
    let mut menu = NativeMenu::new();
    for field in &FIELDS[..3] {
        menu = menu.menu(
            field.entry(),
            Box::new(BreakpointEdit::new(target.clone(), line, Some(*field))),
        );
    }
    menu
}

/// What the lists of the widget choose.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = breakpoint_widget, no_json)]
pub(in crate::workbench) enum Choice {
    Field(Field),
    /// The breakpoint that has to be hit first.
    Trigger(Option<String>),
    Mode(String),
}

/// The parts of the widget besides its input. All but the last are lists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Part {
    Fields,
    Triggers,
    Modes,
    Ok,
}

/// An entry of a list, and more about it.
pub(in crate::workbench) struct Entry {
    pub choice: Choice,
    pub label: String,
    pub detail: String,
}

impl Entry {
    fn new(choice: Choice, label: &str) -> Self {
        Self {
            choice,
            label: label.to_owned(),
            detail: String::new(),
        }
    }
}

#[derive(Default)]
struct Answers {
    texts: [String; 3],
    trigger: Option<String>,
    mode: Option<String>,
}

impl Answers {
    /// The breakpoint with the entered texts. One that waits for another has
    /// no texts.
    fn give(&self, field: Field, point: &mut Breakpoint) {
        let is_trigger = field == Field::Trigger;
        let [condition, hit, log] = match is_trigger {
            true => Default::default(),
            false => (self.texts.clone()).map(|text| (!text.trim().is_empty()).then_some(text)),
        };
        point.condition = condition;
        point.hit_condition = hit;
        point.log_message = log;
        point.triggered_by = self.trigger.clone().filter(|_| is_trigger);
        point.mode.clone_from(&self.mode);
    }
}

pub(in crate::workbench) struct Widget {
    target: Target,
    pub line: usize,
    column: Option<usize>,
    point: Option<String>,
    pub field: Field,
    answers: Answers,
    pub editor: Entity<EditorState>,
    pub input: Entity<TextareaState>,
    pub focus: [FocusHandle; 4],
    /// Where the parts were drawn, for their menus.
    pub places: [Place; 4],
    /// What the input asks for, and its keys.
    pub hint: SharedString,
    /// Bring all of it into sight when it is drawn next.
    pub reveal: Rc<Cell<bool>>,
    /// Where all of it was drawn.
    pub area: Place,
}

pub(in crate::workbench) type Place = Rc<Cell<Bounds<Pixels>>>;

impl Widget {
    /// The text belongs to its kind, also after the user went to another one.
    fn remember(&mut self, cx: &App) {
        if let Some(text) = self.answers.texts.get_mut(self.field as usize) {
            *text = self.input.read(cx).value().to_string();
        }
    }
}

impl Debugger {
    /// Whether the breakpoint that the widget changes is still there.
    fn has_widget_point(&self, widget: &Widget) -> bool {
        let Some(id) = &widget.point else {
            return true;
        };
        match widget.target {
            Target::File(_) => self.point(id).is_some(),
            Target::Generated { .. } => self.generated.iter().any(|point| &point.id == id),
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn edit_point(
        &mut self,
        action: &BreakpointEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Target::File(path) = &action.target {
            let later = action.clone();
            if self.goes_later(path, window, cx, move |app, w, cx| {
                app.edit_point(&later, w, cx);
            }) {
                return;
            }
        }
        let mut answers = Answers::default();
        let (mut field, mut line, mut column) = (action.field, action.line, action.column);
        let id = match &action.target {
            Target::File(path) => {
                let point = match &action.point {
                    Some(id) => match self.debug.point(id) {
                        Some(point) => Some(point),
                        None => return,
                    },
                    None if column.is_some() => None,
                    None => self.debug.on_line(path, line).next(),
                };
                if let Some(point) = point {
                    field.get_or_insert(Field::of(point));
                    (line, column) = (point.line, point.column);
                    answers.texts = [Field::Condition, Field::HitCondition, Field::LogMessage]
                        .map(|field| field.current(point).unwrap_or_default().to_owned());
                    answers.trigger.clone_from(&point.triggered_by);
                    answers.mode.clone_from(&point.mode);
                }
                let id = point.map(|point| point.id.clone());
                if answers.trigger.is_none() {
                    answers.trigger = self.triggers(id.as_deref()).next().map(|p| p.id.clone());
                }
                id
            }
            Target::Generated { uri, session, .. } => {
                let point = self.debug.generated.iter().find(|point| {
                    &point.session == session && &point.uri == uri && point.binding.line == line
                });
                if let (Some(point), Some(field)) = (point, field)
                    && let Some(text) = answers.texts.get_mut(field as usize)
                {
                    let known = field.current(&point.binding).unwrap_or_default();
                    known.clone_into(text);
                }
                point.map(|point| point.id.clone())
            }
        };
        let Some(editor) = self.editor_for(&action.target, line, window, cx) else {
            return;
        };
        self.close_point_widget(window, cx);
        let input = cx.new(|cx| TextareaState::new(window, cx));
        cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        self.debug.widget = Some(Widget {
            target: action.target.clone(),
            line,
            column,
            point: id,
            field: field.unwrap_or(Field::Condition),
            answers,
            editor,
            input,
            focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            places: Default::default(),
            hint: SharedString::default(),
            reveal: Rc::new(Cell::new(true)),
            area: Rc::default(),
        });
        self.show_widget_answer(window, cx);
    }

    /// The editor of a source, with the source open.
    fn editor_for(
        &mut self,
        target: &Target,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<EditorState>> {
        if Target::current(self).as_ref() != Some(target) {
            let Target::File(path) = target else {
                return None;
            };
            let place = Pos {
                line: line.saturating_sub(1),
                character: 0,
            };
            let placement = host::Placement::default();
            self.open_file_as(path, Some(place), false, placement, window, cx)?;
        }
        self.tabs.get(self.active)?.source_editor().cloned()
    }

    /// Put the text of the chosen kind into the input.
    fn show_widget_answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keys = [(ACCEPT, "Enter"), (CLOSE, "Escape")].map(|(id, usual)| {
            let own = self.palette_shortcut(id, "", cx);
            if own.is_empty() { usual.into() } else { own }
        });
        let Some(widget) = &mut self.debug.widget else {
            return;
        };
        let text = widget.answers.texts.get(widget.field as usize).cloned();
        let Some(text) = text else {
            window.focus(&widget.focus[Part::Triggers as usize], cx);
            return cx.notify();
        };
        let hint = phrase(&widget.field.hint(&keys[0], &keys[1])).into_owned();
        widget.hint = hint.clone().into();
        widget.input.update(cx, |input, cx| {
            input.set_placeholder(hint, window, cx);
            let end = text.len();
            input.set_value(text, window, cx);
            input.set_selected_range(end..end, cx);
        });
        window.focus(&widget.input.focus_handle(cx), cx);
        cx.notify();
    }

    /// Breakpoints that another one can wait for. A log point never stops.
    fn triggers<'a>(&'a self, id: Option<&'a str>) -> impl Iterator<Item = &'a Breakpoint> {
        let points = self.debug.points.iter();
        points.filter(move |point| Some(point.id.as_str()) != id && point.log_message.is_none())
    }

    /// Whether the debuggers offer more than one way to stop.
    pub(in crate::workbench) fn widget_has_modes(&self) -> bool {
        let widget = self.debug.widget.as_ref();
        widget.is_some_and(|widget| matches!(widget.target, Target::File(_)))
            && self.debug.source_modes().count() > 1
    }

    /// What a list of the widget offers, and which one is chosen.
    pub(in crate::workbench) fn widget_entries(
        &self,
        part: Part,
        cx: &App,
    ) -> (Vec<Entry>, Option<usize>) {
        let Some(widget) = &self.debug.widget else {
            return (vec![], None);
        };
        match part {
            Part::Ok => (vec![], None),
            Part::Fields => {
                let fields = match widget.target {
                    Target::File(_) => &FIELDS[..],
                    Target::Generated { .. } => &FIELDS[..3],
                };
                let entries = fields.iter();
                let entries = entries.map(|field| Entry::new(Choice::Field(*field), field.label()));
                (entries.collect(), Some(widget.field as usize))
            }
            Part::Triggers => {
                let mut entries = vec![Entry::new(Choice::Trigger(None), "None")];
                let points: Vec<_> = self.triggers(widget.point.as_deref()).collect();
                let wanted = widget.answers.trigger.as_ref();
                let at = points.iter().position(|point| Some(&point.id) == wanted);
                entries.extend(points.into_iter().map(|point| {
                    let label = |file: &Path| self.workspace.project.label(file);
                    let file = self.debug.source_label(&point.path, label);
                    let text = self.point_text(point, cx);
                    Entry {
                        choice: Choice::Trigger(Some(point.id.clone())),
                        label: format!("{file}: {}", point.line),
                        detail: text.trim().to_owned(),
                    }
                }));
                (entries, Some(at.map_or(0, |at| at + 1)))
            }
            Part::Modes => {
                let modes: Vec<_> = self.debug.source_modes().collect();
                let wanted = widget.answers.mode.as_ref();
                let at = modes.iter().position(|mode| Some(&mode.mode) == wanted);
                let entry = |mode: &&host::debug::Mode| {
                    Entry::new(Choice::Mode(mode.mode.clone()), &mode.label)
                };
                (modes.iter().map(entry).collect(), at)
            }
        }
    }

    pub(in crate::workbench) fn choose_in_widget(
        &mut self,
        choice: &Choice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(widget) = &mut self.debug.widget else {
            return;
        };
        match choice {
            Choice::Field(field) if *field != widget.field => {
                widget.remember(cx);
                widget.field = *field;
                return self.show_widget_answer(window, cx);
            }
            Choice::Field(_) => {}
            Choice::Trigger(id) => widget.answers.trigger.clone_from(id),
            Choice::Mode(mode) => widget.answers.mode = Some(mode.clone()),
        }
        cx.notify();
    }

    /// The menu of a list, below it.
    pub(in crate::workbench) fn show_widget_menu(
        &self,
        part: Part,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (entries, at) = self.widget_entries(part, cx);
        let Some(widget) = &self.debug.widget else {
            return;
        };
        let mut menu = NativeMenu::new();
        for (ix, entry) in entries.into_iter().enumerate() {
            let label = match entry.detail.is_empty() {
                true => entry.label,
                false => format!("{} · {}", entry.label, entry.detail),
            };
            menu = menu.menu_with_check(label, at == Some(ix), Box::new(entry.choice));
        }
        let place = widget.places[part as usize].get();
        let corner = point(place.left(), place.bottom() + px(2.));
        menu_key::show("breakpoint", menu, corner, window, cx);
    }

    pub(in crate::workbench) fn widget_key(
        &mut self,
        part: Part,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        match (part, key) {
            (Part::Ok, "enter" | "space") if !mods.modified() => {
                self.widget_command(ACCEPT, window, cx);
            }
            (Part::Ok, _) => return,
            (_, "enter" | "space") if !mods.modified() => self.show_widget_menu(part, window, cx),
            (_, "down" | "up") if mods.alt => self.show_widget_menu(part, window, cx),
            (_, "down" | "up" | "home" | "end") if !mods.modified() => {
                let (entries, at) = self.widget_entries(part, cx);
                let next = list::step(entries.len(), at, key);
                if let Some(entry) = next.and_then(|next| entries.get(next)) {
                    self.choose_in_widget(&entry.choice, window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Keep what was entered, or leave the breakpoint as it was.
    pub(super) fn widget_command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if id == ACCEPT {
            if let Some(widget) = &mut self.debug.widget {
                widget.remember(cx);
            }
            self.keep_answers(cx);
        }
        let editor = (self.debug.widget.take()).map(|widget| widget.editor);
        if let Some(editor) = editor {
            window.focus(&editor.focus_handle(cx), cx);
            cx.notify();
        }
    }

    fn keep_answers(&mut self, cx: &mut Context<Self>) {
        let Some(widget) = &self.debug.widget else {
            return;
        };
        let Target::File(path) = &widget.target else {
            let text = widget.answers.texts.get(widget.field as usize);
            let mut event = widget.target.event("edit", widget.line);
            event["expectedId"] = json!(widget.point);
            event["field"] = json!(widget.field);
            event["value"] = json!(text);
            if Target::current(self).as_ref() == Some(&widget.target)
                && self.host.is_some()
                && self.require_trust_in_folder(cx)
            {
                self.send(event);
            }
            return;
        };
        let old = widget.point.as_deref().and_then(|id| self.debug.point(id));
        let mut point = match (&widget.point, old) {
            (Some(_), None) => return,
            (_, Some(old)) => old.clone(),
            (None, None) => Breakpoint {
                column: widget.column,
                ..Breakpoint::new(path.clone(), widget.line)
            },
        };
        widget.answers.give(widget.field, &mut point);
        // The other one can be gone by now.
        let waits = point.triggered_by.take();
        point.triggered_by = waits.filter(|id| self.debug.point(id).is_some());
        let change = match widget.point {
            Some(_) => Change::update(point),
            None => Change::add(point),
        };
        self.change_points(&change, cx);
    }

    pub(super) fn close_point_widget(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(widget) = self.debug.widget.take() else {
            return;
        };
        let handles = widget.focus.iter();
        if handles.clone().any(|focus| focus.is_focused(window))
            || widget.input.focus_handle(cx).is_focused(window)
        {
            self.focus_editor(window, cx);
        }
        cx.notify();
    }

    /// The widget goes with its breakpoint, and when its editor shows
    /// something else.
    pub(in crate::workbench) fn sync_point_widget(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(widget) = &self.debug.widget else {
            return;
        };
        let mut tabs = self.tabs.iter();
        let ix = tabs.position(|tab| tab.has_editor(&widget.editor));
        let is_shown = ix.is_some_and(|ix| {
            // A cell can be in a section that is folded now.
            let book = self.tabs[ix].book();
            let cell = book.and_then(|book| Some((book, book.cell_with(&widget.editor)?)));
            cell.is_none_or(|(book, cell)| book.has_text_of(cell))
        });
        let is_shown = ix.filter(|_| is_shown).is_some_and(|ix| {
            let group = self.groups.group_of(ix);
            group.is_some_and(|group| self.groups.selected(group) == Some(ix))
        });
        if !is_shown || !self.debug.has_widget_point(widget) {
            self.close_point_widget(window, cx);
        }
    }

    /// The line above the widget, and how many rows it takes.
    pub(in crate::workbench) fn point_widget_rows(
        &self,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> Option<(usize, usize)> {
        let widget = (self.debug.widget.as_ref()).filter(|widget| widget.editor == *editor)?;
        let point = widget.point.as_deref().and_then(|id| self.debug.point(id));
        let line = point.map_or(widget.line, |point| point.line);
        let last = editor.read(cx).text().lines_len().saturating_sub(1);
        let rows = match widget.field {
            Field::Trigger => 1,
            _ => widget.input.read(cx).text().lines_len().max(1),
        };
        Some((line.saturating_sub(1).min(last), rows + 1))
    }

    /// Clicks on the widget are not for the text and the margin under it.
    pub(in crate::workbench) fn is_on_point_widget(&self, at: Point<Pixels>) -> bool {
        let widget = self.debug.widget.as_ref();
        widget.is_some_and(|widget| widget.area.get().contains(&at))
    }

    pub(in crate::workbench) fn point_widget_context(
        &self,
        window: &Window,
        cx: &App,
    ) -> [(&'static str, bool); 2] {
        let widget = self.debug.widget.as_ref();
        let has_input = |widget: &Widget| widget.input.focus_handle(cx).is_focused(window);
        [
            ("breakpointWidgetVisible", widget.is_some()),
            ("inBreakpointWidget", widget.is_some_and(has_input)),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(texts: [&str; 3], trigger: Option<&str>, field: Field) -> Breakpoint {
        let answers = Answers {
            texts: texts.map(str::to_owned),
            trigger: trigger.map(str::to_owned),
            mode: Some("hard".into()),
        };
        let mut point = Breakpoint::new("/a.js".into(), 2);
        point.enabled = false;
        answers.give(field, &mut point);
        point
    }

    #[test]
    fn the_widget_changes_all_texts_at_once() {
        let all = point(["v > 2", " ", "Value {v}"], Some("one"), Field::Condition);
        assert_eq!(all.condition.as_deref(), Some("v > 2"));
        assert_eq!(all.hit_condition, None);
        assert_eq!(all.log_message.as_deref(), Some("Value {v}"));
        assert_eq!(all.marker(), "debug/logpoint.svg");
        // The one that it could wait for is only offered.
        assert_eq!(all.triggered_by, None);
        assert_eq!(all.mode.as_deref(), Some("hard"));
        let waits = point(["v > 2", "", ""], Some("one"), Field::Trigger);
        assert_eq!(waits.triggered_by.as_deref(), Some("one"));
        assert!(!waits.enabled && waits.condition.is_none() && waits.log_message.is_none());
    }

    #[test]
    fn a_hint_names_the_keys() {
        assert_eq!(
            Field::Condition.hint("Enter", "Escape"),
            "Break when expression evaluates to true. 'Enter' to accept, 'Escape' to cancel."
        );
        let log = Field::LogMessage.hint("Ctrl+Enter", "Escape");
        assert!(
            log.contains("within {} are")
                && log.ends_with("'Ctrl+Enter' to accept, 'Escape' to cancel.")
        );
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
        assert_eq!((edit.line, edit.column), (2, Some(7)));
    }
}
