//! Commands for breakpoints, and what a click beside a line does.
use super::*;
use gpui::{Modifiers, OperatingSystem};
use points::Target;

const TOGGLE_ALL: &str = "workbench.debug.viewlet.action.toggleBreakpointsActivatedAction";
const REMOVE_ALL: &str = "workbench.debug.viewlet.action.removeAllBreakpoints";
const ENABLE_ALL: &str = "workbench.debug.viewlet.action.enableAllBreakpoints";
const DISABLE_ALL: &str = "workbench.debug.viewlet.action.disableAllBreakpoints";
const REAPPLY: &str = "workbench.debug.viewlet.action.reapplyBreakpointsAction";
const TRIGGER: &str = "editor.debug.action.triggerByBreakpoint";
const EDIT: &str = "editor.debug.action.editBreakpoint";
const INLINE: &str = "editor.debug.action.toggleInlineBreakpoint";
const NEXT: &str = "editor.debug.action.goToNextBreakpoint";
const PREVIOUS: &str = "editor.debug.action.goToPreviousBreakpoint";
const SWITCH_LINE: &str = "debug.enableOrDisableBreakpoint";
pub(in crate::workbench) const PRESENTATION: &str =
    "workbench.debug.viewlet.action.toggleBreakpointsPresentation";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(
        id,
        TOGGLE_ALL
            | REMOVE_ALL
            | ENABLE_ALL
            | DISABLE_ALL
            | REAPPLY
            | TRIGGER
            | EDIT
            | INLINE
            | NEXT
            | PREVIOUS
            | SWITCH_LINE
            | PRESENTATION
            | memory_range::ADD
            | exception_box::CLOSE
            | edit::ACCEPT
            | edit::CLOSE
    ) || list::handles(id)
        || value_commands::handles(id)
        || selection::handles(id)
        || stack::handles(id)
        || disassembly::handles(id)
        || id == scripts::COLLAPSE
}

/// Commands that work for a chosen row or have no name in Code - OSS.
pub(in crate::workbench) fn hidden(id: &str) -> bool {
    matches!(
        id,
        SWITCH_LINE
            | exception_box::CLOSE
            | edit::ACCEPT
            | edit::CLOSE
            | scripts::COLLAPSE
            | "debug.chooseLaunch"
    ) || disassembly::needs_row(id)
        || list::handles(id)
        || value_commands::handles(id)
        || (stack::handles(id) && !stack::is_part(id))
}

/// The keys in the lists of Run and Debug, with the list that each belongs to.
pub(crate) fn keys(
    os: OperatingSystem,
) -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    let points = list::keys(os).map(|(id, key)| (id, key, "Breakpoints"));
    points.chain(value_commands::keys(os))
}

/// Commands that work in an editor only.
pub(crate) fn in_editor(id: &str) -> bool {
    id == INLINE
}

/// What an entry of a menu does to the breakpoints of a line.
#[derive(Clone, Debug, PartialEq)]
enum Act {
    Add,
    Remove(String),
    Switch(String, bool),
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct PointAction {
    path: PathBuf,
    line: usize,
    column: Option<usize>,
    act: Act,
}

fn kind(point: &Breakpoint) -> &'static str {
    match point.log_message {
        Some(_) => "Logpoint",
        None => "Breakpoint",
    }
}

fn verb(enabled: bool) -> &'static str {
    if enabled { "Disable" } else { "Enable" }
}

