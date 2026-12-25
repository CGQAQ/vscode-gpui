//! How comparisons look and what counts as a change: VS Code's `diffEditor.*` settings.
use super::{Layout, Rules};
use crate::{
    host::Preference,
    workbench::{fonts, scrolling::Space, settings::Settings, typography::Metrics},
};
use serde_json::{Value, json};
use std::path::Path;

pub(in crate::workbench) const SIDE_BY_SIDE: &str = "diffEditor.renderSideBySide";
pub(in crate::workbench) const AUTOMATIC: &str = "diffEditor.useInlineViewWhenSpaceIsLimited";
pub(in crate::workbench) const IGNORE_WHITESPACE: &str = "diffEditor.ignoreTrimWhitespace";
pub(in crate::workbench) const HIDE_UNCHANGED: &str = "diffEditor.hideUnchangedRegions.enabled";
pub(in crate::workbench) const MOVES: &str = "diffEditor.experimental.showMoves";
pub(in crate::workbench) const SYNC: &str = "multiDiffEditor.syncSplitView";
pub(in crate::workbench) const TIME: &str = "diffEditor.maxComputationTime";
const BREAKPOINT: &str = "diffEditor.renderSideBySideInlineBreakpoint";
const CONTEXT: &str = "diffEditor.hideUnchangedRegions.contextLineCount";
const MINIMUM: &str = "diffEditor.hideUnchangedRegions.minimumLineCount";
const REVEAL: &str = "diffEditor.hideUnchangedRegions.revealLineCount";
const WRAP: &str = "diffEditor.wordWrap";
const INDICATORS: &str = "diffEditor.renderIndicators";
const REVERT_ICON: &str = "diffEditor.renderMarginRevertIcon";
const GUTTER_MENU: &str = "diffEditor.renderGutterMenu";
const HIDE_ORIGINAL: &str = "diffEditor.hideOriginalLineNumbers";
const ALGORITHM: &str = "diffEditor.diffAlgorithm";
const SIZE: &str = "diffEditor.maxFileSize";
const EMPTY: &str = "diffEditor.experimental.showEmptyDecorations";
const INLINE: &str = "diffEditor.experimental.useTrueInlineView";
const LENSES: &str = "diffEditor.codeLens";

/// The size of letters that everything beside them was made for.
pub(super) const USUAL: f32 = 13.;
pub(super) const TAB: usize = 4;

/// Unchanged lines that are left out, and how many stay around changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Hide {
    pub context: usize,
    pub minimum: usize,
    pub reveal: usize,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::workbench) struct Options {
    /// The size of the letters, and how high a line is.
    pub size: f32,
    pub tall: f32,
    /// The columns between the stops of tabs.
    pub tab: usize,
    pub side_by_side: bool,
    pub automatic: bool,
    pub breakpoint: f32,
    pub indicators: bool,
    pub hide_original_numbers: bool,
    pub revert_icon: bool,
    pub gutter_menu: bool,
    pub wrap: bool,
    pub empty_marks: bool,
    pub lenses: bool,
    pub(super) hide: Option<Hide>,
    pub reveal: usize,
    /// The space around the text and its scroll bars, in a tab.
    pub(super) space: Option<Space>,
    pub rules: Rules,
}

impl Hide {
    fn new(settings: &Settings, path: Option<&Path>, language: &str) -> Self {
        let count = |key, usual| {
            let value = settings.at(path, key, language).as_f64();
            value.unwrap_or(usual).max(0.) as usize
        };
        Self {
            context: count(CONTEXT, 3.),
            minimum: count(MINIMUM, 3.),
            reveal: count(REVEAL, 20.),
        }
    }
}

impl Options {
    /// Comparisons inside other views do not follow the settings.
    pub const FIXED: Self = Self {
        size: USUAL,
        tall: 20.,
        tab: TAB,
        side_by_side: true,
        automatic: true,
        breakpoint: 619.,
        indicators: true,
        hide_original_numbers: false,
        revert_icon: false,
        gutter_menu: false,
        wrap: false,
        empty_marks: false,
        lenses: false,
        hide: None,
        reveal: 20,
        space: None,
        rules: Rules::EXACT,
    };

