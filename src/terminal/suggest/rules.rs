//! The settings for suggestions.
use serde_json::Value;

/// How the first row is selected when the list opens by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Selection {
    /// Tab inserts it, Enter runs the command as it is.
    #[default]
    Partial,
    Always,
    Never,
}

/// When Enter also runs the command.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Run {
    #[default]
    Never,
    /// Everything was typed.
    Exact,
    /// Everything but the end of a file name was typed.
    ExactStem,
    Always,
}

/// The suggestion of the shell in the list.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Inline {
    Off,
    /// Below a better match.
    Usual,
    #[default]
    Top,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rules {
    pub(super) enabled: bool,
    /// Open while someone types a command or the rest of the line.
    pub(super) commands: bool,
    pub(super) arguments: bool,
    pub(super) on_triggers: bool,
    pub(super) selection: Selection,
    pub(super) run: Run,
    pub(super) inline: Inline,
    /// Up goes to the last command until someone went down.
    pub(super) history: bool,
    pub(super) space: bool,
    pub(super) status: bool,
    /// The list can open by itself in every place.
    all: bool,
}

/// What all windows of a profile remember about the list.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Kept {
    pub details: bool,
    pub size: Option<(f32, f32)>,
}

impl Rules {
    /// Whether how the first row is selected makes a difference.
    pub(super) fn opens(&self) -> bool {
        self.all || self.on_triggers
    }

    /// Settings by the last part of their names.
    pub fn read(get: impl Fn(&str) -> Value) -> Self {
        let quick = get("quickSuggestions");
        let all = quick == true;
        let quick = |part: &str| all || quick[part] == "on";
        Self {
            enabled: get("enabled") != false,
            commands: quick("commands"),
            arguments: quick("arguments"),
            on_triggers: get("suggestOnTriggerCharacters") == true,
            selection: match get("selectionMode").as_str() {
                Some("always") => Selection::Always,
                Some("never") => Selection::Never,
                _ => Selection::Partial,
            },
            run: match get("runOnEnter").as_str() {
                Some("exactMatch") => Run::Exact,
                Some("exactMatchIgnoreExtension") => Run::ExactStem,
                Some("always") => Run::Always,
                _ => Run::Never,
            },
            inline: match get("inlineSuggestion").as_str() {
                Some("off") => Inline::Off,
                Some("alwaysOnTopExceptExactMatch") => Inline::Usual,
                _ => Inline::Top,
            },
            history: get("upArrowNavigatesHistory") != false,
            space: get("insertTrailingSpace") == true,
            status: get("showStatusBar") != false,
            all,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wrong_values_count_as_the_defaults() {
        let read = |value: Value| Rules::read(|key| value[key].clone());
        let usual = read(json!({}));
        assert!(usual.enabled && usual.history && usual.status);
        assert!(!usual.commands && !usual.on_triggers && !usual.space);
        let wrong = json!({ "enabled": "no", "quickSuggestions": 1, "selectionMode": true,
            "runOnEnter": "sometimes", "inlineSuggestion": 5, "showStatusBar": null });
        assert_eq!(read(wrong), usual);
        assert!(read(json!({ "quickSuggestions": true })).arguments);
        let one = read(json!({ "quickSuggestions": { "commands": "on", "arguments": "off" } }));
        assert!(one.commands && !one.arguments);
    }
}