/// The entries for a line, with the breakpoints that are there.
fn line_menu(
    points: &[&Breakpoint],
    path: &Path,
    line: usize,
    column: Option<usize>,
) -> NativeMenu {
    let menu = NativeMenu::new();
    let act = |act| -> Box<dyn gpui::Action> {
        Box::new(PointAction {
            path: path.to_owned(),
            line,
            column,
            act,
        })
    };
    let remove = |point: &Breakpoint| act(Act::Remove(point.id.clone()));
    let edit = |point: &Breakpoint| Box::new(BreakpointEdit::of(point));
    let switch = |point: &Breakpoint| act(Act::Switch(point.id.clone(), !point.enabled));
    match points {
        [] => {
            let add = |action| {
                let target = Target::File(path.to_owned());
                Box::new(BreakpointEdit::from_command(action, target, line).at(column))
            };
            menu.menu("Add Breakpoint", act(Act::Add))
                .menu("Add Conditional Breakpoint…", add("condition"))
                .menu("Add Logpoint…", add("logMessage"))
                .menu("Add Triggered Breakpoint…", add("trigger"))
        }
        [point] => menu
            .menu(format!("Remove {}", kind(point)), remove(point))
            .menu(format!("Edit {}…", kind(point)), edit(point))
            .menu(
                format!("{} {}", verb(point.enabled), kind(point)),
                switch(point),
            ),
        points => {
            let place = |point: &Breakpoint| match point.column {
                Some(column) => format!("Inline Breakpoint on Column {column}"),
                None => "Line Breakpoint".to_owned(),
            };
            let (mut removes, mut edits, mut switches) =
                (NativeMenu::new(), NativeMenu::new(), NativeMenu::new());
            for point in points {
                removes = removes.menu(format!("Remove {}", place(point)), remove(point));
                edits = edits.menu(format!("Edit {}", place(point)), edit(point));
                switches = switches.menu(
                    format!("{} {}", verb(point.enabled), place(point)),
                    switch(point),
                );
            }
            menu.submenu("Remove Breakpoints", removes)
                .submenu("Edit Breakpoints", edits)
                .submenu("Enable/Disable Breakpoints", switches)
        }
    }
}

/// What a click beside a line means.
#[derive(Debug, PartialEq)]
enum Click {
    Nothing,
    Add,
    /// Ask for a text or for another breakpoint first.
    Ask(&'static str),
    Edit,
    Switch(bool),
    Remove,
    /// Ask before a condition gets lost.
    Confirm,
}

fn click(
    points: &[&Breakpoint],
    button: MouseButton,
    modifiers: Modifiers,
    middle: Option<&str>,
) -> Click {
    if points.is_empty() {
        return match button {
            _ if modifiers.alt => Click::Ask("condition"),
            MouseButton::Middle => match middle {
                Some("none") => Click::Nothing,
                Some("conditionalBreakpoint") => Click::Ask("condition"),
                Some("triggeredBreakpoint") => Click::Ask("trigger"),
                _ => Click::Ask("logMessage"),
            },
            _ => Click::Add,
        };
    }
    let enabled = points.iter().any(|point| point.enabled);
    if modifiers.alt {
        Click::Edit
    } else if modifiers.shift {
        Click::Switch(!enabled)
    } else if points.iter().any(|point| point.has_text()) {
        Click::Confirm
    } else if enabled {
        Click::Remove
    } else {
        Click::Switch(true)
    }
}

impl Debugger {
    /// Whether files in this language can have breakpoints. Before the
    /// extensions are there, nobody knows yet.
    fn takes_points(&self, language: &str, everywhere: bool) -> bool {
        !matches!(language, "" | "jsonc" | "log")
            && (everywhere
                || self
                    .languages
                    .as_ref()
                    .is_none_or(|all| all.iter().any(|other| other == language)))
    }
}

impl Workbench {
    pub(super) fn change_points(&mut self, change: &Change, cx: &mut Context<Self>) {
        change
            .added
            .iter()
            .for_each(|point| self.learn_cell(&point.path));
        self.say_points(change, cx);
        self.debug.apply(change);
        if self.host.is_some() {
            self.send(change.event());
        }
        self.sync_debug_markers(cx);
        cx.notify();
    }

    /// Whether the active editor can have breakpoints.
    fn can_break(&self) -> bool {
        let doc = self.tabs.get(self.active).and_then(Tab::source_text);
        doc.is_some_and(|doc| self.can_break_in(doc))
    }

    pub(super) fn can_break_in(&self, doc: &Document) -> bool {
        let (path, language) = (doc.place(), doc.language());
        let everywhere = self
            .settings
            .at(path, "debug.allowBreakpointsEverywhere", language)
            == true;
        self.debug.takes_points(language, everywhere)
    }

    /// Say why nothing happens.
    fn refuse_point(&mut self, cx: &mut Context<Self>) {
        self.message(
            "info",
            "No debugger supports breakpoints in this language. Turn on debug.allowBreakpointsEverywhere to set them anyway.",
            cx,
        );
    }

    /// Remove the breakpoints of a line, or add one.
    pub(in crate::workbench) fn toggle_point(
        &mut self,
        path: PathBuf,
        line: usize,
        cx: &mut Context<Self>,
    ) {
        let ids: Vec<_> = self
            .debug
            .on_line(&path, line)
            .map(|point| point.id.clone())
            .collect();
        let change = if ids.is_empty() {
            Change::add(Breakpoint::new(path, line))
        } else {
            Change::remove(ids)
        };
        self.change_points(&change, cx);
    }

