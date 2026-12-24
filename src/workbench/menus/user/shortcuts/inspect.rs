//! What the keyboard says, for shortcuts that don't work as expected.
use super::*;
use serde_json::{Map, json};
use std::collections::HashSet;

pub(in crate::workbench) const TEXT: &str = "workbench.action.inspectKeyMappings";
pub(in crate::workbench) const JSON: &str = "workbench.action.inspectKeyMappingsJSON";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, TEXT | JSON)
}

/// Shortcuts as they are written, and what they are on this keyboard.
fn table(title: &str, keys: &[(String, String)], seen: &mut HashSet<String>) -> String {
    let mut out = format!("{title} (unique only):");
    for (written, here) in keys {
        if seen.insert(written.clone()) {
            out += &format!("\n{written:>35} => {here:>35}");
        }
    }
    out
}

/// The keys of a keyboard as the browser calls them, with their scan codes.
#[cfg(any(windows, test))]
const KEYS: [(&str, u32); 49] = [
    ("Backquote", 0x29),
    ("Digit1", 0x02),
    ("Digit2", 0x03),
    ("Digit3", 0x04),
    ("Digit4", 0x05),
    ("Digit5", 0x06),
    ("Digit6", 0x07),
    ("Digit7", 0x08),
    ("Digit8", 0x09),
    ("Digit9", 0x0a),
    ("Digit0", 0x0b),
    ("Minus", 0x0c),
    ("Equal", 0x0d),
    ("KeyQ", 0x10),
    ("KeyW", 0x11),
    ("KeyE", 0x12),
    ("KeyR", 0x13),
    ("KeyT", 0x14),
    ("KeyY", 0x15),
    ("KeyU", 0x16),
    ("KeyI", 0x17),
    ("KeyO", 0x18),
    ("KeyP", 0x19),
    ("BracketLeft", 0x1a),
    ("BracketRight", 0x1b),
    ("KeyA", 0x1e),
    ("KeyS", 0x1f),
    ("KeyD", 0x20),
    ("KeyF", 0x21),
    ("KeyG", 0x22),
    ("KeyH", 0x23),
    ("KeyJ", 0x24),
    ("KeyK", 0x25),
    ("KeyL", 0x26),
    ("Semicolon", 0x27),
    ("Quote", 0x28),
    ("Backslash", 0x2b),
    ("IntlBackslash", 0x56),
    ("KeyZ", 0x2c),
    ("KeyX", 0x2d),
    ("KeyC", 0x2e),
    ("KeyV", 0x2f),
    ("KeyB", 0x30),
    ("KeyN", 0x31),
    ("KeyM", 0x32),
    ("Comma", 0x33),
    ("Period", 0x34),
    ("Slash", 0x35),
    ("Space", 0x39),
];

/// How Windows calls a key.
#[cfg(any(windows, test))]
fn virtual_name(code: u32) -> String {
    let name = match code {
        0x20 => "SPACE",
        0xba => "OEM_1",
        0xbb => "OEM_PLUS",
        0xbc => "OEM_COMMA",
        0xbd => "OEM_MINUS",
        0xbe => "OEM_PERIOD",
        0xbf => "OEM_2",
        0xc0 => "OEM_3",
        0xdb => "OEM_4",
        0xdc => "OEM_5",
        0xdd => "OEM_6",
        0xde => "OEM_7",
        0xdf => "OEM_8",
        0xe2 => "OEM_102",
        0x30..=0x39 | 0x41..=0x5a => return format!("VK_{}", char::from(code as u8)),
        _ => return format!("0x{code:02X}"),
    };
    format!("VK_{name}")
}

/// What each key types, alone and with Shift and AltGr.
#[cfg(windows)]
fn raw_mapping() -> Value {
    use ::windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, MAPVK_VSC_TO_VK_EX, MapVirtualKeyExW, ToUnicodeEx, VK_CONTROL, VK_MENU,
        VK_SHIFT,
    };
    let layout = unsafe { GetKeyboardLayout(0) };
    let typed = |key: u32, scan: u32, shift: bool, graph: bool| {
        let mut held = [0; 256];
        let mut hold = |code: u16, on: bool| held[usize::from(code)] = if on { 0x80 } else { 0 };
        hold(VK_SHIFT.0, shift);
        hold(VK_CONTROL.0, graph);
        hold(VK_MENU.0, graph);
        let mut out = [0; 8];
        // 4 leaves the state of dead keys as it is.
        let count = unsafe { ToUnicodeEx(key, scan, &held, &mut out, 4, Some(layout)) };
        let text = String::from_utf16_lossy(&out[..(count.unsigned_abs() as usize).min(8)]);
        text.trim_matches(char::is_control).to_owned()
    };
    let mut all = Map::new();
    for (name, scan) in KEYS {
        let key = unsafe { MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK_EX, Some(layout)) };
        if key == 0 {
            continue;
        }
        let entry = json!({
            "vkey": virtual_name(key),
            "value": typed(key, scan, false, false),
            "withShift": typed(key, scan, true, false),
            "withAltGr": typed(key, scan, false, true),
            "withShiftAltGr": typed(key, scan, true, true),
        });
        all.insert(name.into(), entry);
    }
    all.into()
}

