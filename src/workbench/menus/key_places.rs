//! Keys by their place on the keyboard, such as `[KeyA]` for the one that is an
//! A in the United States. A pressed key arrives as what it writes, so ask the
//! system what the key at that place writes with the present layout.
use super::key_names;
use gpui::{Keystroke, OperatingSystem};
use std::sync::RwLock;

/// A key that writes something else with another layout.
pub(super) struct Place {
    /// Its name in the browser.
    pub name: &'static str,
    /// Its number for Windows.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub scan: u32,
    /// Its number for macOS.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub mac: u16,
    /// What it writes in the United States.
    pub us: char,
}

const fn place(name: &'static str, scan: u32, mac: u16, us: char) -> Place {
    Place {
        name,
        scan,
        mac,
        us,
    }
}

pub(super) const PLACES: [Place; 48] = [
    place("Backquote", 0x29, 0x32, '`'),
    place("Digit1", 0x02, 0x12, '1'),
    place("Digit2", 0x03, 0x13, '2'),
    place("Digit3", 0x04, 0x14, '3'),
    place("Digit4", 0x05, 0x15, '4'),
    place("Digit5", 0x06, 0x17, '5'),
    place("Digit6", 0x07, 0x16, '6'),
    place("Digit7", 0x08, 0x1a, '7'),
    place("Digit8", 0x09, 0x1c, '8'),
    place("Digit9", 0x0a, 0x19, '9'),
    place("Digit0", 0x0b, 0x1d, '0'),
    place("Minus", 0x0c, 0x1b, '-'),
    place("Equal", 0x0d, 0x18, '='),
    place("KeyQ", 0x10, 0x0c, 'q'),
    place("KeyW", 0x11, 0x0d, 'w'),
    place("KeyE", 0x12, 0x0e, 'e'),
    place("KeyR", 0x13, 0x0f, 'r'),
    place("KeyT", 0x14, 0x11, 't'),
    place("KeyY", 0x15, 0x10, 'y'),
    place("KeyU", 0x16, 0x20, 'u'),
    place("KeyI", 0x17, 0x22, 'i'),
    place("KeyO", 0x18, 0x1f, 'o'),
    place("KeyP", 0x19, 0x23, 'p'),
    place("BracketLeft", 0x1a, 0x21, '['),
    place("BracketRight", 0x1b, 0x1e, ']'),
    place("KeyA", 0x1e, 0x00, 'a'),
    place("KeyS", 0x1f, 0x01, 's'),
    place("KeyD", 0x20, 0x02, 'd'),
    place("KeyF", 0x21, 0x03, 'f'),
    place("KeyG", 0x22, 0x05, 'g'),
    place("KeyH", 0x23, 0x04, 'h'),
    place("KeyJ", 0x24, 0x26, 'j'),
    place("KeyK", 0x25, 0x28, 'k'),
    place("KeyL", 0x26, 0x25, 'l'),
    place("Semicolon", 0x27, 0x29, ';'),
    place("Quote", 0x28, 0x27, '\''),
    place("Backslash", 0x2b, 0x2a, '\\'),
    place("IntlBackslash", 0x56, 0x0a, '<'),
    place("KeyZ", 0x2c, 0x06, 'z'),
    place("KeyX", 0x2d, 0x07, 'x'),
    place("KeyC", 0x2e, 0x08, 'c'),
    place("KeyV", 0x2f, 0x09, 'v'),
    place("KeyB", 0x30, 0x0b, 'b'),
    place("KeyN", 0x31, 0x2d, 'n'),
    place("KeyM", 0x32, 0x2e, 'm'),
    place("Comma", 0x33, 0x2b, ','),
    place("Period", 0x34, 0x2f, '.'),
    place("Slash", 0x35, 0x2c, '/'),
];

type Keys = [Option<String>; PLACES.len()];

/// What the keys write.
#[derive(Clone)]
struct Written {
    plain: Keys,
    /// With Shift, on systems where GPUI reports that instead of the key.
    #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
    shifted: Option<Keys>,
}

/// Without and with Command. If the system gives no answer, the layout is that
/// of the United States.
static LAYOUT: RwLock<Option<[Written; 2]>> = RwLock::new(None);

/// Looks at the present layout. Only the main thread can ask for it, but others
/// read shortcuts, too.
pub(super) fn learn() {
    *LAYOUT.write().unwrap_or_else(|error| error.into_inner()) = layout();
}

