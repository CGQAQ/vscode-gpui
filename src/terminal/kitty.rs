//! The keyboard protocol of the terminal Kitty. A program that asks for it
//! can tell keys apart that are the same in all other terminals, such as
//! Shift+Enter and Enter.
use super::keys::{self, Mode};
use gpui::Keystroke;

/// Keys that would be the same as others get a sequence of their own.
const APART: u8 = 1;
/// Tell about repeated and released keys.
const EVENTS: u8 = 2;
/// Also tell what a key types with Shift.
const SHIFTED: u8 = 4;
/// Even letters come as sequences.
const ALL: u8 = 8;
/// Those sequences have the text too.
const TEXT: u8 = 16;

/// How many wishes a screen remembers.
const DEEP: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Event {
    Press,
    Repeat,
    Release,
}

/// What programs asked for. A program with a screen of its own does not
/// change what the shell wanted.
#[derive(Default)]
pub(super) struct Kitty {
    pub on: bool,
    screens: [Wishes; 2],
}

#[derive(Default)]
struct Wishes {
    now: u8,
    before: Vec<u8>,
}

impl Kitty {
    pub fn flags(&self, other: bool) -> u8 {
        match self.on {
            true => self.screens[usize::from(other)].now,
            false => 0,
        }
    }

    /// Read a sequence that ends with `u`. Gives an answer to a question.
    pub fn read(&mut self, prefix: Option<u8>, params: &[&[u16]], other: bool) -> Option<String> {
        if !self.on {
            return None;
        }
        let number = |ix: usize| params.get(ix).and_then(|param| param.first()).copied();
        let flags = number(0).unwrap_or(0) as u8 & 31;
        let wishes = &mut self.screens[usize::from(other)];
        match prefix {
            Some(b'?') => return Some(format!("\x1b[?{}u", wishes.now)),
            Some(b'>') => {
                if wishes.before.len() == DEEP {
                    wishes.before.remove(0);
                }
                wishes.before.push(wishes.now);
                wishes.now = flags;
            }
            Some(b'<') => {
                for _ in 0..number(0).unwrap_or(1).clamp(1, DEEP as u16) {
                    wishes.now = wishes.before.pop().unwrap_or(0);
                }
            }
            Some(b'=') => match number(1).unwrap_or(1) {
                1 => wishes.now = flags,
                2 => wishes.now |= flags,
                3 => wishes.now &= !flags,
                _ => {}
            },
            _ => {}
        }
        None
    }

    /// The terminal starts from nothing.
    pub fn reset(&mut self) {
        self.screens = Default::default();
    }
}

/// How the sequence of a key ends, with its number in front.
enum Form {
    Letter(char),
    Tilde(u8),
    Number(u32),
}

fn form(key: &str) -> Option<Form> {
    let one = |text: &str| {
        let mut letters = text.chars();
        letters.next().filter(|_| letters.next().is_none())
    };
    Some(match key {
        "escape" => Form::Number(27),
        "enter" => Form::Number(13),
        "tab" => Form::Number(9),
        "backspace" => Form::Number(127),
        "space" => Form::Number(32),
        "insert" => Form::Tilde(2),
        "delete" => Form::Tilde(3),
        "pageup" => Form::Tilde(5),
        "pagedown" => Form::Tilde(6),
        "up" => Form::Letter('A'),
        "down" => Form::Letter('B'),
        "right" => Form::Letter('C'),
        "left" => Form::Letter('D'),
        "home" => Form::Letter('H'),
        "end" => Form::Letter('F'),
        "f1" => Form::Letter('P'),
        "f2" => Form::Letter('Q'),
        // Its letter would be an answer about the cursor.
        "f3" => Form::Tilde(13),
        "f4" => Form::Letter('S'),
        key => match key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
            Some(5) => Form::Tilde(15),
            Some(n @ 6..=10) => Form::Tilde(11 + n),
            Some(n @ 11..=12) => Form::Tilde(12 + n),
            Some(n @ 13..=35) => Form::Number(57_363 + u32::from(n)),
            _ => Form::Number(one(key)?.into()),
        },
    })
}

