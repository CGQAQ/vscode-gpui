//! Developer: Inspect Context Keys. The next click chooses a part of the
//! window, and the log gets what conditions of shortcuts see there.
use super::*;
use parts::Part;
use view_locations::Side;

/// How a value looks in a condition.
fn text(value: &Value) -> String {
    match value {
        Value::String(text) => format!("'{text}'"),
        other => other.to_string(),
    }
}

/// One line for each key: those of the app, and those of extensions.
fn lines(own: &BTreeMap<&str, String>, others: &BTreeMap<String, Value>) -> Vec<String> {
    let quoted = |text: &String| match text.as_str() {
        "true" | "false" => text.clone(),
        text if text.parse::<f64>().is_ok() => text.to_owned(),
        text => format!("'{text}'"),
    };
    let own = own.iter().map(|(name, value)| (*name, quoted(value)));
    let others = (others.iter())
        .filter(|(name, value)| !own_name(name) && !value.is_null())
        .map(|(name, value)| (name.as_str(), text(value)));
    let all: BTreeMap<_, _> = others.chain(own).collect();
    all.iter()
        .map(|(name, value)| format!("{name}: {value}"))
        .collect()
}

/// Names that start like this are for the app itself.
fn own_name(name: &str) -> bool {
    name.starts_with('_')
}

impl Workbench {
    pub(super) fn pick_context(&mut self, cx: &mut Context<Self>) {
        self.developer.picking = Some(None);
        cx.notify();
    }

    /// The mouse chose a place. The part there gets the keyboard for a moment,
    /// because most of the keys are about what has it.
    pub(super) fn picked_context(&mut self, at: [f32; 2], w: &mut Window, cx: &mut Context<Self>) {
        self.developer.picking = None;
        let before = w.focused(cx);
        let part = self.part_at(at, w);
        if let Some(part) = part
            && self.focused_part(w, cx) != Some(part)
        {
            match part {
                Part::Editor => self.focus_editor(w, cx),
                Part::Primary => self.focus_view(self.sidebar, Side::Primary, w, cx),
                Part::Secondary => w.focus(&self.parts.secondary, cx),
                Part::Panel => w.focus(&self.parts.panel, cx),
                Part::Activity => w.focus(&self.parts.activity.focus, cx),
                Part::Status => w.focus(&self.parts.status.focus, cx),
            }
        }
        let keys = menus::user::Keys::new(self, self.binding_focus(w, cx), w, cx);
        self.developer.context = (keys.all().into_iter())
            .map(|(name, value)| (name.to_owned(), value))
            .collect();
        if let Some(before) = before {
            w.focus(&before, cx);
        }
        self.developer.place = part.map_or("Title bar".into(), |part| format!("{part:?}"));
        if self.host.is_some() {
            self.send(json!({"type":"contextKeys"}));
        } else {
            self.receive_context_keys(BTreeMap::new(), cx);
        }
        self.choose_output(None, true, w, cx);
    }

    pub(in crate::workbench) fn receive_context_keys(
        &mut self,
        others: BTreeMap<String, Value>,
        cx: &mut Context<Self>,
    ) {
        let own = std::mem::take(&mut self.developer.context);
        if own.is_empty() {
            return;
        }
        let own = own.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        let lines = lines(&own, &others);
        let place = std::mem::take(&mut self.developer.place);
        self.log(format!("[Context keys: {place}]\n{}", lines.join("\n")));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_knows_its_keys_better_than_the_host() {
        let own = BTreeMap::from([
            ("editorTextFocus", "true".to_owned()),
            ("editorLangId", "rust".to_owned()),
            ("scmRepositoryCount", "2".to_owned()),
            ("resourceExtname", String::new()),
        ]);
        let others = BTreeMap::from([
            ("editorLangId".to_owned(), json!("old")),
            ("tool.list".to_owned(), json!(["a"])),
            ("tool.on".to_owned(), json!(false)),
            ("tool.none".to_owned(), Value::Null),
            ("_private".to_owned(), json!(1)),
        ]);
        assert_eq!(
            lines(&own, &others),
            [
                "editorLangId: 'rust'",
                "editorTextFocus: true",
                "resourceExtname: ''",
                "scmRepositoryCount: 2",
                "tool.list: [\"a\"]",
                "tool.on: false",
            ]
        );
    }
}