/// A layout for desktop checks: that of the United States, but for these keys.
#[cfg(feature = "smoke")]
pub(in crate::workbench) fn pretend(others: &[(&str, &str)]) {
    let keys = PLACES.each_ref().map(|place| {
        let other = others.iter().find(|(name, _)| *name == place.name);
        Some(other.map_or_else(|| place.us.to_string(), |(_, key)| (*key).to_owned()))
    });
    let written = Written {
        plain: keys,
        shifted: None,
    };
    *LAYOUT.write().unwrap() = Some([written.clone(), written]);
}

/// The name between the brackets.
fn inside(key: &str) -> Option<&str> {
    key.strip_prefix('[')?
        .strip_suffix(']')
        .filter(|name| !name.is_empty())
}

fn find(name: &str) -> Option<usize> {
    PLACES
        .iter()
        .position(|place| place.name.eq_ignore_ascii_case(name))
}

/// What a key is called in `keybindings.json` that does the same with each
/// layout.
fn fixed(name: &str) -> Option<&str> {
    Some(match name {
        "numpadenter" => "enter",
        "numpaddivide" => "numpad_divide",
        "numpadmultiply" => "numpad_multiply",
        "numpadsubtract" => "numpad_subtract",
        "numpadadd" => "numpad_add",
        "numpaddecimal" => "numpad_decimal",
        "numpadcomma" => "numpad_separator",
        "pause" => "pausebreak",
        "enter" | "escape" | "backspace" | "tab" | "space" | "capslock" | "scrolllock"
        | "numlock" | "insert" | "delete" | "home" | "end" | "pageup" | "pagedown"
        | "arrowleft" | "arrowright" | "arrowup" | "arrowdown" | "contextmenu" => name,
        _ => {
            let number = |rest: &str| rest.parse::<u8>().ok();
            let is_function = (name.strip_prefix('f').and_then(number))
                .is_some_and(|number| (1..=24).contains(&number));
            let is_digit = (name.strip_prefix("numpad").and_then(number)).is_some_and(|n| n < 10);
            return (is_function || is_digit).then_some(name);
        }
    })
}

/// Whether this is the name of a key by its place. It has small letters only.
pub(super) fn known(key: &str) -> bool {
    inside(key).is_some_and(|name| find(name).is_some() || fixed(name).is_some())
}

/// Puts the key of the present layout into a shortcut that names a place. If
/// there is none, the name of the place stays, and no pressed key fits.
pub(super) fn resolve(stroke: &mut Keystroke, os: OperatingSystem) {
    let Some(name) = inside(&stroke.key) else {
        return;
    };
    if let Some(name) = fixed(name) {
        stroke.key = key_names::reported(name, os).to_owned();
    } else if let Some(at) = find(name) {
        let known = LAYOUT.read().unwrap_or_else(|error| error.into_inner());
        let key = match &*known {
            Some(keys) => keys[usize::from(stroke.modifiers.platform)].plain[at].clone(),
            None => Some(PLACES[at].us.to_string()),
        };
        stroke.key = key.unwrap_or(std::mem::take(&mut stroke.key));
    }
}

/// The key that writes such a symbol with Shift, as shortcuts name it. The
/// outer answer is missing if nobody knows the layout.
#[cfg(target_os = "macos")]
pub(in crate::workbench) fn without_shift(key: &Keystroke) -> Option<Option<Keystroke>> {
    let known = LAYOUT.read().unwrap_or_else(|error| error.into_inner());
    let written = &known.as_ref()?[usize::from(key.modifiers.platform)];
    (written.shifted.is_some()).then(|| written.without_shift(key))
}

#[cfg(any(target_os = "macos", test))]
impl Written {
    fn without_shift(&self, key: &Keystroke) -> Option<Keystroke> {
        let is_it = |one: &Option<String>| one.as_ref() == Some(&key.key);
        // The symbol can have a key of its own as well.
        if key.modifiers.shift || self.plain.iter().any(is_it) {
            return None;
        }
        let at = self.shifted.as_ref()?.iter().position(is_it)?;
        let mut key = key.clone();
        key.key = self.plain[at].clone()?;
        key.modifiers.shift = true;
        Some(key)
    }
}

/// GPUI has no way to ask the keyboard of a Linux desktop.
#[cfg(not(any(windows, target_os = "macos")))]
fn layout() -> Option<[Written; 2]> {
    None
}

#[cfg(windows)]
fn layout() -> Option<[Written; 2]> {
    let written = Written {
        plain: PLACES.each_ref().map(written),
        shifted: None,
    };
    Some([written.clone(), written])
}

