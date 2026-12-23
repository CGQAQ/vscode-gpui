//! What a shell gets for a key, as xterm sends it.
use gpui::Keystroke;

/// What the program in the terminal and the settings ask for.
#[derive(Clone, Copy, Default)]
pub(super) struct Mode {
    pub application_cursor: bool,
    /// Option on macOS types other letters, unless a setting says it is Alt.
    pub alt_types: bool,
    /// Alt Gr on Windows is the same as Ctrl and Alt.
    pub alt_gr: bool,
}

pub(super) fn encode(stroke: &Keystroke, mode: Mode) -> Option<String> {
    let m = stroke.modifiers;
    if m.platform {
        return None;
    }
    let key = stroke.key.as_str();
    let typed = stroke.key_char.as_deref();
    let alone = !(m.shift || m.alt || m.control);
    let held = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control);
    let alt = |text: &str| match m.alt {
        true => format!("\x1b{text}"),
        false => text.to_owned(),
    };
    let numbered = |number: u8| match alone {
        true => format!("\x1b[{number}~"),
        false => format!("\x1b[{number};{held}~"),
    };
    let lettered = |letter: char, plain: char| match alone {
        true => format!("\x1b{plain}{letter}"),
        false => format!("\x1b[1;{held}{letter}"),
    };
    let arrow = if mode.application_cursor { 'O' } else { '[' };
    Some(match key {
        "enter" => alt("\r"),
        "escape" => alt("\x1b"),
        "backspace" if m.control => alt("\x08"),
        "backspace" => alt("\x7f"),
        "tab" if m.shift => "\x1b[Z".into(),
        "tab" => "\t".into(),
        "space" if m.control => alt("\0"),
        "space" => alt(" "),
        // With Ctrl or Shift it copies and pastes in many programs.
        "insert" if m.control || m.shift => return None,
        "insert" => "\x1b[2~".into(),
        "delete" => numbered(3),
        "pageup" | "pagedown" if m.shift => return None,
        "pageup" => numbered(5),
        "pagedown" => numbered(6),
        "up" => lettered('A', arrow),
        "down" => lettered('B', arrow),
        "right" => lettered('C', arrow),
        "left" => lettered('D', arrow),
        "home" => lettered('H', arrow),
        "end" => lettered('F', arrow),
        "f1" => lettered('P', 'O'),
        "f2" => lettered('Q', 'O'),
        "f3" => lettered('R', 'O'),
        "f4" => lettered('S', 'O'),
        "f5" => numbered(15),
        "f6" => numbered(17),
        "f7" => numbered(18),
        "f8" => numbered(19),
        "f9" => numbered(20),
        "f10" => numbered(21),
        "f11" => numbered(23),
        "f12" => numbered(24),
        _ if m.alt && (mode.alt_types && !m.control || mode.alt_gr && m.control) => {
            typed?.to_owned()
        }
        _ if m.control => alt(control(key, m.shift)?.encode_utf8(&mut [0; 4])),
        _ if m.alt => {
            let mut letters = key.chars();
            let letter = letters.next().filter(|_| letters.next().is_none())?;
            match m.shift {
                true => alt(&letter.to_uppercase().to_string()),
                false => alt(key),
            }
        }
        _ => typed
            .or_else(|| (key.chars().count() == 1).then_some(key))?
            .to_owned(),
    })
}

/// Keyboards report the symbols above the digits without Shift.
fn control(key: &str, shift: bool) -> Option<char> {
    let &[byte] = key.as_bytes() else {
        return None;
    };
    Some(char::from(match byte {
        b'a'..=b'z' if !shift => byte & 0x1f,
        b'@' | b'[' | b'\\' | b']' | b'^' | b'_' => byte & 0x1f,
        b'3'..=b'7' if !shift => byte - b'3' + 0x1b,
        b'8' if !shift => 0x7f,
        _ => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(keys: &'static str, typed: Option<&str>, mode: Mode) -> Option<String> {
        let mut stroke = Keystroke::parse(keys).unwrap();
        stroke.key_char = typed.map(str::to_owned);
        encode(&stroke, mode)
    }

    #[test]
    fn keys_become_what_xterm_sends() {
        for (keys, text) in [
            ("enter", "\r"),
            ("alt-enter", "\x1b\r"),
            ("backspace", "\x7f"),
            ("ctrl-backspace", "\x08"),
            ("tab", "\t"),
            ("shift-tab", "\x1b[Z"),
            ("ctrl-space", "\0"),
            ("delete", "\x1b[3~"),
            ("shift-delete", "\x1b[3;2~"),
            ("insert", "\x1b[2~"),
            ("ctrl-pageup", "\x1b[5;5~"),
            ("up", "\x1b[A"),
            ("ctrl-alt-left", "\x1b[1;7D"),
            ("f1", "\x1bOP"),
            ("shift-f4", "\x1b[1;2S"),
            ("f5", "\x1b[15~"),
            ("f12", "\x1b[24~"),
            ("ctrl-f12", "\x1b[24;5~"),
            ("ctrl-c", "\x03"),
            ("ctrl-[", "\x1b"),
            ("ctrl-_", "\x1f"),
            ("ctrl-6", "\x1e"),
            ("ctrl-8", "\x7f"),
            ("alt-f", "\x1bf"),
            ("alt-shift-f", "\x1bF"),
            ("alt-.", "\x1b."),
            ("ctrl-alt-c", "\x1b\x03"),
        ] {
            assert_eq!(
                sent(keys, None, Mode::default()).as_deref(),
                Some(text),
                "{keys}"
            );
        }
        for keys in ["cmd-c", "ctrl-shift-c", "ctrl-1", "shift-insert", "f13"] {
            assert_eq!(sent(keys, None, Mode::default()), None, "{keys}");
        }
    }

    #[test]
    fn programs_can_ask_for_other_arrows() {
        let mode = Mode {
            application_cursor: true,
            ..Default::default()
        };
        assert_eq!(sent("up", None, mode).as_deref(), Some("\x1bOA"));
        assert_eq!(sent("end", None, mode).as_deref(), Some("\x1bOF"));
        assert_eq!(sent("shift-up", None, mode).as_deref(), Some("\x1b[1;2A"));
    }

    #[test]
    fn alt_can_be_a_way_to_type_letters() {
        let plain = Mode::default();
        assert_eq!(sent("alt-l", Some("l"), plain).as_deref(), Some("\x1bl"));
        let mac = Mode {
            alt_types: true,
            ..plain
        };
        assert_eq!(sent("alt-l", Some("@"), mac).as_deref(), Some("@"));
        assert_eq!(sent("alt-enter", None, mac).as_deref(), Some("\x1b\r"));
        assert_eq!(sent("ctrl-alt-c", None, mac).as_deref(), Some("\x1b\x03"));
        let windows = Mode {
            alt_gr: true,
            ..plain
        };
        assert_eq!(sent("ctrl-alt-q", Some("@"), windows).as_deref(), Some("@"));
        assert_eq!(sent("ctrl-alt-c", None, windows), None);
        assert_eq!(sent("alt-l", Some("l"), windows).as_deref(), Some("\x1bl"));
    }
}