    /// `wrap` is what the other text editors do.
    pub fn new(settings: &Settings, path: Option<&Path>, language: &str, wrap: bool) -> Self {
        let get = |key| settings.at(path, key, language);
        let on = |key, usual: bool| get(key).as_bool().unwrap_or(usual);
        let number = |key, usual: f64| get(key).as_f64().unwrap_or(usual).max(0.);
        let count = |key, usual: f64| number(key, usual) as usize;
        let reveal = count(REVEAL, 20.);
        let Metrics { font, height } = settings.metrics(path, language, 0);
        Self {
            size: font,
            tall: height,
            tab: TAB,
            side_by_side: on(SIDE_BY_SIDE, true),
            automatic: on(AUTOMATIC, true),
            breakpoint: number(BREAKPOINT, 900.) as f32,
            indicators: on(INDICATORS, true),
            hide_original_numbers: on(HIDE_ORIGINAL, false),
            revert_icon: on(REVERT_ICON, true),
            gutter_menu: on(GUTTER_MENU, true),
            wrap: match get(WRAP).as_str() {
                Some("on") => true,
                Some("off") => false,
                _ => wrap,
            },
            empty_marks: on(EMPTY, true),
            lenses: on(LENSES, false),
            hide: on(HIDE_UNCHANGED, false).then(|| Hide::new(settings, path, language)),
            reveal,
            space: Some(settings.space(path, language)),
            rules: Rules {
                lines: false,
                // "smart" is an older name.
                advanced: !matches!(get(ALGORITHM).as_str(), Some("legacy" | "smart")),
                ignore_trim_whitespace: on(IGNORE_WHITESPACE, true),
                time: number(TIME, 5000.) as u64,
                size: (number(SIZE, 50.) * 1024. * 1024.) as u64,
                moves: on(MOVES, false),
                inline: on(INLINE, false),
            },
        }
    }

    /// With letters as large and tabs as wide as in an editor of this file.
    pub(in crate::workbench) fn sized(self, metrics: Metrics, tab: usize) -> Self {
        Self {
            size: metrics.font,
            tall: metrics.height,
            tab,
            ..self
        }
    }

    /// For one of many comparisons in a tab. Only the lines around changes are
    /// shown, and one column has one kind of line numbers.
    pub(super) fn compact(self, settings: &Settings, path: Option<&Path>, language: &str) -> Self {
        let numbers = settings.at(path, HIDE_ORIGINAL, language).as_bool();
        Self {
            hide: Some(Hide::new(settings, path, language)),
            hide_original_numbers: numbers.unwrap_or(true),
            space: self.space.map(Space::listed),
            ..self
        }
    }

    pub fn collapses(&self) -> bool {
        self.hide.is_some()
    }

    /// Whether there are buttons beside the changes that take them back.
    pub(super) fn reverts(&self, layout: Layout) -> bool {
        self.gutter_menu || (self.revert_icon && layout == Layout::Split)
    }