/// Some layouts have other letters while Command is down, and layouts without
/// Latin letters always use those for shortcuts.
#[cfg(target_os = "macos")]
fn layout() -> Option<[Written; 2]> {
    use mac::{COMMAND, SHIFT};
    let read = |held| PLACES.each_ref().map(|place| mac::typed(place.mac, held));
    let plain = Written {
        plain: read(0),
        shifted: Some(read(SHIFT)),
    };
    if plain.plain.iter().all(Option::is_none) {
        return None;
    }
    let command = with_command(&plain, read(COMMAND), read(COMMAND | SHIFT));
    let latin = |keys: &Keys| {
        // The key of the letter A has the number zero.
        let first = PLACES.iter().position(|place| place.mac == 0);
        let key = first.and_then(|at| keys[at].as_ref());
        key.is_some_and(|key| key.is_ascii())
    };
    let is_other = !latin(&plain.plain) && latin(&command.plain);
    Some([if is_other { command.clone() } else { plain }, command])
}

/// The same rules as in `parse_keystroke` of GPUI for macOS.
#[cfg(any(target_os = "macos", test))]
fn with_command(without: &Written, plain: Keys, mut shifted: Keys) -> Written {
    for (at, key) in shifted.iter_mut().enumerate() {
        if *key != plain[at] {
            continue;
        }
        let large = plain[at].as_ref().map(|key| key.to_ascii_uppercase());
        *key = match large != plain[at] {
            true => large,
            false => (without.shifted.as_ref()).and_then(|keys| keys[at].clone()),
        };
    }
    Written {
        plain,
        shifted: Some(shifted),
    }
}