    /// A command for the line of the cursor.
    pub(super) fn editor_point(
        &mut self,
        action: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(target) = Target::current(self) else {
            return false;
        };
        let line = match &self.tabs[self.active] {
            Tab::Virtual(doc) => doc.current(cx).1.line + 1,
            tab => tab.source_text().unwrap().current_selection(cx).1.line + 1,
        };
        if let Target::File(path) = &target {
            let is_new = self.debug.on_line(path, line).next().is_none();
            if !self.can_break() && (is_new || action != "toggle") {
                self.refuse_point(cx);
                return true;
            }
        }
        match (action, target) {
            ("toggle", Target::File(path)) => self.toggle_point(path, line, cx),
            ("toggle", target) => self.toggle_generated(&target, line, cx),
            (action, target) => {
                self.edit_point(
                    &BreakpointEdit::from_command(action, target, line),
                    window,
                    cx,
                );
            }
        }
        true
    }

    fn toggle_generated(&mut self, target: &Target, line: usize, cx: &mut Context<Self>) {
        if self.require_trust_in_folder(cx) {
            self.send(target.event("toggle", line));
        }
    }

    pub(in crate::workbench) fn point_action(
        &mut self,
        action: &PointAction,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let change = match &action.act {
            Act::Add => Change::add(Breakpoint {
                column: action.column,
                ..Breakpoint::new(action.path.clone(), action.line)
            }),
            Act::Remove(id) => Change::remove(vec![id.clone()]),
            Act::Switch(id, enable) => self.debug.switch(std::slice::from_ref(id), *enable),
        };
        self.change_points(&change, cx);
    }

