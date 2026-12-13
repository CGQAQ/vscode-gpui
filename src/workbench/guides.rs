//! Text-only adornments follow the same settings scopes as editor typography.
use super::*;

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

#[derive(PartialEq, Eq, Debug)]
pub(super) struct Ruler {
    pub column: usize,
    pub color: Option<u32>,
}

#[derive(PartialEq, Eq, Debug)]
pub(super) struct Guides {
    pub whitespace: Whitespace,
    pub rulers: Vec<Ruler>,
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
    pub(super) fn guides(&self, path: Option<&Path>, language: &str) -> Guides {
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
        Guides { whitespace, rulers }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_scoped_modes_and_sorted_colored_columns() {
        let mut settings = settings::Settings::default();
        assert_eq!(settings.guides(None, "").whitespace, Whitespace::Selection);
        settings.user = json!({"editor.renderWhitespace":"all","editor.rulers":[
            120, true, -8, "oops", {"column":80, "color":"#94ac"}, {"column":11000,"color":"wrong"}
        ]});
        settings.workspace =
            json!({"[rust]":{"editor.rulers":[],"editor.renderWhitespace":"trailing"}});
        assert_eq!(
            settings.guides(None, "rust"),
            Guides {
                whitespace: Whitespace::Trailing,
                rulers: vec![]
            }
        );
        let general = settings.guides(None, "go");
        assert_eq!(general.whitespace, Whitespace::All);
        assert_eq!(
            general.rulers.iter().map(|r| r.column).collect::<Vec<_>>(),
            [0, 80, 120, 10000]
        );
        assert_eq!(general.rulers[1].color, Some(0x9944aacc));
        assert_eq!(general.rulers[3].color, None);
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