impl Workbench {
    fn shortcut_table(&self, cx: &App) -> String {
        let os = cx.platform_info().os;
        let mapper = cx.keyboard_mapper();
        let line = |strokes: &[KeybindingKeystroke]| {
            let here: Vec<_> = strokes
                .iter()
                .map(|stroke| mapper.map_key_equivalent(stroke.inner().clone(), false))
                .collect();
            (defaults::json_keys(strokes, os), key_label(&here, os))
        };
        let lines = |rows: Vec<Row>, own: bool| -> Vec<_> {
            let rows = rows.iter().filter(|row| row.slot.is_some() == own);
            let rows = rows.filter(|row| !row.strokes.is_empty());
            rows.map(|row| line(&row.strokes)).collect()
        };
        let path = self.profiles.file(profiles::Part::Keys);
        let own = path.and_then(Profile::read).ok();
        let usual = lines(catalog(self, None, os), false);
        let own = lines(catalog(self, own.as_ref(), os), true);
        let mut seen = HashSet::new();
        let usual = table("Default Resolved Keybindings", &usual, &mut seen);
        let own = table("User Resolved Keybindings", &own, &mut seen);
        format!("{usual}\n{own}")
    }

    /// Opened as a new file, so that it can be changed and sent to somebody.
    pub(in crate::workbench) fn inspect_key_mappings(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let layout = cx.keyboard_layout();
        let layout = json!({"id": layout.id(), "name": layout.name()});
        #[cfg(windows)]
        let raw = raw_mapping();
        #[cfg(not(windows))]
        let raw = {
            let keys = cx.keyboard_mapper().get_key_equivalents();
            let keys = keys.into_iter().flatten();
            let mut keys: Vec<_> = keys
                .map(|(from, to)| (from.to_string(), json!(to)))
                .collect();
            keys.sort_by(|a, b| a.0.cmp(&b.0));
            Value::from(keys.into_iter().collect::<Map<_, _>>())
        };
        let pretty = |value: &Value| serde_json::to_string_pretty(value).unwrap_or_default();
        let (text, language) = if id == JSON {
            let all = json!({"layout": layout, "rawMapping": raw});
            (pretty(&all), "json")
        } else {
            let keys = self.shortcut_table(cx);
            let (layout, raw) = (pretty(&layout), pretty(&raw));
            let text = format!("Layout info:\n{layout}\n\n{keys}\n\nRaw mapping:\n{raw}");
            (text, "plaintext")
        };
        self.new_file(w, cx);
        self.set_mode(self.active, language.into(), true, cx);
        if let Some(editor) = self.tabs[self.active].editor().cloned() {
            editor.update(cx, |state, cx| {
                state.replace(text, w, cx);
                state.set_selections(vec![(0..0, false)], cx);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shortcut_has_one_line() {
        let key = |written: &str, here: &str| (written.to_owned(), here.to_owned());
        let mut seen = HashSet::new();
        let keys = [key("ctrl+b", "Ctrl+B"), key("ctrl+b", "Ctrl+B")];
        let text = table("Default", &keys, &mut seen);
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "Default (unique only):");
        assert_eq!(lines[1].len(), 35 + 4 + 35);
        assert!(lines[1].starts_with("    ") && lines[1].contains("ctrl+b =>  "));
        assert_eq!(table("User", &keys, &mut seen), "User (unique only):");
    }

    #[test]
    fn keys_have_the_names_of_windows() {
        let names = [0x41, 0x37, 0xba, 0xe2, 0xc1].map(virtual_name);
        assert_eq!(names, ["VK_A", "VK_7", "VK_OEM_1", "VK_OEM_102", "0xC1"]);
        let codes: HashSet<_> = KEYS.iter().map(|(_, scan)| scan).collect();
        assert_eq!(codes.len(), KEYS.len());
    }

    #[cfg(windows)]
    #[test]
    fn windows_tells_what_a_key_types() {
        let raw = raw_mapping();
        assert_eq!(raw["Space"]["value"], " ");
        assert!(raw["KeyA"]["vkey"].as_str().unwrap().starts_with("VK_"));
    }
}
