//! Text-only adornments follow the same settings scopes as editor typography.
use super::*;
use document::indentation::Indent;

const KEY: &str = "editor.renderWhitespace";
const OPTIONS: [&str; 5] = ["none", "boundary", "selection", "trailing", "all"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Whitespace {
    None,
    Boundary,
    Selection,
    Trailing,
    All,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Ruler {
    pub column: usize,
    pub color: Option<u32>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Guides {
    pub whitespace: Whitespace,
    pub rulers: Vec<Ruler>,
    pub indentation: Option<Indentation>,
    pub brackets: Option<BracketGuides>,
    /// Marks after rows that go on in the next one.
    pub wraps: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Indentation {
    pub tab_size: usize,
    pub step: usize,
    pub highlight: bool,
    /// Next to lines between brackets, too.
    pub always: bool,
    pub off_side: bool,
}

/// Pairs of brackets that have a line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Which {
    None,
    /// The one around the cursor.
    Active,
    All,
}

impl Which {
    fn read(value: &Value, usual: Self) -> Self {
        match value {
            Value::Bool(true) => Self::All,
            Value::Bool(false) => Self::None,
            Value::String(value) if value == "active" => Self::Active,
            _ => usual,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct BracketGuides {
    pub pairs: Which,
    /// Also from side to side, up to the bracket.
    pub across: Which,
    pub highlight: bool,
    pub tab_size: usize,
}

fn command_value(id: &str, current: &Value) -> Option<&'static str> {
    if id == "editor.action.toggleRenderWhitespace" {
        return Some(if current == "none" { "all" } else { "none" });
    }
    let mode = id.strip_prefix("editor.action.renderWhitespace.")?;
    OPTIONS.into_iter().find(|s| *s == mode)
}

impl Workbench {
    pub(super) fn set_whitespace(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let mode = command_value(id, self.settings.get(KEY, ""))
            .ok_or_else(|| anyhow::anyhow!("Unknown whitespace command."))?;
        // Follow the current general setting's scope. More specific language
        // and folder overrides continue to apply in their own editors.
        self.write_preference(
            self.settings.workspace.get(KEY).is_some(),
            KEY,
            json!(mode),
            cx,
        )
    }
}

impl settings::Settings {
    pub(super) fn bracket_guides(
        &self,
        path: Option<&Path>,
        language: &str,
        tab_size: usize,
    ) -> Option<BracketGuides> {
        let at = |key| self.at(path, key, language);
        let pairs = Which::read(at("editor.guides.bracketPairs"), Which::None);
        (pairs != Which::None).then(|| BracketGuides {
            pairs,
            across: Which::read(at("editor.guides.bracketPairsHorizontal"), Which::Active),
            highlight: at("editor.guides.highlightActiveBracketPair") != false,
            tab_size,
        })
    }

    pub(super) fn guides(
        &self,
        path: Option<&Path>,
        language: &str,
        local: Option<Indent>,
    ) -> Guides {
        let whitespace = match self.at(path, KEY, language).as_str() {
            Some("none") => Whitespace::None,
            Some("boundary") => Whitespace::Boundary,
            Some("trailing") => Whitespace::Trailing,
            Some("all") => Whitespace::All,
            _ => Whitespace::Selection,
        };
        let mut rulers: Vec<_> = self
            .at(path, "editor.rulers", language)
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|value| {
                let column = value
                    .get("column")
                    .unwrap_or(value)
                    .as_f64()?
                    .clamp(0., 10_000.) as usize;
                let color = value
                    .get("color")
                    .and_then(Value::as_str)
                    .and_then(theme::rgba);
                Some(Ruler { column, color })
            })
            .collect();
        rulers.sort_by_key(|r| r.column);
        let style = local.unwrap_or_else(|| self.indentation(path, language).style);
        // Local tabs use the document's live input options. Virtual editors
        // display tabs at the configured tab stops.
        let tab_size = local.map_or(style.tab_size, |i| i.editor().tab_size);
        let highlight = self.at(path, "editor.guides.highlightActiveIndentation", language);
        let indentation =
            (self.at(path, "editor.guides.indentation", language) != false).then(|| Indentation {
                tab_size,
                step: style.step(),
                highlight: highlight != false,
                always: highlight == "always",
                off_side: false,
            });
        Guides {
            whitespace,
            rulers,
            indentation,
            brackets: self.bracket_guides(path, language, tab_size),
            wraps: self.at(path, "editor.wordWrapIndicator", language) == true,
        }
    }
}

impl Workbench {
    pub(super) fn guides(
        &self,
        path: Option<&Path>,
        language: &str,
        local: Option<Indent>,
    ) -> Guides {
        let mut guides = self.settings.guides(path, language, local);
        if let Some(style) = &mut guides.indentation {
            style.off_side = self.language_rules.folding(language).off_side;
        }
        guides
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_scoped_modes_and_sorted_colored_columns() {
        let mut settings = settings::Settings::default();
        assert_eq!(
            settings.guides(None, "", None).whitespace,
            Whitespace::Selection
        );
        settings.user = json!({"editor.renderWhitespace":"all","editor.rulers":[
            120, true, -8, "oops", {"column":80, "color":"#94ac"}, {"column":11000,"color":"wrong"}
        ]});
        settings.workspace = json!({"[rust]":{"editor.rulers":[],"editor.renderWhitespace":"trailing","editor.guides.indentation":false}});
        assert_eq!(
            settings.guides(None, "rust", None),
            Guides {
                whitespace: Whitespace::Trailing,
                rulers: vec![],
                indentation: None,
                brackets: None,
                wraps: false,
            }
        );
        let general = settings.guides(None, "go", None);
        assert_eq!(general.whitespace, Whitespace::All);
        assert_eq!(
            general.rulers.iter().map(|r| r.column).collect::<Vec<_>>(),
            [0, 80, 120, 10000]
        );
        assert_eq!(general.rulers[1].color, Some(0x9944aacc));
        assert_eq!(general.rulers[3].color, None);
    }

    #[test]
    fn lines_between_brackets_are_off_until_asked_for() {
        let mut settings = settings::Settings::default();
        assert_eq!(settings.bracket_guides(None, "rust", 4), None);
        settings.user = json!({"editor.guides.bracketPairs":"active"});
        let guides = settings.bracket_guides(None, "rust", 4).unwrap();
        assert_eq!(
            (guides.pairs, guides.across),
            (Which::Active, Which::Active)
        );
        assert!(guides.highlight);
        settings.workspace = json!({
            "editor.guides.bracketPairs":true,
            "editor.guides.bracketPairsHorizontal":false,
            "editor.guides.highlightActiveBracketPair":false,
        });
        let guides = settings.bracket_guides(None, "rust", 4).unwrap();
        assert_eq!((guides.pairs, guides.across), (Which::All, Which::None));
        assert!(!guides.highlight);
    }

    #[test]
    fn resolves_live_indent_widths_and_language_specific_highlighting() {
        let mut settings = settings::Settings::default();
        let local = Indent {
            tab_size: 8,
            indent_size: Some(2),
            insert_spaces: false,
        };
        let indent = settings
            .guides(None, "python", Some(local))
            .indentation
            .unwrap();
        assert_eq!(
            indent,
            Indentation {
                tab_size: 8,
                step: 2,
                highlight: true,
                always: false,
                off_side: false
            }
        );
        settings.workspace = json!({
            "editor.guides.highlightActiveIndentation":false,
            "[rust]":{"editor.guides.highlightActiveIndentation":"always"},
            "editor.tabSize": 6, "editor.indentSize": 3,
        });
        let virtual_doc = settings.guides(None, "go", None).indentation.unwrap();
        assert_eq!(
            virtual_doc,
            Indentation {
                tab_size: 6,
                step: 3,
                highlight: false,
                always: false,
                off_side: false
            }
        );
        let spaces = Indent {
            insert_spaces: true,
            ..local
        };
        let rust = settings
            .guides(None, "rust", Some(spaces))
            .indentation
            .unwrap();
        assert!(rust.highlight && rust.always);
        assert_eq!((rust.tab_size, rust.step), (2, 2));
    }

    #[test]
    fn toggles_and_explicit_modes_match_the_command_ids() {
        for mode in OPTIONS {
            assert_eq!(
                command_value(
                    &format!("editor.action.renderWhitespace.{mode}"),
                    &Value::Null
                ),
                Some(mode)
            );
            assert_eq!(
                command_value("editor.action.toggleRenderWhitespace", &json!(mode)),
                Some(if mode == "none" { "all" } else { "none" })
            );
        }
        assert_eq!(
            command_value("editor.action.renderWhitespace.invalid", &Value::Null),
            None
        );
    }
}