    pub(in crate::workbench) fn debug_list_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            TOGGLE_ALL => self.activate_points(self.debug.is_inactive, cx),
            REAPPLY => self.activate_points(true, cx),
            REMOVE_ALL => self.change_points(&self.debug.remove_all(), cx),
            ENABLE_ALL => self.change_points(&self.debug.switch_all(true), cx),
            DISABLE_ALL => self.change_points(&self.debug.switch_all(false), cx),
            TRIGGER => {
                self.editor_point("trigger", window, cx);
            }
            PRESENTATION => self.switch_presentation(cx),
            memory_range::ADD => self.ask_memory(None, window, cx),
            exception_box::CLOSE => self.close_exception(window, cx),
            edit::ACCEPT | edit::CLOSE => self.widget_command(id, window, cx),
            scripts::COLLAPSE => self.collapse_scripts(cx),
            NEXT | PREVIOUS => self.go_to_point(id == NEXT, window, cx),
            EDIT | INLINE | SWITCH_LINE => self.cursor_point(id, window, cx),
            _ if value_commands::handles(id) => self.value_command(id, window, cx),
            _ if selection::handles(id) => self.selection_command(id, window, cx),
            _ if stack::handles(id) => self.stack_command(id, window, cx),
            _ if disassembly::handles(id) => self.disassembly_command(id, window, cx),
            _ => self.point_list_command(id, window, cx),
        }
    }

    fn activate_points(&mut self, value: bool, cx: &mut Context<Self>) {
        self.debug.is_inactive = !value;
        self.send(json!({"type":"debug","action":"activate","value":value}));
        self.sync_debug_markers(cx);
        cx.notify();
    }

    /// Commands that depend on the exact place of the cursor.
    fn cursor_point(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::source_text) else {
            return;
        };
        let Some(path) = doc.source().map(Path::to_owned) else {
            return;
        };
        let at = doc.current_selection(cx).1;
        let line = at.line + 1;
        if id == INLINE {
            let column = (at.character > 0).then_some(at.character + 1);
            self.add_inline(path, line, column, cx);
            return;
        }
        if id == SWITCH_LINE {
            let point = self.debug.on_line(&path, line).next();
            if let Some((id, enabled)) = point.map(|point| (point.id.clone(), point.enabled)) {
                let change = self.debug.switch(&[id], !enabled);
                self.change_points(&change, cx);
            }
            return;
        }
        let nearest = self
            .debug
            .on_line(&path, line)
            .min_by_key(|point| point.column.unwrap_or(1).abs_diff(at.character + 1));
        if let Some(edit) = nearest.map(BreakpointEdit::of) {
            self.edit_point(&edit, window, cx);
        }
    }

    pub(super) fn add_inline(
        &mut self,
        path: PathBuf,
        line: usize,
        column: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        if !self.can_break() {
            self.refuse_point(cx);
            return;
        }
        let taken = self
            .debug
            .on_line(&path, line)
            .any(|point| point.column == column);
        if !taken {
            let point = Breakpoint {
                column,
                ..Breakpoint::new(path, line)
            };
            self.change_points(&Change::add(point), cx);
        }
    }

    fn go_to_point(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::source_text) else {
            return;
        };
        let line = doc.current_selection(cx).1.line + 1;
        let path = doc.source().unwrap_or(Path::new("")).to_owned();
        self.learn_cell(&path);
        if let Some(id) = self
            .debug
            .neighbor(&path, line, forward)
            .map(|point| point.id.clone())
        {
            self.open_point(&id, host::Placement::default(), window, cx);
        }
    }

    /// Show a breakpoint, with its line selected.
    pub(in crate::workbench) fn open_point(
        &mut self,
        id: &str,
        placement: host::Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(point) = self.debug.point(id) else {
            return;
        };
        let (path, start, whole) = (point.path.clone(), point.pos(), point.column.is_none());
        let (id, later) = (id.to_owned(), placement.clone());
        if self.goes_later(&path, window, cx, move |app, w, cx| {
            app.open_point(&id, later, w, cx);
        }) {
            return;
        }
        let Some(ix) = self.open_file_as(&path, Some(start), false, placement, window, cx) else {
            return;
        };
        if whole && let Some(doc) = self.tabs.get(ix).and_then(Tab::source_text) {
            let text = doc.editor.read(cx).text();
            if start.line < text.lines_len() {
                let end = Pos::at(text, text.line_end_offset(start.line));
                self.set_selection(ix, start, end, cx);
            }
        }
    }

    pub(super) fn point_menu(
        &self,
        points: &[&Breakpoint],
        path: &Path,
        line: usize,
        column: Option<usize>,
        cx: &mut Context<Self>,
    ) -> NativeMenu {
        let menu = line_menu(points, path, line, column);
        match self.line_target(line, cx) {
            Some(target) => menu.separator().menu("Run to Line", Box::new(target)),
            None => menu,
        }
    }

    /// The menu beside a line that can't have breakpoints.
    fn plain_line_menu(&mut self, line: usize, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let has = self.has_line_menu() || !self.tests_menu_here(line).is_empty();
        if has {
            self.show_line_menu(NativeMenu::new(), line, w, cx);
        }
        has
    }

    /// A click in the column for icons. False leaves it to the editor.
    pub(in crate::workbench) fn gutter_point(
        &mut self,
        line: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_menu = event.button == MouseButton::Right;
        let Some(target) = Target::current(self) else {
            return is_menu && self.plain_line_menu(line, window, cx);
        };
        let Target::File(path) = &target else {
            match event.button {
                MouseButton::Right => {
                    generated_menu(&target, line).show(window.mouse_position(), window, cx);
                }
                MouseButton::Left => self.toggle_generated(&target, line, cx),
                _ => return false,
            }
            return true;
        };
        let points: Vec<_> = self.debug.on_line(path, line).collect();
        if points.is_empty() && !self.can_break() {
            return is_menu && self.plain_line_menu(line, window, cx);
        }
        if is_menu {
            let menu = self.point_menu(&points, path, line, None, cx);
            self.show_line_menu(menu, line, window, cx);
            return true;
        }
        let doc = self.tabs[self.active].source_text();
        let middle = self.settings.at(
            doc.and_then(Document::place),
            "debug.gutterMiddleClickAction",
            doc.map(Document::language).unwrap_or_default(),
        );
        let ids: Vec<_> = points.iter().map(|point| point.id.clone()).collect();
        match click(&points, event.button, event.modifiers, middle.as_str()) {
            // The editor would select a column with the middle button.
            Click::Nothing => {}
            Click::Add => self.toggle_point(path.clone(), line, cx),
            Click::Ask(action) => {
                let edit = BreakpointEdit::from_command(action, target, line);
                self.edit_point(&edit, window, cx);
            }
            Click::Edit => {
                let edit = BreakpointEdit::of(points[0]);
                self.edit_point(&edit, window, cx);
            }
            Click::Switch(enable) => {
                let change = self.debug.switch(&ids, enable);
                self.change_points(&change, cx);
            }
            Click::Remove => self.change_points(&Change::remove(ids), cx),
            Click::Confirm => {
                let (question, buttons, enabled) = lost(&points);
                self.confirm_points(ids, &question, &buttons, !enabled, window, cx);
            }
        }
        true
    }

    fn confirm_points(
        &mut self,
        ids: Vec<String>,
        question: &str,
        buttons: &[String; 2],
        enable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let [remove, switch] = buttons;
        let answer = window.ask(
            PromptLevel::Info,
            question,
            None,
            &[remove, switch, "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |app, cx| {
                let change = match answer {
                    Ok(0) => Change::remove(ids),
                    Ok(1) => app.debug.switch(&ids, enable),
                    _ => return,
                };
                app.change_points(&change, cx);
            });
        })
        .detach();
    }
}

