//! Developer: Toggle Screencast Mode. Viewers of a recording see the keys and
//! commands in a strip, and a circle around the mouse while a button is down.
use super::*;
use gpui::{Keystroke, Task};
use host::{Preference, PreferenceCollection};
use menus::pressed::{Found, Pressed};

pub(super) const ARROWS: [&str; 4] = ["up", "down", "left", "right"];
const MOVES: [&str; 4] = ["cursorLeft", "cursorRight", "cursorUp", "cursorDown"];

#[derive(Clone, Debug, PartialEq)]
pub enum Chip {
    Title(String),
    Key(String),
}

#[derive(Default)]
pub struct Cast {
    pub on: bool,
    pub chips: Vec<Chip>,
    /// Keys since the strip was last empty.
    count: usize,
    clears: Option<Task<()>>,
    /// Where a mouse button is down, and whether the mouse has moved since.
    pub mouse: Option<([f32; 2], bool)>,
}

#[derive(Clone, Copy)]
struct Options {
    keys: bool,
    keybindings: bool,
    commands: bool,
    groups: bool,
    moves: bool,
}

impl Options {
    fn read(value: &Value) -> Self {
        let on = |name: &str, usual| value[name].as_bool().unwrap_or(usual);
        Self {
            keys: on("showKeys", true),
            keybindings: on("showKeybindings", true),
            commands: on("showCommands", true),
            groups: on("showCommandGroups", false),
            moves: on("showSingleEditorCursorMoves", true),
        }
    }
}

impl Cast {
    /// Whether the strip changed.
    fn press(
        &mut self,
        key: &Keystroke,
        pressed: &Pressed,
        title: Option<&str>,
        options: Options,
    ) -> bool {
        let command = match &pressed.found {
            Found::Command { id, .. } => Some(id.as_str()),
            _ => None,
        };
        if !options.moves && command.is_some_and(|id| MOVES.contains(&id)) {
            return false;
        }
        let alone = ["backspace", "escape"].iter().chain(&ARROWS);
        let held = key.modifiers;
        if held.modified() || self.count > 20 || alone.into_iter().any(|name| *name == key.key) {
            self.chips.clear();
            self.count = 0;
        }
        if let Some(title) = title.filter(|_| options.commands) {
            let short = title.split_once(": ").filter(|_| !options.groups);
            let title = short.map_or(title, |(_, title)| title);
            self.chips.push(Chip::Title(title.to_owned()));
        }
        if options.keys || (options.keybindings && command.is_some()) {
            // A command shows all keys of its chord.
            let label = match command {
                Some(_) => &pressed.chord,
                None => &pressed.key,
            };
            let label = label
                .replace("UpArrow", "↑")
                .replace("DownArrow", "↓")
                .replace("LeftArrow", "←")
                .replace("RightArrow", "→");
            self.chips.push(Chip::Key(label));
        }
        self.count += 1;
        true
    }
}

impl Workbench {
    pub(super) fn cast_number(&self, key: &str) -> f32 {
        let (_, _, _, usual, least, most) = NUMBERS
            .into_iter()
            .find(|row| row.0 == key)
            .expect("a number of screencast mode");
        let value = self.settings.get(&format!("screencastMode.{key}"), "");
        value.as_f64().unwrap_or(usual).clamp(least, most) as f32
    }

    pub(super) fn cast_color(&self) -> u32 {
        let value = self.settings.get("screencastMode.mouseIndicatorColor", "");
        value.as_str().and_then(theme::rgba).unwrap_or(0xff0000ff)
    }

    pub(super) fn toggle_screencast(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let on = !self.developer.cast.on;
        self.developer.cast = Cast {
            on,
            ..Default::default()
        };
        self.watch_keys(w, cx);
        cx.notify();
    }

