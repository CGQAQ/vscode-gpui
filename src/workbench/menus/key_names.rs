//! What keys are called in `keybindings.json`, by GPUI and in menus.
use gpui::OperatingSystem;
use std::borrow::Cow;

/// A key as GPUI reports it. The number block has the names of the other keys
/// there, and symbols are where they are on a US keyboard.
pub(super) fn reported(name: &str, os: OperatingSystem) -> &str {
    let linux = !matches!(os, OperatingSystem::Mac | OperatingSystem::Windows);
    match name {
        "esc" => "escape",
        "return" => "enter",
        "arrowleft" => "left",
        "arrowright" => "right",
        "arrowup" => "up",
        "arrowdown" => "down",
        "browserback" => "back",
        "browserforward" => "forward",
        "contextmenu" => "menu",
        "pausebreak" if linux => "pause",
        "numpad_add" if linux => "add",
        "numpad_subtract" if linux => "subtract",
        "numpad_multiply" if linux => "multiply",
        "numpad_divide" if linux => "divide",
        "numpad_decimal" if linux => "decimal",
        "numpad_add" => "+",
        "numpad_multiply" => "*",
        "numpad_subtract" | "oem_minus" => "-",
        "numpad_divide" | "oem_2" => "/",
        "numpad_decimal" | "oem_period" => ".",
        "numpad_separator" | "oem_comma" => ",",
        "oem_plus" => "=",
        "oem_1" => ";",
        "oem_3" => "`",
        "oem_4" => "[",
        "oem_5" => "\\",
        "oem_6" => "]",
        "oem_7" => "'",
        _ => match name.strip_prefix("numpad") {
            Some(digit) if digit.len() == 1 => digit,
            _ => name,
        },
    }
}

/// The name for `keybindings.json`.
pub(super) fn written(key: &str) -> &str {
    match key {
        "back" => "browserback",
        "forward" => "browserforward",
        "menu" => "contextmenu",
        "pause" => "pausebreak",
        "add" => "numpad_add",
        "subtract" => "numpad_subtract",
        "multiply" => "numpad_multiply",
        "divide" => "numpad_divide",
        "decimal" => "numpad_decimal",
        key => key,
    }
}

/// The name for menus and lists.
pub(super) fn shown(key: &str, os: OperatingSystem) -> Cow<'_, str> {
    let mac = os == OperatingSystem::Mac;
    let name = match key {
        "left" if mac => "←",
        "right" if mac => "→",
        "up" if mac => "↑",
        "down" if mac => "↓",
        "left" => "LeftArrow",
        "right" => "RightArrow",
        "up" => "UpArrow",
        "down" => "DownArrow",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "delete" => "Del",
        "back" => "BrowserBack",
        "forward" => "BrowserForward",
        "menu" => "ContextMenu",
        "capslock" => "CapsLock",
        "numlock" => "NumLock",
        "scrolllock" => "ScrollLock",
        "pause" | "pausebreak" => "PauseBreak",
        "add" => "NumPad_Add",
        "subtract" => "NumPad_Subtract",
        "multiply" => "NumPad_Multiply",
        "divide" => "NumPad_Divide",
        "decimal" => "NumPad_Decimal",
        key => {
            let mut rest = key.chars();
            let first = rest.next().into_iter().flat_map(char::to_uppercase);
            return first.chain(rest).collect::<String>().into();
        }
    };
    name.into()
}