    pub fn split(&self, width: f32) -> bool {
        self.side_by_side && !(self.automatic && width <= self.breakpoint)
    }
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    let most = f64::from(i32::MAX);
    let numbers = fonts::typed(vec![
        (
            BREAKPOINT,
            "Diff Editor · Render Side By Side Inline Breakpoint",
            "A comparison that is not wider than this number of pixels has one column.",
            json!(900),
            Some((0., most)),
        ),
        (
            CONTEXT,
            "Diff Editor · Hide Unchanged Regions: Context Line Count",
            "Unchanged lines that stay before and after a change when the others are hidden.",
            json!(3),
            Some((1., most)),
        ),
        (
            MINIMUM,
            "Diff Editor · Hide Unchanged Regions: Minimum Line Count",
            "Fewer unchanged lines than this are not hidden.",
            json!(3),
            Some((1., most)),
        ),
        (
            REVEAL,
            "Diff Editor · Hide Unchanged Regions: Reveal Line Count",
            "Hidden lines that one click shows.",
            json!(20),
            Some((1., most)),
        ),
        (
            TIME,
            "Diff Editor · Max Computation Time",
            "Milliseconds for finding the changes. After that the comparison is less exact. With 0 there is no limit.",
            json!(5000),
            Some((0., most)),
        ),
        (
            SIZE,
            "Diff Editor · Max File Size",
            "Changes in files with more megabytes are not looked for. With 0 there is no limit.",
            json!(50),
            Some((0., most)),
        ),
    ]);
    let choice = |key: &str, title: &str, help: &str, values: Vec<Value>| Preference {
        key: key.into(),
        title: title.into(),
        help: help.into(),
        default: values[0].clone(),
        kind: "native".into(),
        choices: values,
        ..Default::default()
    };
    let toggle = |key: &str, title: &str, help: &str, usual: bool| {
        choice(key, title, help, vec![json!(usual), json!(!usual)])
    };
    let choices = [
        toggle(
            SIDE_BY_SIDE,
            "Diff Editor · Render Side By Side",
            "Show the original and the modified text beside each other. If off, removed lines are above the added ones in one column.",
            true,
        ),
        toggle(
            AUTOMATIC,
            "Diff Editor · Use Inline View When Space Is Limited",
            "Show one column in narrow comparisons.",
            true,
        ),
        toggle(
            IGNORE_WHITESPACE,
            "Diff Editor · Ignore Trim Whitespace",
            "Whitespace at the start and end of lines is not a change.",
            true,
        ),
        toggle(
            HIDE_UNCHANGED,
            "Diff Editor · Hide Unchanged Regions: Enabled",
            "Leave out lines that are far from changes.",
            false,
        ),
        choice(
            WRAP,
            "Diff Editor · Word Wrap",
            "Wrap long lines in comparisons, or do what the other editors do.",
            vec![json!("inherit"), json!("on"), json!("off")],
        ),
        toggle(
            INDICATORS,
            "Diff Editor · Render Indicators",
            "Show + and − beside added and removed lines.",
            true,
        ),
        choice(
            HIDE_ORIGINAL,
            "Diff Editor · Hide Original Line Numbers",
            "Leave out the line numbers of the original file in comparisons with one column.",
            vec![Value::Null, json!(true), json!(false)],
        ),
        toggle(
            GUTTER_MENU,
            "Diff Editor · Render Gutter Menu",
            "Show a button beside each change that takes it back.",
            true,
        ),
        toggle(
            REVERT_ICON,
            "Diff Editor · Render Margin Revert Icon",
            "Without the gutter menu, show arrows that take changes back in comparisons with two columns.",
            true,
        ),
        choice(
            ALGORITHM,
            "Diff Editor · Diff Algorithm",
            "The advanced comparison marks whole words and keeps related lines together. The legacy one finds the fewest changed lines.",
            ["advanced", "legacy", "advanced-external", "advanced-wasm"]
                .map(Value::from)
                .into(),
        ),
        toggle(
            MOVES,
            "Diff Editor · Experimental: Show Moves",
            "Say where moved code came from and where it went in comparisons with two columns.",
            false,
        ),
        toggle(
            EMPTY,
            "Diff Editor · Experimental: Show Empty Decorations",
            "Mark the place where the other side has more characters.",
            true,
        ),
        toggle(
            INLINE,
            "Diff Editor · Experimental: Use True Inline View",
            "In comparisons with one column, show changed words in one line, with the old ones struck through.",
            false,
        ),
        toggle(
            LENSES,
            "Diff Editor · Code Lens",
            "Show code lenses in comparisons.",
            false,
        ),
    ];
    choices.into_iter().chain(numbers).map(|row| Preference {
        scope: "language-overridable".into(),
        ..row
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_follow_the_language_and_stay_in_their_limits() {
        let mut settings = Settings::default();
        let options = Options::new(&settings, None, "", false);
        assert_eq!(options.breakpoint, 900.);
        assert_eq!(options.rules.time, 5000);
        assert_eq!(options.rules.size, 50 * 1024 * 1024);
        assert!(options.rules.advanced && options.rules.ignore_trim_whitespace);
        assert!(!options.rules.moves && options.hide.is_none() && !options.wrap);
        assert!(options.indicators && options.empty_marks && !options.hide_original_numbers);
        assert!(!options.lenses && !options.rules.inline);
        assert!(Options::new(&settings, None, "", true).wrap);
        settings.user = json!({
            "diffEditor.hideUnchangedRegions.enabled": true,
            "diffEditor.hideUnchangedRegions.contextLineCount": -4,
            "diffEditor.maxComputationTime": -1, "diffEditor.maxFileSize": 0.5,
            "diffEditor.diffAlgorithm": "legacy", "diffEditor.wordWrap": "off",
            "diffEditor.hideOriginalLineNumbers": null,
            "[markdown]": {"diffEditor.wordWrap": "on", "diffEditor.ignoreTrimWhitespace": false}
        });
        let options = Options::new(&settings, None, "", true);
        assert_eq!(options.hide.unwrap().context, 0);
        assert_eq!(options.hide.unwrap().minimum, 3);
        assert_eq!((options.rules.time, options.rules.size), (0, 512 * 1024));
        assert!(!options.rules.advanced && !options.wrap);
        let markdown = Options::new(&settings, None, "markdown", false);
        assert!(markdown.wrap && !markdown.rules.ignore_trim_whitespace);
    }

    #[test]
    fn one_column_is_chosen_or_comes_with_a_narrow_editor() {
        let mut options = Options::new(&Settings::default(), None, "", false);
        assert!(options.split(901.) && !options.split(900.));
        options.automatic = false;
        assert!(options.split(200.));
        options.side_by_side = false;
        assert!(!options.split(2000.));
    }
}
