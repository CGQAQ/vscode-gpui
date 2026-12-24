//! Keys as a console of Windows knows them. ConPTY asks for this when it
//! starts. Programs then see every key with all that is held, and when it goes
//! up. A sequence has the code of the key, its place on the keyboard, its
//! letter, whether it is down, what is held and how often it came:
//! `ESC [ Vk ; Sc ; Uc ; Kd ; Cs ; Rc _`.
use gpui::{Keystroke, Modifiers};

const RIGHT_ALT: u16 = 1;
const LEFT_ALT: u16 = 2;
const LEFT_CTRL: u16 = 8;
const SHIFT: u16 = 0x10;
/// Keys that the number pad has too.
const ENHANCED: u16 = 0x100;

/// Whether `CSI ? 9001 h` or `l` came.
pub(super) fn asked(prefix: Option<u8>, params: &[&[u16]], suffix: char) -> Option<bool> {
    let wanted = prefix == Some(b'?') && params.iter().any(|param| *param == [9001]);
    match suffix {
        'h' if wanted => Some(true),
        'l' if wanted => Some(false),
        _ => None,
    }
}

fn sequence(code: u16, letter: u16, down: bool, held: u16) -> String {
    let (place, down) = (place(code), u8::from(down));
    format!("\x1b[{code};{place};{letter};{down};{held};1_")
}

/// The code of a key with a name, and whether the number pad has it too.
fn named(key: &str) -> Option<(u16, bool)> {
    Some(match key {
        "backspace" => (0x08, false),
        "tab" => (0x09, false),
        "enter" => (0x0d, false),
        "escape" => (0x1b, false),
        "space" => (0x20, false),
        "pageup" => (0x21, true),
        "pagedown" => (0x22, true),
        "end" => (0x23, true),
        "home" => (0x24, true),
        "left" => (0x25, true),
        "up" => (0x26, true),
        "right" => (0x27, true),
        "down" => (0x28, true),
        "insert" => (0x2d, true),
        "delete" => (0x2e, true),
        key => {
            let number = key.strip_prefix('f')?.parse::<u16>().ok()?;
            let known = (1..=24).contains(&number);
            return known.then_some((0x6f + number, false));
        }
    })
}

/// The only letter of a text.
fn single(text: &str) -> Option<char> {
    let mut letters = text.chars();
    letters.next().filter(|_| letters.next().is_none())
}

fn code(key: &str) -> Option<(u16, bool)> {
    let letter = match named(key) {
        Some(code) => return Some(code),
        None => single(key)?,
    };
    let upper = letter.to_ascii_uppercase();
    match upper {
        'A'..='Z' | '0'..='9' => Some((upper as u16, false)),
        _ => Some((on_layout(letter).unwrap_or(0), false)),
    }
}

/// What the key types while these others are held.
fn letter(stroke: &Keystroke) -> char {
    let held = stroke.modifiers;
    let typed = stroke.key_char.as_deref().and_then(single);
    match stroke.key.as_str() {
        "enter" if held.control => '\n',
        "enter" => '\r',
        "tab" => '\t',
        "escape" => '\x1b',
        "backspace" if held.control => '\x7f',
        "backspace" => '\x08',
        "space" => ' ',
        key if named(key).is_some() => '\0',
        // Alt Gr types letters of its own.
        _ if held.control && held.alt => typed.unwrap_or('\0'),
        key if held.control => match single(key).map(|key| key.to_ascii_lowercase()) {
            Some(key @ ('a'..='z' | '[' | '\\' | ']')) => char::from(key as u8 & 0x1f),
            _ => '\0',
        },
        key => typed.unwrap_or_else(|| match single(key) {
            Some(letter) if held.shift => letter.to_uppercase().next().unwrap_or(letter),
            letter => letter.unwrap_or('\0'),
        }),
    }
}

fn held(now: Modifiers, letter: char) -> u16 {
    let mut flags = if now.shift { SHIFT } else { 0 };
    if now.control {
        flags |= LEFT_CTRL;
    }
    if now.alt {
        let graph = now.control && letter != '\0';
        flags |= if graph { RIGHT_ALT } else { LEFT_ALT };
    }
    flags
}

/// What a program gets for a key. None if the key is for the terminal itself.
pub(super) fn encode(stroke: &Keystroke, down: bool) -> Option<String> {
    let m = stroke.modifiers;
    let own = match stroke.key.as_str() {
        "insert" => m.control || m.shift,
        "pageup" | "pagedown" => m.shift,
        _ => false,
    };
    if m.platform || own {
        return None;
    }
    let (code, enhanced) = code(&stroke.key)?;
    let letter = letter(stroke);
    let flags = held(m, letter) | if enhanced { ENHANCED } else { 0 };
    let units = letter.encode_utf16(&mut [0; 2]).to_vec();
    Some((units.iter().map(|unit| sequence(code, *unit, down, flags))).collect())
}

/// Shift, Ctrl and Alt are keys of their own.
pub(super) fn changed(before: Modifiers, now: Modifiers) -> String {
    let keys = [
        (0x10, before.shift, now.shift),
        (0x11, before.control, now.control),
        (0x12, before.alt, now.alt),
    ];
    (keys.into_iter().filter(|(_, was, is)| was != is))
        .map(|(code, _, down)| sequence(code, 0, down, held(now, '\0')))
        .collect()
}