/// What a program gets for a key. None if the key means nothing to it.
pub(super) fn encode(stroke: &Keystroke, mode: Mode, flags: u8, event: Event) -> Option<String> {
    let has = |flag| flags & flag != 0;
    if event == Event::Release && !has(EVENTS) {
        return None;
    }
    if !has(APART | ALL) && event != Event::Release {
        return keys::encode(stroke, mode);
    }
    let m = stroke.modifiers;
    let key = stroke.key.as_str();
    // Some keys are for the terminal itself, whatever a program wants.
    let own = match key {
        "insert" => m.control || m.shift,
        "pageup" | "pagedown" => m.shift,
        _ => false,
    };
    if m.platform || own {
        return None;
    }
    let form = form(key)?;
    let types = |text: &&str| !text.is_empty() && !text.chars().any(char::is_control);
    let text = stroke.key_char.as_deref().filter(types);
    // Such keys only choose another letter.
    let other = m.alt && (mode.alt_types && !m.control || mode.alt_gr && m.control);
    let picks = other && text.is_some() && matches!(form, Form::Number(33..));
    let held = match picks {
        true => u8::from(m.shift),
        false => u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control),
    };
    let edits = matches!(key, "enter" | "tab" | "backspace");
    if !has(ALL) {
        // A shell must stay usable after a program left these flags behind.
        if edits && event == Event::Release {
            return None;
        }
        if edits && held == 0 {
            return keys::encode(stroke, mode);
        }
        if held <= 1 && matches!(form, Form::Number(32..=126 | 128..=57_343)) {
            if event != Event::Release {
                return keys::encode(stroke, mode);
            }
        } else if held <= 1 && event != Event::Release && matches!(form, Form::Number(57_600..)) {
            return text.map(str::to_owned);
        }
    }
    let kind = match event {
        Event::Repeat if has(EVENTS) => ":2",
        Event::Release => ":3",
        _ => "",
    };
    let mut held = match (held, kind) {
        (0, "") => String::new(),
        _ => format!("{}{kind}", held + 1),
    };
    Some(match form {
        Form::Letter(letter) if held.is_empty() => format!("\x1b[{letter}"),
        Form::Letter(letter) => format!("\x1b[1;{held}{letter}"),
        Form::Tilde(number) if held.is_empty() => format!("\x1b[{number}~"),
        Form::Tilde(number) => format!("\x1b[{number};{held}~"),
        Form::Number(number) => {
            let mut number = number.to_string();
            if has(SHIFTED)
                && m.shift
                && let Some(shifted) = shifted(key, text)
            {
                number += &format!(":{}", u32::from(shifted));
            }
            let text = text.filter(|_| has(ALL) && has(TEXT) && event != Event::Release);
            let text = text.filter(|_| picks || !m.alt && !m.control);
            if let Some(text) = text {
                let letters: Vec<_> = text.chars().map(|ch| u32::from(ch).to_string()).collect();
                held += &format!(";{}", letters.join(":"));
            }
            let separator = if held.is_empty() { "" } else { ";" };
            format!("\x1b[{number}{separator}{held}u")
        }
    })
}

