//! The default settings and keys as documents that nobody can change.
use super::*;
use host::Preference;
use serde::Serialize as _;

pub(in crate::workbench) const SETTINGS: &str = "vscode://defaultsettings/defaultSettings.jsonc";
pub(super) const KEYS: &str = "vscode://defaultsettings/keybindings.json";

fn pretty(value: &Value) -> String {
    let mut out = vec![];
    let format = serde_json::ser::PrettyFormatter::with_indent(b"\t");
    let mut writer = serde_json::Serializer::with_formatter(&mut out, format);
    let written = value.serialize(&mut writer).map(|()| out);
    (written.ok())
        .and_then(|out| String::from_utf8(out).ok())
        .unwrap_or_else(|| value.to_string())
}

/// A setting that names no default starts with the empty value of its type.
pub(super) fn value(item: &Preference) -> Value {
    if !item.default.is_null() {
        return item.default.clone();
    }
    match item.kind.as_str() {
        "string" => json!(""),
        "boolean" => json!(false),
        "number" | "integer" => json!(0),
        "array" => json!([]),
        "object" => json!({}),
        _ => Value::Null,
    }
}

pub(super) fn settings(items: &[Preference]) -> String {
    let mut out = String::from("{\n");
    let comment = |out: &mut String, text: &str| {
        let text = text.replace("`#", "`").replace("#`", "`");
        for line in text.lines() {
            out.push_str("\t// ");
            out.push_str(line);
            out.push('\n');
        }
    };
    let mut last = String::new();
    for item in items {
        let label = toc::label(item);
        if label != last {
            comment(&mut out, &label);
            last = label;
        }
        comment(&mut out, &item.help);
        if item.descriptions.iter().any(|text| !text.is_empty()) {
            for (value, text) in item.choices.iter().zip(&item.descriptions) {
                let value = text_of(value);
                let line = if text.is_empty() {
                    format!(" - {value}")
                } else {
                    format!(" - {value}: {text}")
                };
                comment(&mut out, &line);
            }
        }
        let value = pretty(&value(item)).replace('\n', "\n\t");
        out.push_str(&format!("\t{}: {value},\n\n", json!(item.key)));
    }
    out.push('}');
    out
}

fn text_of(value: &Value) -> String {
    editor::text(value)
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

impl Workbench {
    pub(in crate::workbench) fn show_text(
        &mut self,
        uri: &str,
        title: &str,
        language: &str,
        text: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_text_at(uri, title, language, text, Default::default(), w, cx);
    }

    #[expect(clippy::too_many_arguments, reason = "Each of them is plain.")]
    pub(in crate::workbench) fn show_text_at(
        &mut self,
        uri: &str,
        title: &str,
        language: &str,
        text: String,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let version = self.virtual_editor(uri).map_or(1, |doc| doc.version + 1);
        let label = host::VirtualLabel {
            model: virtual_editor::NATIVE,
            uri: uri.into(),
            title: title.into(),
            resource_label: None,
            description: None,
        };
        let event = host::VirtualDocument {
            draft: None,
            draft_history: None,
            crlf: Some(false),
            debug_session: None,
            debug_context: None,
            writable: false,
            request_id: None,
            label,
            language_id: language.into(),
            text,
            version,
            anchor: None,
            active_position: None,
            placement,
        };
        self.virtual_document(event, w, cx);
    }

    pub(in crate::workbench) fn default_settings(&self) -> String {
        let mut items: Vec<_> = view::preferences::native()
            .chain(self.preferences.iter().cloned())
            .collect();
        toc::sort(&mut items, "");
        settings(&items)
    }

    pub(super) fn show_default_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let text = self.default_settings();
        self.show_text(SETTINGS, "defaultSettings.jsonc", "jsonc", text, w, cx);
    }

    pub(super) fn show_default_keys(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let text = self.default_shortcuts(cx);
        self.show_text(KEYS, "Default Keybindings", "jsonc", text, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_has_its_text_its_choices_and_its_default() {
        let items = [
            Preference {
                key: "files.eol".into(),
                help: "Line endings of new files.\nSee `#files.encoding#`.".into(),
                default: json!("auto"),
                choices: vec![json!("\r\n"), json!("auto")],
                descriptions: vec![String::new(), "As usual here.".into()],
                ..Default::default()
            },
            Preference {
                key: "files.exclude".into(),
                default: json!({"**/.git": true}),
                ..Default::default()
            },
            Preference {
                key: "demo.count".into(),
                owner: "demo.tool".into(),
                title: "Tool".into(),
                kind: "integer".into(),
                ..Default::default()
            },
        ];
        let text = settings(&items);
        assert_eq!(
            text,
            "{\n\t// Text Editor › Files\n\t// Line endings of new files.\n\t// See `files.encoding`.\n\
             \t//  - \\r\\n\n\t//  - auto: As usual here.\n\t\"files.eol\": \"auto\",\n\n\
             \t\"files.exclude\": {\n\t\t\"**/.git\": true\n\t},\n\n\
             \t// Tool\n\t\"demo.count\": 0,\n\n}"
        );
        let read = jsonc(&text).unwrap();
        assert_eq!(read["files.exclude"]["**/.git"], true);
    }

    #[test]
    fn the_document_of_all_built_in_settings_can_be_read_again() {
        let mut items: Vec<_> = view::preferences::native().collect();
        toc::sort(&mut items, "");
        let mut seen = std::collections::HashSet::new();
        for item in &items {
            assert!(seen.insert(&item.key), "{} has two rows", item.key);
        }
        let read = jsonc(&settings(&items)).unwrap();
        assert_eq!(read.as_object().unwrap().len(), items.len());
        assert_eq!(read["editor.tabSize"], 4);
        assert_eq!(read[toc::BEHAVIOR], "filter");
    }
}
