//! Keys as pages know them.
use super::super::keys::number_of_function;
use gpui::Keystroke;
use serde_json::{Value, json};

/// Name in GPUI and in a page, the place on the keyboard, and the number that
/// Windows has for it.
const NAMED: [(&str, &str, &str, u32); 20] = [
    ("enter", "Enter", "Enter", 13),
    ("tab", "Tab", "Tab", 9),
    ("backspace", "Backspace", "Backspace", 8),
    ("escape", "Escape", "Escape", 27),
    ("space", " ", "Space", 32),
    ("delete", "Delete", "Delete", 46),
    ("insert", "Insert", "Insert", 45),
    ("home", "Home", "Home", 36),
    ("end", "End", "End", 35),
    ("pageup", "PageUp", "PageUp", 33),
    ("pagedown", "PageDown", "PageDown", 34),
    ("up", "ArrowUp", "ArrowUp", 38),
    ("down", "ArrowDown", "ArrowDown", 40),
    ("left", "ArrowLeft", "ArrowLeft", 37),
    ("right", "ArrowRight", "ArrowRight", 39),
    ("shift", "Shift", "ShiftLeft", 16),
    ("control", "Control", "ControlLeft", 17),
    ("alt", "Alt", "AltLeft", 18),
    ("platform", "Meta", "MetaLeft", 91),
    ("menu", "ContextMenu", "ContextMenu", 93),
];

/// The signs of a keyboard from the US, without and with Shift.
const SIGNS: [(char, char, &str, u32); 21] = [
    ('0', ')', "Digit0", 48),
    ('1', '!', "Digit1", 49),
    ('2', '@', "Digit2", 50),
    ('3', '#', "Digit3", 51),
    ('4', '$', "Digit4", 52),
    ('5', '%', "Digit5", 53),
    ('6', '^', "Digit6", 54),
    ('7', '&', "Digit7", 55),
    ('8', '*', "Digit8", 56),
    ('9', '(', "Digit9", 57),
    ('-', '_', "Minus", 189),
    ('=', '+', "Equal", 187),
    ('[', '{', "BracketLeft", 219),
    (']', '}', "BracketRight", 221),
    ('\\', '|', "Backslash", 220),
    (';', ':', "Semicolon", 186),
    ('\'', '"', "Quote", 222),
    ('`', '~', "Backquote", 192),
    (',', '<', "Comma", 188),
    ('.', '>', "Period", 190),
    ('/', '?', "Slash", 191),
];

/// Alt, Ctrl, Meta and Shift as bits.
pub(super) fn bits(modifiers: gpui::Modifiers) -> u32 {
    u32::from(modifiers.alt)
        + 2 * u32::from(modifiers.control)
        + 4 * u32::from(modifiers.platform)
        + 8 * u32::from(modifiers.shift)
}

/// The event of a key, without its type.
fn event(keystroke: &Keystroke) -> Value {
    let modifiers = keystroke.modifiers;
    let written = keystroke.key_char.as_deref();
    let key = keystroke.key.as_str();
    let mut chars = key.chars();
    let single = chars.next().filter(|_| chars.next().is_none());
    let (name, code, number) =
        if let Some(&(_, name, code, number)) = NAMED.iter().find(|(known, ..)| *known == key) {
            (name.to_owned(), code.to_owned(), number)
        } else if let Some(number) = number_of_function(key) {
            (format!("F{number}"), format!("F{number}"), number + 111)
        } else {
            let shown = match written {
                Some(written) if !modifiers.control && !modifiers.platform => written.to_owned(),
                _ if modifiers.shift => key.to_uppercase(),
                _ => key.to_owned(),
            };
            let sign = single.and_then(|c| SIGNS.iter().find(|sign| sign.0 == c || sign.1 == c));
            match (single, sign) {
                (_, Some(&(_, _, code, number))) => (shown, code.to_owned(), number),
                (Some(letter @ 'a'..='z'), _) => {
                    let letter = letter.to_ascii_uppercase();
                    (shown, format!("Key{letter}"), letter.into())
                }
                _ => (shown, String::new(), 0),
            }
        };
    // With a native number, too, the browser would run its own shortcuts.
    json!({"key": name, "code": code, "windowsVirtualKeyCode": number,
        "modifiers": bits(modifiers)})
}