/// The question before breakpoints with a text go, its first two buttons, and
/// whether one of them is on.
fn lost(points: &[&Breakpoint]) -> (String, [String; 2], bool) {
    let enabled = points.iter().any(|point| point.enabled);
    let (kind, text) = if points.iter().all(|point| point.log_message.is_some()) {
        ("Logpoint", "message")
    } else {
        ("Breakpoint", "condition")
    };
    let small = kind.to_lowercase();
    let doing = if enabled { "disabling" } else { "enabling" };
    let question = format!(
        "This {small} has a {text} that will get lost on remove. Consider {doing} the {small} instead."
    );
    let buttons = [
        format!("Remove {kind}"),
        format!("{} {kind}", verb(enabled)),
    ];
    (question, buttons, enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_beside_a_line_does_what_code_oss_does() {
        let mut point = Breakpoint::new("a.js".into(), 1);
        let plain = Modifiers::default();
        let (alt, shift) = (Modifiers::alt(), Modifiers::shift());
        let (left, middle) = (MouseButton::Left, MouseButton::Middle);
        assert_eq!(click(&[], left, plain, None), Click::Add);
        assert_eq!(click(&[], left, shift, None), Click::Add);
        assert_eq!(click(&[], left, alt, None), Click::Ask("condition"));
        for (setting, wanted) in [
            (None, Click::Ask("logMessage")),
            (Some("logpoint"), Click::Ask("logMessage")),
            (Some("conditionalBreakpoint"), Click::Ask("condition")),
            (Some("triggeredBreakpoint"), Click::Ask("trigger")),
            (Some("none"), Click::Nothing),
        ] {
            assert_eq!(click(&[], middle, plain, setting), wanted);
        }
        assert_eq!(click(&[&point], left, plain, None), Click::Remove);
        assert_eq!(click(&[&point], left, alt, None), Click::Edit);
        assert_eq!(click(&[&point], left, shift, None), Click::Switch(false));
        point.enabled = false;
        assert_eq!(click(&[&point], left, plain, None), Click::Switch(true));
        point.condition = Some("x".into());
        assert_eq!(click(&[&point], left, plain, None), Click::Confirm);
        assert_eq!(click(&[&point], left, shift, None), Click::Switch(true));
    }

    #[test]
    fn a_question_names_what_gets_lost() {
        let mut point = Breakpoint::new("a.js".into(), 1);
        point.log_message = Some("x".into());
        let (question, buttons, enabled) = lost(&[&point]);
        assert_eq!(
            question,
            "This logpoint has a message that will get lost on remove. Consider disabling the logpoint instead."
        );
        assert_eq!(buttons, ["Remove Logpoint", "Disable Logpoint"]);
        assert!(enabled);
        let mut other = Breakpoint::new("a.js".into(), 1);
        other.condition = Some("x".into());
        (point.enabled, other.enabled) = (false, false);
        let (question, buttons, enabled) = lost(&[&point, &other]);
        assert!(question.starts_with("This breakpoint has a condition"));
        assert!(question.ends_with("Consider enabling the breakpoint instead."));
        assert_eq!(buttons[1], "Enable Breakpoint");
        assert!(!enabled);
    }

    #[test]
    fn breakpoints_need_a_language_with_a_debugger() {
        let mut debug = Debugger::default();
        assert!(debug.takes_points("rust", false));
        assert!(!debug.takes_points("jsonc", false));
        debug.languages = Some(vec!["counter".into()]);
        assert!(debug.takes_points("counter", false));
        assert!(!debug.takes_points("rust", false));
        assert!(debug.takes_points("rust", true));
        assert!(!debug.takes_points("log", true));
        assert!(!debug.takes_points("", true));
    }
}
