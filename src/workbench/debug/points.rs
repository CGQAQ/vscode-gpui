//! The editor owns an unverified set of source breakpoints until a debugger
//! extension is loaded. After that the host publishes changes, including edits
//! from extensions. An edit always addresses one field at a fixed location.
use super::*;
use gpui_kit::component::native_menu::NativeMenu;

pub(super) const LOG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M8 0L16 8 8 16 0 8Z"/></svg>"#;
pub(super) const CONDITIONAL: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill-rule="evenodd" d="M8 1a7 7 0 1 1 0 14A7 7 0 0 1 8 1ZM5 5v6l6-3Z"/></svg>"#;

impl Breakpoint {
    pub(super) fn new(path: PathBuf, line: usize) -> Self {
        Self {
            path,
            line,
            enabled: true,
            ..Default::default()
        }
    }

    pub(super) fn marker(&self) -> &'static str {
        if self.log_message.is_some() {
            "debug/logpoint.svg"
        } else if self.condition.is_some() || self.hit_condition.is_some() {
            "debug/conditional.svg"
        } else {
            "debug/breakpoint.svg"
        }
    }

    pub(in crate::workbench) fn glyph(&self) -> &'static [u8] {
        match self.marker() {
            "debug/logpoint.svg" => LOG,
            "debug/conditional.svg" => CONDITIONAL,
            _ => icons::CIRCLE_FILLED,
        }
    }

    pub(in crate::workbench) fn summary(&self) -> String {
        summary(
            &self.message,
            &self.condition,
            &self.hit_condition,
            &self.log_message,
        )
    }
}

impl FunctionBreakpoint {
    pub(in crate::workbench) fn summary(&self) -> String {
        summary(
            &self.message,
            &self.condition,
            &self.hit_condition,
            &self.log_message,
        )
    }
}

pub(super) fn summary(
    message: &Option<String>,
    condition: &Option<String>,
    hit_condition: &Option<String>,
    log_message: &Option<String>,
) -> String {
    let mut entries = vec![];
    if let Some(message) = message {
        entries.push(message.to_owned());
    }
    if let Some(value) = condition {
        entries.push(format!("Condition: {value}"));
    }
    if let Some(value) = hit_condition {
        entries.push(format!("Hit count: {value}"));
    }
    if let Some(value) = log_message {
        entries.push(format!("Log: {value}"));
    }
    entries.join(" · ")
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
enum Field {
    Condition,
    HitCondition,
    LogMessage,
}

impl Field {
    fn current(self, bp: &Breakpoint) -> Option<&str> {
        match self {
            Self::Condition => bp.condition.as_deref(),
            Self::HitCondition => bp.hit_condition.as_deref(),
            Self::LogMessage => bp.log_message.as_deref(),
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Condition => "Breakpoint Condition",
            Self::HitCondition => "Hit Count",
            Self::LogMessage => "Log Message",
        }
    }
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct BreakpointEdit {
    path: PathBuf,
    line: usize,
    field: Field,
}

impl BreakpointEdit {
    pub(super) fn from_command(action: &str, path: PathBuf, line: usize) -> Self {
        let field = match action {
            "condition" => Field::Condition,
            "hitCondition" => Field::HitCondition,
            "logMessage" => Field::LogMessage,
            _ => unreachable!(),
        };
        Self { path, line, field }
    }

    pub(in crate::workbench) fn prompt(&self) -> &'static str {
        match self.field {
            Field::Condition => "Expression that must evaluate to true",
            Field::HitCondition => "Hit count or expression supported by your debugger",
            Field::LogMessage => "Log without stopping. Insert expressions in {braces}",
        }
    }

    pub(in crate::workbench) fn title(&self) -> String {
        format!(
            "{} · {}:{}  —  Leave empty to clear",
            self.field.label(),
            name(&self.path),
            self.line
        )
    }

    fn matches(&self, bp: &Breakpoint) -> bool {
        self.path == bp.path && self.line == bp.line
    }

    fn apply(&self, points: &mut Vec<Breakpoint>, value: &str) {
        let value = (!value.trim().is_empty()).then(|| value.to_owned());
        let index = match points.iter().position(|bp| self.matches(bp)) {
            Some(index) => index,
            None if value.is_none() => return,
            None => {
                points.push(Breakpoint::new(self.path.clone(), self.line));
                points.len() - 1
            }
        };
        let point = &mut points[index];
        match self.field {
            Field::Condition => point.condition = value,
            Field::HitCondition => point.hit_condition = value,
            Field::LogMessage => point.log_message = value,
        }
        point.verified = None;
        point.message = None;
    }
}

pub(in crate::workbench) fn point_menu(path: &Path, line: usize) -> NativeMenu {
    let mut menu = NativeMenu::new();
    for field in [Field::Condition, Field::HitCondition, Field::LogMessage] {
        menu = menu.menu(
            format!("{}…", field.label()),
            Box::new(BreakpointEdit {
                field,
                path: path.to_owned(),
                line,
            }),
        );
    }
    menu
}

impl Workbench {
    pub(in crate::workbench) fn edit_point(
        &mut self,
        action: &BreakpointEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = self
            .debug
            .points
            .iter()
            .find(|bp| action.matches(bp))
            .and_then(|bp| action.field.current(bp))
            .unwrap_or_default()
            .to_owned();
        self.pick_with_query(Picker::Breakpoint(action.clone()), &value, window, cx);
    }

    pub(in crate::workbench) fn submit_point(
        &mut self,
        action: BreakpointEdit,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        if self.host.is_some() {
            self.send(json!({"type":"debug","action":"edit","path":action.path,"line":action.line,"field":action.field,"value":value}));
        } else {
            action.apply(&mut self.debug.points, value);
            self.sync_debug_markers(cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editing_a_field_preserves_the_others_across_host_start() {
        let edit = |field| BreakpointEdit {
            field,
            path: "/a.js".into(),
            line: 2,
        };
        let mut points = vec![];
        edit(Field::Condition).apply(&mut points, " ");
        assert!(points.is_empty());
        edit(Field::Condition).apply(&mut points, "v > 2");
        edit(Field::HitCondition).apply(&mut points, ">= 3");
        edit(Field::LogMessage).apply(&mut points, "Value {v}");
        assert_eq!(points.len(), 1);
        let event = json!(points);
        assert_eq!(event[0]["logMessage"], "Value {v}");
        assert_eq!(event[0]["hitCondition"], ">= 3");
        let mut points = serde_json::from_value::<Vec<Breakpoint>>(event).unwrap();
        assert_eq!(points[0].marker(), "debug/logpoint.svg");
        points[0].enabled = false;
        edit(Field::LogMessage).apply(&mut points, "");
        assert_eq!(points[0].marker(), "debug/conditional.svg");
        assert_eq!(points[0].condition.as_deref(), Some("v > 2"));
        assert_eq!(points[0].hit_condition.as_deref(), Some(">= 3"));
        assert!(!points[0].enabled);
    }
}