/// The number that a page has for the key.
pub(super) fn code(keystroke: &Keystroke) -> u64 {
    event(keystroke)["windowsVirtualKeyCode"]
        .as_u64()
        .unwrap_or_default()
}

/// What the key writes, if it does.
fn text(keystroke: &Keystroke) -> Option<String> {
    let modifiers = keystroke.modifiers;
    if modifiers.control || modifiers.platform || modifiers.alt && keystroke.key_char.is_none() {
        return None;
    }
    match keystroke.key.as_str() {
        "enter" => Some("\r".into()),
        "space" => Some(" ".into()),
        "tab" | "backspace" | "escape" | "delete" => None,
        key => {
            let written = keystroke.key_char.clone();
            let alone = || (key.chars().count() == 1).then(|| key.to_owned());
            written
                .or_else(alone)
                .filter(|text| !text.chars().any(char::is_control))
        }
    }
}

pub(super) fn down(keystroke: &Keystroke, again: bool) -> Value {
    let mut event = event(keystroke);
    event["autoRepeat"] = again.into();
    event["type"] = match text(keystroke) {
        Some(text) => {
            event["text"] = text.as_str().into();
            event["unmodifiedText"] = text.into();
            "keyDown"
        }
        None => "rawKeyDown",
    }
    .into();
    event
}

pub(super) fn up(keystroke: &Keystroke) -> Value {
    let mut event = event(keystroke);
    event["type"] = "keyUp".into();
    event
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    fn key(text: &'static str, written: Option<&str>) -> Keystroke {
        let mut key = Keystroke::parse(text).unwrap();
        key.key_char = written.map(str::to_owned);
        key
    }

    #[test]
    fn pages_know_the_keys_of_the_keyboard() {
        for (pressed, written, name, code, number, text) in [
            ("a", Some("a"), "a", "KeyA", 65, Some("a")),
            ("shift-a", Some("A"), "A", "KeyA", 65, Some("A")),
            ("ctrl-a", None, "a", "KeyA", 65, None),
            ("ctrl-shift-z", None, "Z", "KeyZ", 90, None),
            ("1", Some("1"), "1", "Digit1", 49, Some("1")),
            ("shift-!", Some("!"), "!", "Digit1", 49, Some("!")),
            ("ö", Some("ö"), "ö", "", 0, Some("ö")),
            ("alt-q", Some("@"), "@", "KeyQ", 81, Some("@")),
            ("alt-q", None, "q", "KeyQ", 81, None),
            ("enter", Some("\n"), "Enter", "Enter", 13, Some("\r")),
            ("shift-tab", None, "Tab", "Tab", 9, None),
            ("space", Some(" "), " ", "Space", 32, Some(" ")),
            ("f5", None, "F5", "F5", 116, None),
            ("f", Some("f"), "f", "KeyF", 70, Some("f")),
            ("left", None, "ArrowLeft", "ArrowLeft", 37, None),
        ] {
            let pressed = key(pressed, written);
            let event = down(&pressed, false);
            let kind = if text.is_some() {
                "keyDown"
            } else {
                "rawKeyDown"
            };
            assert_eq!(event["type"], kind, "{pressed:?}");
            assert_eq!(event["key"], name, "{pressed:?}");
            assert_eq!(event["code"], code, "{pressed:?}");
            assert_eq!(event["windowsVirtualKeyCode"], number, "{pressed:?}");
            assert_eq!(event["text"].as_str(), text, "{pressed:?}");
            assert_eq!(up(&pressed)["type"], "keyUp");
            assert!(up(&pressed)["text"].is_null());
        }
        let all = gpui::Modifiers {
            control: true,
            alt: true,
            shift: true,
            platform: true,
            function: false,
        };
        assert_eq!((bits(all), bits(gpui::Modifiers::shift())), (15, 8));
    }
}