    pub(super) fn cast_key(&mut self, key: &Keystroke, pressed: &Pressed, cx: &mut Context<Self>) {
        let options = Options::read(self.settings.get("screencastMode.keyboardOptions", ""));
        let title = match &pressed.found {
            Found::Command { id, .. } => self.command_title(id).map(str::to_owned),
            _ => None,
        };
        let cast = &mut self.developer.cast;
        if !cast.press(key, pressed, title.as_deref(), options) {
            return;
        }
        let rest = Duration::from_millis(self.cast_number("keyboardOverlayTimeout") as u64);
        self.developer.cast.clears = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(rest).await;
            let _ = this.update(cx, |app, cx| {
                app.developer.cast.chips.clear();
                app.developer.cast.count = 0;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

type Number = (&'static str, &'static str, &'static str, f64, f64, f64);

const NUMBERS: [Number; 4] = [
    (
        "verticalOffset",
        "Vertical Offset",
        "How far the strip with the keys is above the bottom of the window, in percent of its height.",
        20.,
        0.,
        90.,
    ),
    (
        "fontSize",
        "Font Size",
        "The size of the keys and commands in pixels.",
        56.,
        20.,
        100.,
    ),
    (
        "keyboardOverlayTimeout",
        "Keyboard Overlay Timeout",
        "How long keys and commands are visible, in milliseconds.",
        800.,
        500.,
        5000.,
    ),
    (
        "mouseIndicatorSize",
        "Mouse Indicator Size",
        "The size of the circle around the mouse in pixels.",
        20.,
        20.,
        100.,
    ),
];

const OPTIONS: [(&str, bool, &str); 5] = [
    ("showKeys", true, "Show the keys."),
    (
        "showKeybindings",
        true,
        "Show the keys that run a command, also when other keys are off.",
    ),
    ("showCommands", true, "Show the names of the commands."),
    (
        "showCommandGroups",
        false,
        "Show the groups of the commands before their names.",
    ),
    (
        "showSingleEditorCursorMoves",
        true,
        "Show the arrow keys that move the cursor in an editor.",
    ),
];

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    let row = |key: &str, title: &str, help: &str, kind: &str, default: Value| Preference {
        key: format!("screencastMode.{key}"),
        title: format!("Screencast Mode · {title}"),
        help: help.into(),
        kind: kind.into(),
        scope: "window".into(),
        default,
        ..Default::default()
    };
    let numbers = NUMBERS.map(|(key, title, help, usual, least, most)| Preference {
        minimum: Some(least),
        maximum: Some(most),
        ..row(key, title, help, "integer", json!(usual as u64))
    });
    let fields = OPTIONS.map(|(key, _, help)| Preference {
        key: key.into(),
        help: help.into(),
        kind: "boolean".into(),
        choices: vec![json!(true), json!(false)],
        ..Default::default()
    });
    let usual = OPTIONS.map(|(key, on, _)| (key.to_owned(), json!(on)));
    let options = Preference {
        collection: Some(Box::new(PreferenceCollection {
            fields: fields.into(),
            ..Default::default()
        })),
        ..row(
            "keyboardOptions",
            "Keyboard Options",
            "What the strip shows.",
            "object",
            Value::Object(usual.into_iter().collect()),
        )
    };
    let color = row(
        "mouseIndicatorColor",
        "Mouse Indicator Color",
        "The color of the circle around the mouse, as #RGB, #RGBA, #RRGGBB or #RRGGBBAA.",
        "string",
        json!("#FF0000"),
    );
    numbers.into_iter().chain([options, color])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(
        cast: &mut Cast,
        keys: &'static str,
        id: Option<&str>,
        title: Option<&str>,
        options: Value,
    ) {
        let key = Keystroke::parse(keys).unwrap();
        let label = keys.replace("up", "UpArrow");
        let pressed = Pressed {
            key: label.clone(),
            chord: label,
            place: 0,
            entries: 0,
            found: match id {
                Some(id) => Found::Command {
                    id: id.into(),
                    when: None,
                    source: "built-in".into(),
                },
                None => Found::Nothing,
            },
        };
        cast.press(&key, &pressed, title, Options::read(&options));
    }

    fn shown(cast: &Cast) -> String {
        let text = |chip: &Chip| match chip {
            Chip::Title(text) => format!("<{text}>"),
            Chip::Key(text) => text.clone(),
        };
        cast.chips.iter().map(text).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn letters_collect_and_shortcuts_start_again() {
        let mut cast = Cast::default();
        let none = || Value::Null;
        press(&mut cast, "a", None, None, none());
        press(&mut cast, "b", None, None, none());
        assert_eq!(shown(&cast), "a b");
        press(
            &mut cast,
            "ctrl-b",
            Some("x"),
            Some("View: Toggle Side Bar"),
            none(),
        );
        assert_eq!(shown(&cast), "<Toggle Side Bar> ctrl-b");
        press(&mut cast, "up", Some("cursorUp"), None, none());
        assert_eq!(shown(&cast), "↑");
        for _ in 0..21 {
            press(&mut cast, "a", None, None, none());
        }
        assert_eq!(cast.chips.len(), 1);
    }

    #[test]
    fn options_choose_what_the_strip_shows() {
        let show = |keys, id, title, options| {
            let mut cast = Cast::default();
            press(&mut cast, keys, id, title, options);
            shown(&cast)
        };
        let title = Some("View: Zoom In");
        let quiet = json!({"showKeys": false});
        assert_eq!(show("a", None, None, quiet.clone()), "");
        assert_eq!(show("ctrl-b", Some("x"), title, quiet), "<Zoom In> ctrl-b");
        let groups =
            json!({"showCommandGroups": true, "showKeys": false, "showKeybindings": false});
        assert_eq!(show("ctrl-b", Some("x"), title, groups), "<View: Zoom In>");
        let keys = json!({"showCommands": false});
        assert_eq!(show("ctrl-b", Some("x"), title, keys), "ctrl-b");
        let still = json!({"showSingleEditorCursorMoves": false});
        assert_eq!(show("up", Some("cursorUp"), None, still.clone()), "");
        assert_eq!(show("up", Some("selectPrevSuggestion"), None, still), "↑");
    }

    #[test]
    fn settings_have_their_defaults_within_their_limits() {
        let rows: Vec<_> = preferences().collect();
        assert_eq!(rows.len(), 6);
        for row in &rows {
            if let (Some(least), Some(most)) = (row.minimum, row.maximum) {
                let usual = row.default.as_f64().unwrap();
                assert!(least <= usual && usual <= most, "{}", row.key);
            }
        }
        assert_eq!(rows[4].default["showCommandGroups"], false);
    }
}
