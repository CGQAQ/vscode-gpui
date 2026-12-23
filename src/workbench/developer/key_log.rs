//! Developer: Toggle Keyboard Shortcuts Troubleshooting. The log says what
//! each key does and why, and a frame shows where it went.
use super::*;
use gpui::{Keystroke, Task};
use menus::pressed::{Found, Pressed};

#[derive(Default)]
pub struct Log {
    pub on: bool,
    /// Around what had the keyboard at the last key.
    pub frame: Option<(areas::Area, Task<()>)>,
}

fn held(key: &Keystroke) -> String {
    let held = key.modifiers;
    let names = [
        (held.control, "ctrl"),
        (held.shift, "shift"),
        (held.alt, "alt"),
        (held.platform, "meta"),
    ];
    let names: Vec<_> = (names.iter()).filter(|(on, _)| *on).collect();
    let names: Vec<_> = names.iter().map(|(_, name)| *name).collect();
    names.join(",")
}

fn lines(key: &Keystroke, pressed: &Pressed, taken: bool) -> Vec<String> {
    let mut lines = vec![
        format!(
            "/ Received  keydown event - modifiers: [{}], key: {}",
            held(key),
            key.key
        ),
        format!("| Resolving {}", pressed.chord),
    ];
    let from = match pressed.entries {
        0 => "\\ No keybinding entries.".to_owned(),
        1 => "\\ From 1 keybinding entry,".to_owned(),
        count => format!("\\ From {count} keybinding entries,"),
    };
    let when = |when: &Option<String>| {
        let when = when.as_deref().filter(|text| !text.is_empty());
        when.unwrap_or("no when condition").to_owned()
    };
    if taken && pressed.built_in() {
        lines.push("\\ An open list, a field or the current mode took the key.".into());
        return lines;
    }
    match &pressed.found {
        Found::Nothing => lines.push(from),
        Found::Elsewhere => {
            lines.push(format!("{from} no when clauses matched the context."));
        }
        Found::Removed => lines.push(format!("{from} the user removed the shortcut.")),
        Found::Waiting {
            more,
            when: condition,
            source,
        } => {
            lines.push(format!(
                "{from} awaiting {more} more chord(s), when: {}, source: {source}.",
                when(condition)
            ));
            if pressed.place == 0 {
                lines.push("+ Entering multi-chord mode...".into());
            }
            return lines;
        }
        Found::Command {
            id,
            when: condition,
            source,
        } => {
            lines.push(format!(
                "{from} matched {id}, when: {}, source: {source}.",
                when(condition)
            ));
            if pressed.place > 0 {
                lines.push("+ Leaving multi-chord mode.".into());
            }
            lines.push(format!("+ Invoking command {id}."));
            return lines;
        }
    }
    if pressed.place > 0 {
        lines.push(format!(
            "+ Leaving multi-chord mode: Nothing bound to \"{}\".",
            pressed.chord
        ));
    }
    lines
}

impl Workbench {
    pub(super) fn toggle_key_log(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let log = &mut self.developer.keys;
        log.on = !log.on;
        log.frame = None;
        if log.on {
            self.log("[KeybindingService]: Keyboard shortcuts troubleshooting is on.".into());
            self.choose_output(None, true, w, cx);
        } else {
            self.log("[KeybindingService]: Keyboard shortcuts troubleshooting is off.".into());
        }
        self.watch_keys(w, cx);
        cx.notify();
    }

    pub(super) fn log_key(
        &mut self,
        key: &Keystroke,
        pressed: &Pressed,
        taken: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        for line in lines(key, pressed, taken) {
            self.log(format!("[KeybindingService]: {line}"));
        }
        let area = self.focused_area(w, cx);
        let hide = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(800))
                .await;
            let _ = this.update(cx, |app, cx| {
                app.developer.keys.frame = None;
                cx.notify();
            });
        });
        self.developer.keys.frame = Some((area, hide));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(place: usize, entries: usize, found: Found, taken: bool) -> Vec<String> {
        let key = Keystroke::parse("ctrl-shift-k").unwrap();
        let pressed = Pressed {
            key: "Ctrl+Shift+K".into(),
            chord: "Ctrl+Shift+K".into(),
            place,
            entries,
            found,
        };
        let lines = lines(&key, &pressed, taken);
        assert_eq!(
            lines[0],
            "/ Received  keydown event - modifiers: [ctrl,shift], key: k"
        );
        assert_eq!(lines[1], "| Resolving Ctrl+Shift+K");
        lines[2..].to_vec()
    }

    #[test]
    fn the_log_tells_which_shortcut_wins_and_why() {
        let command = || Found::Command {
            id: "a.b".into(),
            when: Some("editorTextFocus".into()),
            source: "user".into(),
        };
        let matched =
            "\\ From 2 keybinding entries, matched a.b, when: editorTextFocus, source: user.";
        assert_eq!(
            log(0, 2, command(), true),
            [matched, "+ Invoking command a.b."]
        );
        assert_eq!(
            log(1, 2, command(), false)[1],
            "+ Leaving multi-chord mode."
        );
        assert_eq!(
            log(0, 0, Found::Nothing, false),
            ["\\ No keybinding entries."]
        );
        assert_eq!(
            log(1, 3, Found::Elsewhere, false),
            [
                "\\ From 3 keybinding entries, no when clauses matched the context.",
                "+ Leaving multi-chord mode: Nothing bound to \"Ctrl+Shift+K\".",
            ]
        );
    }

    #[test]
    fn a_list_or_a_mode_can_take_the_key_of_a_built_in_command_only() {
        let command = |source: &str| Found::Command {
            id: "a".into(),
            when: None,
            source: source.into(),
        };
        let taken = "\\ An open list, a field or the current mode took the key.";
        assert_eq!(log(0, 1, command("built-in"), true), [taken]);
        assert_eq!(log(0, 1, command("user"), true).len(), 2);
        let waits = Found::Waiting {
            more: 1,
            when: None,
            source: "built-in".into(),
        };
        assert_eq!(
            log(0, 1, waits, false),
            [
                "\\ From 1 keybinding entry, awaiting 1 more chord(s), when: no when condition, source: built-in.",
                "+ Entering multi-chord mode...",
            ]
        );
    }
}
