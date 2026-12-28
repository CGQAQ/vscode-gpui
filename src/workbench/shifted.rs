//! A keyboard reports Shift+[ as "{" without Shift. Defaults, shortcut files and
//! extensions name the key instead, as in "shift+[". Translate between the two.
#[cfg(target_os = "macos")]
use super::menus::key_places;
use gpui::{App, Keystroke};

// Windows asks the system about the active layout, and so does macOS for a key
// that was pressed. Elsewhere assume a US one, which is also how VS Code names
// the keys in a shortcut.
#[cfg(any(not(windows), test))]
const KEYS: &str = "`1234567890-=[]\\;',./";
#[cfg(any(not(windows), test))]
const SYMBOLS: &str = "~!@#$%^&*()_+{}|:\"<>?";

#[cfg(any(not(windows), test))]
fn swap(key: &Keystroke, from: &str, to: &str, shift: bool) -> Option<Keystroke> {
    if key.key.len() != 1 || key.modifiers.shift == shift {
        return None;
    }
    let at = from.find(&key.key)?;
    let mut key = key.clone();
    key.key = to[at..=at].to_owned();
    key.modifiers.shift = shift;
    Some(key)
}

/// The spelling a shortcut file uses for a typed symbol. None if both agree.
pub(super) fn written(key: &Keystroke, cx: &App) -> Option<Keystroke> {
    #[cfg(windows)]
    {
        let mapped = cx.keyboard_mapper().map_key_equivalent(key.clone(), false);
        (mapped.modifiers().shift && !key.modifiers.shift).then(|| Keystroke {
            modifiers: *mapped.modifiers(),
            key: mapped.key().to_owned(),
            key_char: key.key_char.clone(),
        })
    }
    #[cfg(not(windows))]
    {
        let _ = cx;
        #[cfg(target_os = "macos")]
        if let Some(found) = key_places::without_shift(key) {
            return found;
        }
        swap(key, SYMBOLS, KEYS, true)
    }
}

/// What a keyboard sends for a default shortcut such as "ctrl-shift-5". GPUI
/// already translates loaded bindings on Windows. None if both agree.
#[cfg(any(not(windows), test))]
pub(crate) fn typed(keys: &str, os: gpui::OperatingSystem) -> Option<String> {
    let mut changed = false;
    let mut parts = vec![];
    for part in keys.split_whitespace() {
        let key = Keystroke::parse_with_os(part, os).ok()?;
        parts.push(match swap(&key, KEYS, SYMBOLS, false) {
            Some(typed) => {
                changed = true;
                typed.unparse(os)
            }
            None => part.to_owned(),
        });
    }
    changed.then(|| parts.join(" "))
}

/// The event a real keyboard would produce, for desktop checks.
#[cfg(feature = "smoke")]
pub(super) fn event(key: Keystroke, cx: &App) -> Keystroke {
    #[cfg(windows)]
    return cx
        .keyboard_mapper()
        .map_key_equivalent(key, false)
        .inner()
        .clone();
    #[cfg(not(windows))]
    {
        let _ = cx;
        swap(&key, KEYS, SYMBOLS, false).unwrap_or(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::OperatingSystem::{Linux, Mac};

    #[test]
    fn symbols_and_shifted_keys_translate_both_ways() {
        assert_eq!(KEYS.len(), SYMBOLS.len());
        for (os, written, typed_keys) in [
            (Mac, "cmd-shift-[", "cmd-{"),
            (Mac, "cmd-shift-\\", "cmd-|"),
            (Linux, "ctrl-shift--", "ctrl-_"),
            (Linux, "ctrl-shift-5", "ctrl-%"),
            (Linux, "ctrl-shift-`", "ctrl-~"),
            (Mac, "cmd-k cmd-shift-.", "cmd-k cmd->"),
        ] {
            assert_eq!(typed(written, os).as_deref(), Some(typed_keys));
            let last = |keys: &str| {
                Keystroke::parse_with_os(keys.split(' ').next_back().unwrap(), os).unwrap()
            };
            assert_eq!(
                swap(&last(typed_keys), SYMBOLS, KEYS, true),
                Some(last(written))
            );
        }
        for keys in [
            "cmd-[",
            "cmd-shift-p",
            "shift-left",
            "cmd-k cmd-right",
            "f12",
        ] {
            assert_eq!(typed(keys, Mac), None, "{keys}");
            for key in keys.split(' ') {
                let key = Keystroke::parse_with_os(key, Mac).unwrap();
                assert_eq!(swap(&key, SYMBOLS, KEYS, true), None);
            }
        }
    }
}
