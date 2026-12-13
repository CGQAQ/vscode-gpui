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
            binding: SourceBinding {
                line,
                enabled: true,
                ..Default::default()
            },
        }
    }
}

impl SourceBinding {
    pub(super) fn decoration(&self) -> LineDecoration {
        let color = if self.enabled && self.verified != Some(false) {
            0xe51400
        } else {
            0x858585
        };
        LineDecoration::new(self.line.saturating_sub(1))
            .with_gutter_icon(self.marker(), rgb(color).into())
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
    fn current(self, bp: &SourceBinding) -> Option<&str> {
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

#[derive(Clone, Debug, PartialEq)]
enum Target {
    File(PathBuf),
    Generated {
        uri: String,
        session: String,
        title: String,
        model: u64,
        version: u64,
    },
}

impl Target {
    fn current(app: &Workbench) -> Option<Self> {
        match app.tabs.get(app.active)? {
            Tab::Virtual(doc) => {
                let session = doc.debug_session.as_ref()?;
                (app.debug.session_id.as_ref() == Some(session)).then(|| Self::Generated {
                    session: session.clone(),
                    uri: doc.uri.clone(),
                    title: doc.title.clone(),
                    model: doc.model,
                    version: doc.version,
                })
            }
            tab => Some(Self::File(tab.doc()?.path.clone()?)),
        }
    }

    fn event(&self, action: &str, line: usize) -> Value {
        match self {
            Self::File(path) => json!({"type":"debug","action":action,"path":path,"line":line}),
            Self::Generated {
                uri,
                session,
                model,
                version,
                ..
            } => json!({
                "type":"debug","action":action,"uri":uri,"sessionId":session,
                "model":model,"version":version,"line":line
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct BreakpointEdit {
    target: Target,
    line: usize,
    field: Field,
    expected_id: Option<String>,
}

impl BreakpointEdit {
    fn from_command(action: &str, target: Target, line: usize) -> Self {
        let field = match action {
            "condition" => Field::Condition,
            "hitCondition" => Field::HitCondition,
            "logMessage" => Field::LogMessage,
            _ => unreachable!(),
        };
        Self {
            target,
            line,
            field,
            expected_id: None,
        }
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
            match &self.target {
                Target::File(path) => name(path),
                Target::Generated { title, .. } => title.clone(),
            },
            self.line
        )
    }

    fn matches(&self, bp: &Breakpoint) -> bool {
        matches!(&self.target, Target::File(path) if path == &bp.path) && self.line == bp.line
    }

    fn apply(&self, points: &mut Vec<Breakpoint>, value: &str) {
        let value = (!value.trim().is_empty()).then(|| value.to_owned());
        let index = match points.iter().position(|bp| self.matches(bp)) {
            Some(index) => index,
            None if value.is_none() => return,
            None => {
                let Target::File(path) = &self.target else {
                    return;
                };
                points.push(Breakpoint::new(path.clone(), self.line));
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
    menu(Target::File(path.to_owned()), line)
}

fn menu(target: Target, line: usize) -> NativeMenu {
    let mut menu = NativeMenu::new();
    for field in [Field::Condition, Field::HitCondition, Field::LogMessage] {
        menu = menu.menu(
            format!("{}…", field.label()),
            Box::new(BreakpointEdit {
                field,
                expected_id: None,
                target: target.clone(),
                line,
            }),
        );
    }
    menu
}

impl Workbench {
    pub(super) fn editor_point(
        &mut self,
        action: &str,
        row: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(target) = Target::current(self) else {
            return false;
        };
        let line = row.unwrap_or_else(|| match &self.tabs[self.active] {
            Tab::Virtual(doc) => doc.current(cx).1.line + 1,
            tab => tab.doc().unwrap().current_selection(cx).1.line + 1,
        });
        match action {
            "menu" => menu(target, line).show(window.mouse_position(), window, cx),
            "toggle" => match target {
                Target::File(path) => self.toggle_point(path, line, cx),
                Target::Generated { .. } if self.require_trust(cx) => {
                    self.send(target.event("toggle", line))
                }
                _ => {}
            },
            _ => self.edit_point(
                &BreakpointEdit::from_command(action, target, line),
                window,
                cx,
            ),
        }
        true
    }

    pub(in crate::workbench) fn edit_point(
        &mut self,
        action: &BreakpointEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut edit = action.clone();
        let point = match &action.target {
            Target::File(_) => self
                .debug
                .points
                .iter()
                .find(|bp| action.matches(bp))
                .map(|bp| &bp.binding),
            Target::Generated { uri, session, .. } => {
                if Target::current(self).as_ref() != Some(&action.target) {
                    return;
                }
                let point = self.debug.generated.iter().find(|bp| {
                    &bp.session == session && &bp.uri == uri && bp.binding.line == action.line
                });
                edit.expected_id = point.map(|bp| bp.id.clone());
                point.map(|bp| &bp.binding)
            }
        };
        let value = point
            .and_then(|bp| action.field.current(bp))
            .unwrap_or_default()
            .to_owned();
        self.pick_with_query(Picker::Breakpoint(edit), &value, window, cx);
    }

    pub(in crate::workbench) fn submit_point(
        &mut self,
        action: BreakpointEdit,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        if matches!(action.target, Target::Generated { .. })
            && (self.host.is_none()
                || Target::current(self).as_ref() != Some(&action.target)
                || !self.require_trust(cx))
        {
            return;
        }
        if self.host.is_some() {
            let mut event = action.target.event("edit", action.line);
            if matches!(action.target, Target::Generated { .. }) {
                event["expectedId"] = json!(action.expected_id);
            }
            event["field"] = json!(action.field);
            event["value"] = json!(value);
            self.send(event);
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
            expected_id: None,
            target: Target::File("/a.js".into()),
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

#[cfg(test)]
mod generated_tests {
    use super::*;

    #[test]
    fn generated_state_and_gutter_marks_expire_without_entering_file_sync() {
        let uri = "debug:?session=front&ref=42";
        let Update::Points {
            points, generated, ..
        } = serde_json::from_value(json!({
            "kind": "points",
            "points":[{"path":"saved.py","line":2,"enabled":true}],
            "generated":[{
                "uri":uri, "session":"front", "title":"saved.py", "id":"virtual", "requested":2,
                "enabled":true, "line":5, "condition":"value", "verified":true
            }]
        }))
        .unwrap()
        else {
            panic!()
        };
        let mut state = Debugger {
            points,
            generated,
            ..Default::default()
        };
        let point = &state.generated[0];
        assert_eq!(point.binding.decoration().row(), 4);
        assert_eq!(point.binding.marker(), "debug/conditional.svg");
        let snapshot = json!(state.points);
        assert_eq!(snapshot.as_array().unwrap().len(), 1);
        assert_eq!(snapshot[0]["line"], 2);
        assert_eq!(snapshot[0]["path"], "saved.py");
        state.reset();
        assert_eq!(state.points.len(), 1);
        assert!(state.generated.is_empty());
    }

    #[test]
    fn generated_events_capture_exact_editor_identity_without_fabricating_a_path() {
        let target = Target::Generated {
            uri: "debug:label?session=s&ref=9".into(),
            session: "s".into(),
            title: "label".into(),
            version: 7,
            model: 2,
        };
        let event = target.event("toggle", 3);
        assert_eq!(event["sessionId"], "s");
        assert_eq!(event["version"], 7);
        assert_eq!(event["model"], 2);
        assert!(event.get("path").is_none());
        let mut local = vec![];
        BreakpointEdit::from_command("condition", target, 3).apply(&mut local, "x");
        assert!(local.is_empty());
    }
}
