//! The status bar and extension API share the same per-document options.
use super::*;
use crate::workbench::locale::say;
use document::indentation::{Defaults, Indent};

const TABS: &str = "editor.action.indentUsingTabs";
const SPACES: &str = "editor.action.indentUsingSpaces";
const DISPLAY: &str = "editor.action.changeTabDisplaySize";
const DETECT: &str = "editor.action.detectIndentation";
const TO_TABS: &str = "editor.action.indentationToTabs";
const TO_SPACES: &str = "editor.action.indentationToSpaces";
const INDENT: &str = "editor.action.indentLines";
const OUTDENT: &str = "editor.action.outdentLines";
const MENU: &[(&str, &str)] = &[
    (SPACES, "Indent Using Spaces"),
    (TABS, "Indent Using Tabs"),
    (DISPLAY, "Change Tab Display Size"),
    (DETECT, "Detect Indentation from Content"),
    (TO_SPACES, "Convert Indentation to Spaces"),
    (TO_TABS, "Convert Indentation to Tabs"),
];

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        "indentation" | TABS | SPACES | DISPLAY | DETECT | TO_TABS | TO_SPACES | INDENT | OUTDENT
    )
}

impl settings::Settings {
    pub(super) fn indentation(&self, path: Option<&Path>, lang: &str) -> Defaults {
        let tab = self.tab_size(path, lang);
        Defaults {
            style: Indent {
                tab_size: tab.tab_size,
                insert_spaces: !tab.hard_tabs,
                indent_size: self
                    .at(path, "editor.indentSize", lang)
                    .as_u64()
                    .map(|n| n.clamp(1, 32) as usize),
            },
            detect: self.at(path, "editor.detectIndentation", lang) != false,
            fixed: Default::default(),
        }
    }
}

impl Document {
    pub(super) fn apply_indent(
        &mut self,
        indent: Indent,
        host: Option<&Host>,
        cx: &mut Context<Workbench>,
    ) {
        if self.indent == indent {
            return;
        }
        self.indent = indent;
        self.editor
            .update(cx, |state, cx| state.set_tab_size(indent.editor(), cx));
        if let (Some(host), Some(path)) = (host, self.key()) {
            host.send(json!({"type":"editorOptions", "path":path, "version":self.version, "indentation":indent}));
        }
        cx.notify();
    }

    pub(super) fn configure_editor(
        &mut self,
        settings: &settings::Settings,
        host: Option<&Host>,
        cx: &mut Context<Workbench>,
    ) {
        let numbers = settings.line_numbers(self.path.as_deref(), self.language());
        if numbers != self.default_line_numbers {
            self.default_line_numbers = numbers;
            self.apply_line_numbers(numbers, host, cx);
        }
        let cursor = settings.cursor_style(self.path.as_deref(), self.language());
        if cursor != self.default_cursor_style {
            self.default_cursor_style = cursor;
            self.apply_cursor_style(cursor, host, cx);
        }
        let defaults = settings.indentation(self.path.as_deref(), self.language());
        self.configure_indent(defaults, host, cx);
    }

    pub(super) fn configure_indent(
        &mut self,
        defaults: Defaults,
        host: Option<&Host>,
        cx: &mut Context<Workbench>,
    ) {
        if self.indent_defaults != defaults {
            self.indent_defaults = defaults;
            self.apply_indent(defaults.resolve(&self.text), host, cx);
        }
    }
}

pub(super) struct Menu {
    editor: gpui::EntityId,
    command: &'static str,
    current: usize,
    default: usize,
}

impl Menu {
    pub fn prompt(&self) -> &'static str {
        if self.command == "indentation" {
            "Select Indentation"
        } else {
            "Select Tab Size"
        }
    }
    pub fn current(&self) -> Option<usize> {
        (self.command != "indentation").then_some(self.current)
    }
    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        if self.command == "indentation" {
            for (i, (_, label)) in MENU.iter().enumerate() {
                add(i, label, "");
            }
        } else {
            for n in 1..=32 {
                let hint = match (n == self.current, n == self.default) {
                    (true, true) => "Configured Tab Size",
                    (true, false) => say("Current Tab Size"),
                    (false, true) => say("Default Tab Size"),
                    _ => "",
                };
                add(n, &n.to_string(), hint);
            }
        }
    }
    pub fn submit(
        &self,
        item: usize,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let Some(Tab::Doc(doc)) = app.tabs.get_mut(app.active) else {
            return;
        };
        if doc.editor.entity_id() != self.editor {
            return;
        }
        if self.command == "indentation" {
            if let Some((cmd, _)) = MENU.get(item) {
                app.indent_command(cmd, w, cx);
            }
        } else if (1..=32).contains(&item) {
            let mut style = doc.indent;
            style.tab_size = item;
            if self.command != DISPLAY {
                style.insert_spaces = self.command == SPACES;
                style.indent_size = Some(item);
            }
            doc.apply_indent(style, app.host.as_ref(), cx);
        }
    }
}