#[cfg(windows)]
fn on_layout(letter: char) -> Option<u16> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, VkKeyScanExW};
    let unit = u16::try_from(u32::from(letter)).ok()?;
    // SAFETY: both only read the layout of this thread.
    let found = unsafe { VkKeyScanExW(unit, GetKeyboardLayout(0)) };
    (found != -1).then_some(found as u16 & 0xff)
}

/// Where the keys are on a keyboard from the United States.
#[cfg(not(windows))]
fn on_layout(letter: char) -> Option<u16> {
    const DIGITS: &str = ")!@#$%^&*(";
    if let Some(digit) = DIGITS.find(letter) {
        return Some(0x30 + digit as u16);
    }
    Some(match letter {
        ';' | ':' => 0xba,
        '=' | '+' => 0xbb,
        ',' | '<' => 0xbc,
        '-' | '_' => 0xbd,
        '.' | '>' => 0xbe,
        '/' | '?' => 0xbf,
        '`' | '~' => 0xc0,
        '[' | '{' => 0xdb,
        '\\' | '|' => 0xdc,
        ']' | '}' => 0xdd,
        '\'' | '"' => 0xde,
        _ => return None,
    })
}

#[cfg(windows)]
fn place(code: u16) -> u32 {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, MAPVK_VK_TO_VSC_EX, MapVirtualKeyExW,
    };
    // SAFETY: both only read the layout of this thread.
    let place =
        unsafe { MapVirtualKeyExW(code.into(), MAPVK_VK_TO_VSC_EX, Some(GetKeyboardLayout(0))) };
    place & 0xff
}

/// Only Windows knows it, and programs seldom ask.
#[cfg(not(windows))]
fn place(_: u16) -> u32 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sequence without the place of the key.
    fn told(keys: &'static str, typed: Option<&str>, down: bool) -> Option<String> {
        let mut stroke = Keystroke::parse(keys).unwrap();
        stroke.key_char = typed.map(str::to_owned);
        encode(&stroke, down).map(|text| without_place(&text))
    }

    fn without_place(text: &str) -> String {
        let one = |part: &str| {
            let mut fields: Vec<_> = part.split(';').collect();
            fields.remove(1);
            fields.join(" ")
        };
        let parts = text.split('_').filter(|part| !part.is_empty());
        let parts = parts.map(|part| one(part.strip_prefix("\x1b[").unwrap()));
        parts.collect::<Vec<_>>().join(", ")
    }

    #[test]
    fn keys_that_are_the_same_elsewhere_differ() {
        for (keys, typed, wanted) in [
            ("enter", None, "13 13 1 0 1"),
            ("shift-enter", None, "13 13 1 16 1"),
            ("ctrl-enter", None, "13 10 1 8 1"),
            ("a", Some("a"), "65 97 1 0 1"),
            ("shift-a", Some("A"), "65 65 1 16 1"),
            ("ctrl-a", None, "65 1 1 8 1"),
            ("ctrl-space", None, "32 32 1 8 1"),
            ("ctrl-shift-a", None, "65 1 1 24 1"),
            ("alt-a", None, "65 97 1 2 1"),
            ("ctrl-alt-q", Some("@"), "81 64 1 9 1"),
            ("ctrl-alt-q", None, "81 0 1 10 1"),
            ("tab", None, "9 9 1 0 1"),
            ("up", None, "38 0 1 256 1"),
            ("shift-up", None, "38 0 1 272 1"),
            ("ctrl-delete", None, "46 0 1 264 1"),
            ("f12", None, "123 0 1 0 1"),
            ("ctrl-backspace", None, "8 127 1 8 1"),
        ] {
            assert_eq!(told(keys, typed, true).as_deref(), Some(wanted), "{keys}");
        }
        assert_eq!(told("a", Some("a"), false).unwrap(), "65 97 0 0 1");
        // Two units make one sign.
        let sign = told("a", Some("😀"), true).unwrap();
        assert_eq!(sign, "65 55357 1 0 1, 65 56832 1 0 1");
        for keys in ["shift-pageup", "ctrl-insert", "shift-insert", "cmd-a"] {
            assert_eq!(told(keys, None, true), None, "{keys}");
        }
    }

    #[test]
    fn shift_is_a_key_of_its_own() {
        let none = Modifiers::default();
        let both = Modifiers {
            shift: true,
            control: true,
            ..none
        };
        let text = without_place(&changed(none, both));
        assert_eq!(text, "16 0 1 24 1, 17 0 1 24 1");
        assert_eq!(
            without_place(&changed(both, Modifiers::shift())),
            "17 0 0 16 1"
        );
        assert_eq!(changed(both, both), "");
    }

    #[test]
    fn a_console_asks_first() {
        assert_eq!(asked(Some(b'?'), &[&[9001]], 'h'), Some(true));
        assert_eq!(asked(Some(b'?'), &[&[1004], &[9001]], 'l'), Some(false));
        assert_eq!(asked(None, &[&[9001]], 'h'), None);
        assert_eq!(asked(Some(b'?'), &[&[1004]], 'h'), None);
        assert_eq!(asked(Some(b'?'), &[&[9001]], 'p'), None);
    }
}
