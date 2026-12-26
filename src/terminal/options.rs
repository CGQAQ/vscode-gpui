//! What the settings say about the keyboard, the mouse, the clipboard and how
//! much a terminal keeps.
use super::{echo, signs::Shows, sticky::Sticky};
use gpui::{App, Modifiers};
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum RightClick {
    Menu,
    CopyPaste,
    Paste,
    SelectWord,
    Nothing,
}

/// When to ask before several lines are pasted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Warning {
    /// The shell would run them at once.
    Auto,
    Always,
    Never,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub(super) copy_on_selection: bool,
    pub(super) right_click: RightClick,
    pub(super) middle_click_pastes: bool,
    pub(super) alt_click_moves: bool,
    pub(super) separators: String,
    pub(super) warning: Warning,
    pub(super) ignore_brackets: bool,
    pub(super) option_is_meta: bool,
    pub(super) option_selects_lines: bool,
    /// Lines above the screen.
    pub(super) history: usize,
    /// Cells from one tab stop to the next.
    pub(super) tab: u16,
    pub(super) shows_size: bool,
    pub(super) signs: Shows,
    pub(super) sticky: Sticky,
    pub(super) file_links: bool,
    /// A link tells how to open it.
    pub(super) link_hints: bool,
    /// Programs can show messages outside of the terminal.
    pub(super) notes: bool,
    pub(super) pictures: bool,
    /// Programs can ask for more about keys.
    pub(super) kitty: bool,
    /// So can the console of Windows.
    pub(super) win32: bool,
    /// How long a new shell has for its first prompt before a command is
    /// typed anyway.
    pub(super) patience: Duration,
    /// Questions of programs, and what to type then.
    pub(super) answers: Vec<(String, String)>,
    /// When somebody sees what they type before the program prints it.
    pub(super) echo: echo::Rules,
    /// Alt opens links instead of Ctrl or Cmd.
    alt_opens: bool,
}

impl Options {
    /// Settings by the last part of their names. An editor that adds cursors
    /// with Ctrl leaves Alt to other things, and so does a terminal.
    pub fn read(get: impl Fn(&str) -> Value, alt: bool) -> Self {
        let on = |key: &str| get(key) == true;
        Self {
            copy_on_selection: on("copyOnSelection"),
            right_click: match get("rightClickBehavior").as_str() {
                Some("default") => RightClick::Menu,
                Some("copyPaste") => RightClick::CopyPaste,
                Some("paste") => RightClick::Paste,
                Some("selectWord") => RightClick::SelectWord,
                Some("nothing") => RightClick::Nothing,
                _ if cfg!(windows) => RightClick::CopyPaste,
                _ if cfg!(target_os = "macos") => RightClick::SelectWord,
                _ => RightClick::Menu,
            },
            middle_click_pastes: get("middleClickBehavior") == "paste",
            alt_click_moves: get("altClickMovesCursor") != false && alt,
            separators: match get("wordSeparators") {
                Value::String(text) => text,
                _ => SEPARATORS.into(),
            },
            // It was true or false once.
            warning: match get("enableMultiLinePasteWarning") {
                Value::Bool(false) => Warning::Never,
                Value::String(text) if text == "never" => Warning::Never,
                Value::String(text) if text == "always" => Warning::Always,
                _ => Warning::Auto,
            },
            ignore_brackets: on("ignoreBracketedPasteMode"),
            option_is_meta: on("macOptionIsMeta"),
            option_selects_lines: cfg!(target_os = "macos") && on("macOptionClickForcesSelection"),
            history: match get("scrollback").as_f64() {
                Some(lines) => lines as usize,
                None => super::HISTORY,
            },
            tab: get("tabStopWidth").as_f64().unwrap_or(8.).clamp(1., 1000.) as u16,
            shows_size: get("resizeDimensionsOverlay.enabled") != false,
            signs: Shows::read(&get),
            sticky: Sticky::read(&get),
            pictures: on("enableImages"),
            kitty: get("enableKittyKeyboardProtocol") != false,
            win32: on("enableWin32InputMode"),
            // It was true or false once.
            file_links: !matches!(get("enableFileLinks"), Value::Bool(false))
                && get("enableFileLinks") != "off",
            link_hints: get("showLinkHover") != false,
            notes: get("enableNotifications") != false,
            patience: patience(
                &get("shellIntegration.timeout"),
                get("shellIntegration.enabled") != false,
            ),
            answers: answers(&get("autoReplies")),
            echo: echo::Rules::read(&get),
            alt_opens: !alt,
        }
    }