/// The letter that a key types with Shift, if it is another one.
fn shifted(key: &str, text: Option<&str>) -> Option<char> {
    let mut letters = key.chars();
    let letter = letters.next().filter(|_| letters.next().is_none())?;
    let mut typed = text.unwrap_or_default().chars();
    let typed = typed.next().filter(|_| typed.next().is_none());
    let shifted = typed.or_else(|| letter.to_uppercase().next())?;
    (shifted != letter).then_some(shifted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(keys: &'static str, typed: Option<&str>) -> Keystroke {
        let mut stroke = Keystroke::parse(keys).unwrap();
        stroke.key_char = typed.map(str::to_owned);
        stroke
    }

    fn sent(keys: &'static str, typed: Option<&str>, flags: u8, event: Event) -> Option<String> {
        encode(&stroke(keys, typed), Mode::default(), flags, event)
    }

    #[test]
    fn keys_that_were_the_same_come_apart() {
        for (keys, typed, text) in [
            ("a", Some("a"), "a"),
            ("shift-a", Some("A"), "A"),
            ("enter", None, "\r"),
            ("shift-enter", None, "\x1b[13;2u"),
            ("ctrl-enter", None, "\x1b[13;5u"),
            ("tab", None, "\t"),
            ("shift-tab", None, "\x1b[9;2u"),
            ("backspace", None, "\x7f"),
            ("ctrl-backspace", None, "\x1b[127;5u"),
            ("escape", None, "\x1b[27u"),
            ("space", Some(" "), " "),
            ("ctrl-space", None, "\x1b[32;5u"),
            ("ctrl-c", None, "\x1b[99;5u"),
            ("ctrl-shift-a", None, "\x1b[97;6u"),
            ("ctrl-i", None, "\x1b[105;5u"),
            ("alt-f", None, "\x1b[102;3u"),
            ("up", None, "\x1b[A"),
            ("ctrl-up", None, "\x1b[1;5A"),
            ("f1", None, "\x1b[P"),
            ("f3", None, "\x1b[13~"),
            ("shift-f5", None, "\x1b[15;2~"),
            ("f12", None, "\x1b[24~"),
            ("f13", None, "\x1b[57376u"),
            ("delete", None, "\x1b[3~"),
        ] {
            let found = sent(keys, typed, APART, Event::Press);
            assert_eq!(found.as_deref(), Some(text), "{keys}");
        }
        for keys in ["cmd-c", "shift-insert", "shift-pageup"] {
            assert_eq!(sent(keys, None, APART, Event::Press), None, "{keys}");
        }
    }

    #[test]
    fn programs_can_ask_for_more() {
        let all = APART | EVENTS | SHIFTED | ALL | TEXT;
        for (keys, typed, flags, event, text) in [
            (
                "a",
                Some("a"),
                APART | EVENTS,
                Event::Release,
                Some("\x1b[97;1:3u"),
            ),
            ("a", Some("a"), APART | EVENTS, Event::Repeat, Some("a")),
            ("a", Some("a"), APART, Event::Release, None),
            (
                "up",
                None,
                APART | EVENTS,
                Event::Repeat,
                Some("\x1b[1;1:2A"),
            ),
            ("up", None, APART, Event::Repeat, Some("\x1b[A")),
            (
                "delete",
                None,
                APART | EVENTS,
                Event::Release,
                Some("\x1b[3;1:3~"),
            ),
            ("enter", None, APART | EVENTS, Event::Release, None),
            ("shift-enter", None, APART | EVENTS, Event::Release, None),
            (
                "enter",
                None,
                APART | EVENTS | ALL,
                Event::Release,
                Some("\x1b[13;1:3u"),
            ),
            ("enter", None, ALL, Event::Press, Some("\x1b[13u")),
            ("a", Some("a"), ALL, Event::Press, Some("\x1b[97u")),
            (
                "shift-a",
                Some("A"),
                ALL | SHIFTED,
                Event::Press,
                Some("\x1b[97:65;2u"),
            ),
            ("a", Some("a"), all, Event::Press, Some("\x1b[97;;97u")),
            (
                "shift-a",
                Some("A"),
                all,
                Event::Press,
                Some("\x1b[97:65;2;65u"),
            ),
            ("a", Some("a"), all, Event::Release, Some("\x1b[97;1:3u")),
            ("ctrl-a", None, all, Event::Press, Some("\x1b[97;5u")),
            // Nobody asked for sequences here.
            ("ctrl-c", None, 0, Event::Press, Some("\x03")),
            ("up", None, TEXT, Event::Press, Some("\x1b[A")),
        ] {
            let found = sent(keys, typed, flags, event);
            assert_eq!(found.as_deref(), text, "{keys} {flags} {event:?}");
        }
    }

    #[test]
    fn letters_behind_alt_stay_letters() {
        let mode = Mode {
            alt_gr: true,
            ..Default::default()
        };
        let at = stroke("ctrl-alt-q", Some("@"));
        let text = |flags| encode(&at, mode, flags, Event::Press);
        assert_eq!(text(APART).as_deref(), Some("@"));
        assert_eq!(text(ALL | TEXT).as_deref(), Some("\x1b[113;;64u"));
        let none = stroke("ctrl-alt-c", None);
        let found = encode(&none, mode, APART, Event::Press);
        assert_eq!(found.as_deref(), Some("\x1b[99;7u"));
    }

    #[test]
    fn wishes_are_kept_until_a_program_takes_them_back() {
        let mut kitty = Kitty::default();
        assert_eq!(kitty.read(Some(b'?'), &[], false), None);
        kitty.on = true;
        let ask = |kitty: &mut Kitty, other| kitty.read(Some(b'?'), &[], other).unwrap();
        assert_eq!(ask(&mut kitty, false), "\x1b[?0u");
        kitty.read(Some(b'>'), &[&[1]], false);
        kitty.read(Some(b'>'), &[&[31]], true);
        assert_eq!(ask(&mut kitty, false), "\x1b[?1u");
        assert_eq!(ask(&mut kitty, true), "\x1b[?31u");
        kitty.read(Some(b'='), &[&[8], &[2]], false);
        assert_eq!(kitty.flags(false), 9);
        kitty.read(Some(b'='), &[&[1], &[3]], false);
        assert_eq!(kitty.flags(false), 8);
        kitty.read(Some(b'='), &[&[3]], false);
        assert_eq!(kitty.flags(false), 3);
        kitty.read(Some(b'>'), &[&[4]], false);
        kitty.read(Some(b'<'), &[], false);
        assert_eq!(kitty.flags(false), 3);
        kitty.read(Some(b'<'), &[&[99]], false);
        assert_eq!(kitty.flags(false), 0);
        for _ in 0..100 {
            kitty.read(Some(b'>'), &[&[1]], false);
        }
        assert_eq!(kitty.screens[0].before.len(), DEEP);
        kitty.on = false;
        assert_eq!(kitty.flags(true), 0);
    }
}
