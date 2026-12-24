//! How a breakpoint looks, and the source that it belongs to.
use super::*;

pub(super) const LOG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M8 0L16 8 8 16 0 8Z"/></svg>"#;
pub(super) const CONDITIONAL: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill-rule="evenodd" d="M8 1a7 7 0 1 1 0 14A7 7 0 0 1 8 1ZM5 5v6l6-3Z"/></svg>"#;

/// A place where a breakpoint can be, or one that waits for another.
pub(super) const OUTLINE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill-rule="evenodd" d="M8 3a5 5 0 1 1 0 10A5 5 0 0 1 8 3Zm0 1.6a3.4 3.4 0 1 0 0 6.8 3.4 3.4 0 0 0 0-6.8Z"/></svg>"#;

impl Breakpoint {
    pub(in crate::workbench) fn mark(&self, is_inactive: bool) -> (&'static str, Tone) {
        let tone = Tone::of(self.enabled && !is_inactive, self.verified);
        if tone == Tone::On && self.pending {
            return ("debug/outline.svg", tone);
        }
        let marker = match &self.triggered_by {
            Some(_) if self.log_message.is_none() => "debug/conditional.svg",
            _ => self.marker(),
        };
        (marker, tone)
    }

    pub(super) fn decoration(&self, is_inactive: bool, cx: &App) -> LineDecoration {
        let (marker, tone) = self.mark(is_inactive);
        LineDecoration::new(self.line.saturating_sub(1))
            .with_gutter_icon(marker, rgb(tone.color(cx)).into())
    }
}

/// How the icon of a breakpoint is colored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Tone {
    On,
    Off,
    /// The debugger can't stop there.
    Unverified,
}

impl Tone {
    pub(in crate::workbench) fn of(on: bool, verified: Option<bool>) -> Self {
        match (on, verified) {
            (false, _) => Self::Off,
            (true, Some(false)) => Self::Unverified,
            _ => Self::On,
        }
    }

    pub fn color(self, cx: &App) -> u32 {
        let (name, usual) = match self {
            Self::On => ("breakpoint", 0xe51400),
            Self::Off => ("breakpointDisabled", 0x848484),
            Self::Unverified => ("breakpointUnverified", 0x848484),
        };
        theme::tint(cx, &format!("debugIcon.{name}Foreground"), usual, usual)
    }
}

pub(in crate::workbench) fn glyph(marker: &str) -> &'static [u8] {
    match marker {
        "debug/logpoint.svg" => LOG,
        "debug/conditional.svg" => CONDITIONAL,
        "debug/outline.svg" => OUTLINE,
        _ => icons::CIRCLE_FILLED,
    }
}

impl SourceBinding {
    pub(in crate::workbench) fn tone(&self, is_inactive: bool) -> Tone {
        Tone::of(self.enabled && !is_inactive, self.verified)
    }

    pub(super) fn decoration(&self, tint: gpui::Hsla) -> LineDecoration {
        LineDecoration::new(self.line.saturating_sub(1)).with_gutter_icon(self.marker(), tint)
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
        glyph(self.marker())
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

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Target {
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
    pub(super) fn current(app: &Workbench) -> Option<Self> {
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

    pub(super) fn event(&self, action: &str, line: usize) -> Value {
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

#[cfg(test)]
mod tests {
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
        assert_eq!(point.binding.decoration(gpui::black()).row(), 4);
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
    }
}