    /// The keys that make a click open a link, and their name.
    pub(super) fn link_key(&self, cx: &App) -> (Modifiers, &'static str) {
        match (self.alt_opens, cfg!(target_os = "macos")) {
            (true, true) => (Modifiers::alt(), "option + click"),
            (true, false) => (Modifiers::alt(), "alt + click"),
            (false, true) => (Modifiers::secondary_key(cx), "cmd + click"),
            (false, false) => (Modifiers::secondary_key(cx), "ctrl + click"),
        }
    }
}

/// Less than half a second is as good as nothing, so only 0 is less.
fn patience(setting: &Value, integrated: bool) -> Duration {
    let time = match setting.as_f64() {
        Some(0.) => 0,
        Some(time) if time > 0. => (time as u64).clamp(500, 60_000),
        _ if integrated => 5000,
        _ => 2000,
    };
    Duration::from_millis(time)
}

fn answers(rules: &Value) -> Vec<(String, String)> {
    let rules = rules.as_object().into_iter().flatten();
    let rules = rules.filter_map(|(question, answer)| {
        let answer = answer.as_str().filter(|answer| !answer.is_empty())?;
        (!question.is_empty()).then(|| (question.clone(), answer.to_owned()))
    });
    rules.collect()
}

const SEPARATORS: &str = " ()[]{}',\"`─‘’“”|";

impl Default for Options {
    fn default() -> Self {
        Self::read(|_| Value::Null, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wrong_values_count_as_the_defaults() {
        let read = |value: Value| Options::read(|key| value[key].clone(), true);
        let wrong = json!({ "copyOnSelection": 1, "rightClickBehavior": "menu", "wordSeparators": 5,
            "enableMultiLinePasteWarning": "sometimes", "altClickMovesCursor": null, "scrollback": "all" });
        assert_eq!(read(wrong), Options::default());
        let old = |on: bool| read(json!({ "enableMultiLinePasteWarning": on })).warning;
        assert_eq!(old(true), Warning::Auto);
        assert_eq!(old(false), Warning::Never);
        let set = read(json!({ "rightClickBehavior": "nothing", "middleClickBehavior": "paste" }));
        assert_eq!(set.right_click, RightClick::Nothing);
        assert!(set.middle_click_pastes);
        assert_eq!(read(json!({ "scrollback": -1 })).history, 0);
        assert_eq!(read(json!({ "scrollback": 5000 })).history, 5000);
        for (setting, integrated, time) in [
            (json!(-1), true, 5000),
            (json!(-1), false, 2000),
            (json!("0"), true, 5000),
            (json!(0), true, 0),
            (json!(1), true, 500),
            (json!(9000), false, 9000),
            (json!(90_000), true, 60_000),
        ] {
            let time = Duration::from_millis(time);
            assert_eq!(patience(&setting, integrated), time, "{setting}");
        }
        assert!(!Options::read(|_| Value::Null, false).alt_click_moves);
        assert_eq!(read(json!({ "tabStopWidth": 0 })).tab, 1);
        assert!(!read(json!({ "enableFileLinks": "off" })).file_links);
        assert!(!read(json!({ "enableFileLinks": false })).file_links);
        assert!(read(json!({ "enableFileLinks": "notRemote" })).file_links);
        // Nobody gets pictures without asking.
        let usual = read(json!({}));
        assert!(!usual.pictures && usual.kitty && !usual.win32);
        assert!(read(json!({ "enableWin32InputMode": true })).win32);
        assert!(!read(json!({ "enableKittyKeyboardProtocol": false })).kitty);
        assert_eq!(read(json!({ "tabStopWidth": "4" })).tab, 8);
        let rules =
            json!({ "autoReplies": { "Sure?": "y\r", "Off?": null, "": "y", "Empty?": "" } });
        assert_eq!(read(rules).answers, [("Sure?".into(), "y\r".into())]);
    }
}