const LIMIT: usize = document::MOST;

impl Workbench {
    pub(super) fn indent_command(
        &mut self,
        cmd: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if matches!(cmd, INDENT | OUTDENT) {
            let Some(editor) = self.tabs.get(self.active).and_then(Tab::editor).cloned() else {
                return false;
            };
            let shift = match cmd {
                INDENT => auto_indent::Shift::Indent,
                _ => auto_indent::Shift::Outdent,
            };
            let done = self.shift(&editor, shift, w, cx);
            if done {
                self.publish_command(true, w, cx);
            }
            return done;
        }
        let Some(Tab::Doc(doc)) = self.tabs.get_mut(self.active) else {
            return false;
        };
        let state = doc.editor.read(cx);
        if state.is_composing() || state.value() != doc.text {
            return false;
        }
        let mut style = doc.indent;
        match cmd {
            DETECT => doc.apply_indent(
                doc.indent_defaults.style.detect(&doc.text),
                self.host.as_ref(),
                cx,
            ),
            TO_SPACES | TO_TABS => {
                if !state.is_editable() {
                    return false;
                }
                style.insert_spaces = cmd == TO_SPACES;
                let ranges = state.selections();
                let changed = line_commands::convert::convert(
                    &doc.text,
                    &ranges,
                    style.tab_size,
                    style.insert_spaces,
                    LIMIT,
                );
                let Some((text, ranges)) = changed else {
                    self.message(
                        "warn",
                        "Indentation would exceed the 50 MiB editor limit.",
                        cx,
                    );
                    return false;
                };
                doc.apply_indent(style, self.host.as_ref(), cx);
                if doc.text.as_ref() != text {
                    let editor = doc.editor.clone();
                    let edits = document::Tracked::between(&doc.text, &text);
                    let keep = tracked::Keep::Reveal;
                    self.edit_text(&editor, &edits, &text, ranges, keep, w, cx);
                    self.changed(self.active, w, cx);
                }
            }
            "indentation" | TABS | SPACES | DISPLAY => {
                let menu = Menu {
                    editor: doc.editor.entity_id(),
                    command: MENU
                        .iter()
                        .find(|(id, _)| *id == cmd)
                        .map_or("indentation", |item| item.0),
                    current: style.tab_size,
                    default: doc.indent_defaults.style.tab_size,
                };
                self.pick(Picker::Indent(menu), w, cx);
            }
            _ => return false,
        }
        true
    }

    /// Extensions format with the indentation that the editor found.
    pub(super) fn send_indentation(&self, ix: usize) {
        if let Some(doc) = self.tabs[ix].text() {
            self.send(json!({"type":"editorOptions", "path":doc.key(), "version":doc.version, "indentation":doc.indent}));
        }
    }

    pub(super) fn editor_options(
        &mut self,
        ix: usize,
        version: u64,
        options: &Value,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.tabs.get_mut(ix).and_then(Tab::text_mut) else {
            return;
        };
        if doc.version != version {
            return;
        }
        if let Some(numbers) = typography::line_number_option(&options["lineNumbers"]) {
            doc.apply_line_numbers(numbers, self.host.as_ref(), cx);
        }
        if let Some(cursor) = document::CursorStyle::parse(&options["cursorStyle"]) {
            doc.apply_cursor_style(cursor, self.host.as_ref(), cx);
        }
        let mut style = doc.indent;
        if options["tabSize"] == "auto" || options["insertSpaces"] == "auto" {
            style = doc.indent_defaults.style.detect(&doc.text);
        }
        let size = |key: &str| options[key].as_u64().map(|n| n.clamp(1, 32) as usize);
        if let Some(n) = size("tabSize") {
            style.tab_size = n;
        }
        if let Some(b) = options["insertSpaces"].as_bool() {
            style.insert_spaces = b;
        }
        if options["indentSize"] == "tabSize" {
            style.indent_size = None;
        } else if let Some(n) = size("indentSize") {
            style.indent_size = Some(n);
        }
        doc.apply_indent(style, self.host.as_ref(), cx);
    }
}