/// What the key writes by itself, as GPUI reports it.
#[cfg(windows)]
fn written(place: &Place) -> Option<String> {
    use ::windows::Win32::UI::Input::KeyboardAndMouse::{
        MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK_EX, MapVirtualKeyW,
    };
    // SAFETY: both only look into the layout of this thread.
    let code = unsafe {
        let key = MapVirtualKeyW(place.scan, MAPVK_VSC_TO_VK_EX);
        MapVirtualKeyW(key, MAPVK_VK_TO_CHAR)
    };
    // The high word tells whether the key only starts a letter.
    let key = char::from_u32(code & 0xffff).filter(|key| *key != '\0')?;
    Some(key.to_ascii_lowercase().to_string())
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn TISCopyCurrentKeyboardLayoutInputSource() -> *const c_void;
        fn TISGetInputSourceProperty(source: *const c_void, key: *const c_void) -> *const c_void;
        fn UCKeyTranslate(
            layout: *const c_void,
            key: u16,
            action: u16,
            modifiers: u32,
            keyboard: u32,
            options: u32,
            dead: *mut u32,
            room: usize,
            length: *mut usize,
            text: *mut u16,
        ) -> i32;
        fn LMGetKbdType() -> u8;
        static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
        fn CFRelease(object: *const c_void);
    }

    pub(super) const COMMAND: u32 = 1;
    pub(super) const SHIFT: u32 = 2;

    /// What a key writes while these are held. Accents that wait for a letter
    /// count as well.
    pub(super) fn typed(key: u16, held: u32) -> Option<String> {
        const DOWN: u16 = 0;
        const NO_DEAD_KEYS: u32 = 1;
        let mut text = [0; 4];
        let mut length = 0;
        // SAFETY: the layout belongs to the source, which stays until the end.
        // The buffer has the size that the call gets to know.
        let failed = unsafe {
            let source = TISCopyCurrentKeyboardLayoutInputSource();
            if source.is_null() {
                return None;
            }
            let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
            let failed = data.is_null() || {
                let mut dead = 0;
                UCKeyTranslate(
                    CFDataGetBytePtr(data).cast(),
                    key,
                    DOWN,
                    held,
                    LMGetKbdType().into(),
                    NO_DEAD_KEYS,
                    &mut dead,
                    text.len(),
                    &mut length,
                    text.as_mut_ptr(),
                ) != 0
            };
            CFRelease(source);
            failed
        };
        let text = String::from_utf16(text.get(..length)?).ok()?;
        (!failed && !text.is_empty() && !text.contains(char::is_control)).then_some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const OS: OperatingSystem = OperatingSystem::Windows;

    fn resolved(text: &str) -> String {
        let mut stroke = Keystroke::parse_with_os(text, OS).unwrap();
        resolve(&mut stroke, OS);
        stroke.unparse(OS)
    }

    #[test]
    fn each_place_is_there_once() {
        for count in [
            PLACES
                .iter()
                .map(|place| place.scan)
                .collect::<HashSet<_>>()
                .len(),
            (PLACES.iter().map(|place| u32::from(place.mac)))
                .collect::<HashSet<_>>()
                .len(),
            (PLACES.iter().map(|place| u32::from(place.us)))
                .collect::<HashSet<_>>()
                .len(),
        ] {
            assert_eq!(count, PLACES.len());
        }
        let first = PLACES.iter().find(|place| place.mac == 0).unwrap();
        assert_eq!(first.name, "KeyA");
    }

    #[test]
    fn only_names_of_keys_are_known() {
        for name in [
            "[keya]",
            "[intlbackslash]",
            "[f24]",
            "[numpad0]",
            "[arrowup]",
            "[space]",
        ] {
            assert!(known(name), "{name}");
        }
        for name in [
            "[",
            "[]",
            "[keyä]",
            "[f25]",
            "[numpad10]",
            "keya",
            "[keya",
            "[left]",
        ] {
            assert!(!known(name), "{name}");
        }
    }

    #[test]
    fn a_place_becomes_the_key_there() {
        for (place, key) in [
            ("ctrl-[enter]", "ctrl-enter"),
            ("[arrowleft]", "left"),
            ("shift-[f5]", "shift-f5"),
            ("ctrl-[numpad3]", "ctrl-3"),
            ("[numpadadd]", "+"),
            ("ctrl-k", "ctrl-k"),
            // Tests never ask for the layout.
            ("ctrl-shift-[digit1]", "ctrl-shift-1"),
            ("alt-[bracketleft]", "alt-["),
            ("ctrl-[nothing]", "ctrl-[nothing]"),
        ] {
            assert_eq!(resolved(place), key);
        }
    }

    fn written(plain: &[(&str, &str)]) -> Keys {
        PLACES.each_ref().map(|place| {
            let found = plain.iter().find(|(name, _)| *name == place.name);
            found.map(|(_, key)| (*key).to_owned())
        })
    }

    #[test]
    fn a_symbol_leads_to_its_key_on_each_layout() {
        // Germany, where the semicolon is on the key of the comma.
        let plain = [
            ("Digit2", "2"),
            ("Semicolon", "ö"),
            ("Comma", ","),
            ("Quote", "ä"),
        ];
        let shifted = [
            ("Digit2", "\""),
            ("Semicolon", "Ö"),
            ("Comma", ";"),
            ("Quote", "Ä"),
        ];
        let german = Written {
            plain: written(&plain),
            shifted: Some(written(&shifted)),
        };
        let find = |keys: &Written, text: &str| {
            let key = Keystroke {
                key: text.into(),
                ..Default::default()
            };
            let found = keys.without_shift(&key)?;
            assert!(found.modifiers.shift);
            Some(found.key)
        };
        for (text, key) in [("\"", "2"), ("Ö", "ö"), (";", ",")] {
            assert_eq!(find(&german, text).as_deref(), Some(key));
        }
        for text in ["2", "ö", "%", "enter"] {
            assert_eq!(find(&german, text), None);
        }

        // With Command, the system says the same with Shift and without.
        let command = with_command(&german, written(&plain), written(&plain));
        assert_eq!(find(&command, "\"").as_deref(), Some("2"));
        assert_eq!(find(&command, ";").as_deref(), Some(","));
        // Or it has other symbols then, as for Russia.
        let command = with_command(&german, written(&plain), written(&[("Digit2", "@")]));
        assert_eq!(find(&command, "@").as_deref(), Some("2"));
        assert_eq!(find(&command, "\""), None);
        // Letters have a large form.
        let key = [("KeyS", "s")];
        let command = with_command(&german, written(&key), written(&key));
        let at = super::find("KeyS").unwrap();
        assert_eq!(command.shifted.unwrap()[at].as_deref(), Some("S"));
    }

    /// Whatever layout this computer has, its letters are different.
    #[cfg(windows)]
    #[test]
    fn windows_says_what_a_place_writes() {
        let [keys, _] = layout().unwrap();
        assert!(
            keys.plain
                .iter()
                .flatten()
                .all(|key| *key == key.to_lowercase())
        );
        let letters = PLACES.iter().filter(|place| place.name.starts_with("Key"));
        let letters: HashSet<_> = letters.filter_map(super::written).collect();
        assert_eq!(letters.len(), 26);
    }
}
