//! Rebuild from the original contributions on every settings reload. A removed
//! override must reveal the extension's value, even after multiple edits.
use super::*;
use serde_json::Value;

fn matches_scope(key: &str, id: &str) -> bool {
    let Some(list) = key.strip_prefix('[').and_then(|v| v.strip_suffix(']')) else {
        return false;
    };
    list.split("][").any(|pattern| {
        if pattern == "*" {
            return true;
        }
        let start = pattern.starts_with('*');
        let end = pattern.ends_with('*');
        let part = pattern.trim_matches('*');
        if part.is_empty() || part.contains(['[', ']', '*']) {
            return false;
        }
        match (start, end) {
            (true, true) => id.contains(part),
            (true, false) => id.ends_with(part),
            (false, true) => id.starts_with(part),
            (false, false) => id == current_id(part),
        }
    })
}

fn color(value: &Value) -> Option<String> {
    let raw = value.as_str()?;
    let n = rgba(raw)?;
    Some(if matches!(raw.len(), 4 | 7) {
        format!("#{:06x}", n >> 8)
    } else {
        format!("#{n:08x}")
    })
}

/// A color with a style. What the setting leaves out stays as in the theme.
fn styled(old: Option<&String>, value: &Value) -> Option<String> {
    let (color, font) = old.map_or(("", ""), |old| old.split_once(' ').unwrap_or((old, "")));
    let own_color = self::color(value.get("foreground").unwrap_or(value));
    let own_font = value.get("fontStyle").and_then(Value::as_str);
    if own_color.is_none() && (own_font.is_none() || color.is_empty()) {
        return None;
    }
    let (color, font) = (
        own_color.as_deref().unwrap_or(color),
        own_font.unwrap_or(font),
    );
    Some(format!("{color} {font}").trim_end().to_owned())
}

impl ColorTheme {
    /// Takes `workbench.colorCustomizations` and
    /// `editor.tokenColorCustomizations` as all files have them together.
    /// What is only for some themes comes last.
    pub fn customize(&mut self, colors: &Value, tokens: &Value) {
        for (settings, token) in [(colors, false), (tokens, true)] {
            let Some(map) = settings.as_object() else {
                continue;
            };
            self.apply_overrides(map, token);
            for (scope, values) in map {
                if matches_scope(scope, &self.id)
                    && let Some(values) = values.as_object()
                {
                    self.apply_overrides(values, token);
                }
            }
        }
    }

    fn apply_overrides(&mut self, map: &serde_json::Map<String, Value>, token: bool) {
        if token {
            for (group, roles) in [
                ("comments", &["comment"][..]),
                ("strings", &["string", "string.attribute", "string.regex"]),
                ("numbers", &["number"]),
                (
                    "keywords",
                    &["keyword", "keyword.control", "storage", "storage.modifier"],
                ),
                ("types", &["type", "type.builtin"]),
                ("functions", &["function", "function.builtin"]),
                (
                    "variables",
                    &[
                        "variable",
                        "variable.language",
                        "variable.parameter",
                        "property",
                        "constant",
                    ],
                ),
            ] {
                let Some(value) = map.get(group) else {
                    continue;
                };
                for role in roles {
                    if let Some(style) = styled(self.tokens.get(*role), value) {
                        self.tokens.insert((*role).into(), style);
                    }
                }
            }
        } else {
            for (id, value) in map {
                if id.is_empty()
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                {
                    continue;
                }
                let own = if value == "default" {
                    self.colors.remove(id)
                } else if let Some(c) = color(value) {
                    self.colors.insert(id.to_owned(), c)
                } else {
                    continue;
                };
                self.replaced.entry(id.to_owned()).or_insert(own);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_matching_accepts_lists_and_boundary_wildcards() {
        for pattern in [
            "[Paper]",
            "[*]",
            "[Pa*]",
            "[*per]",
            "[*ape*]",
            "[Default Dark Modern][Paper]",
        ] {
            assert!(matches_scope(pattern, "Paper"), "{pattern}");
        }
        for pattern in [
            "Paper",
            "[]",
            "[P*per]",
            "[Paper cut]",
            "[dark]",
            "[ap*]",
            "[*ape]",
            "[paper]",
        ] {
            assert!(!matches_scope(pattern, "Paper"), "{pattern}");
        }
    }

    #[test]
    fn customizations_combine_scopes_and_can_reset_contributed_values() {
        let mut base = find("Dark Modern").unwrap();
        base.colors
            .insert("panel.background".into(), "#664422".into());
        base.tokens
            .insert("comment".into(), "#010203 italic".into());
        base.tokens.insert("number".into(), "#040506".into());
        let colors = json!({
            "editor.background":"#ccc", "editor.foreground":"#123", "ignored":"url(unsafe)",
            "[Dark Modern]":{"sideBar.background":"#efefef","terminal.ansiBlue":"#135"},
            "sideBar.background":"#ff0000", "panel.background":"default",
            "[*Light*]":{"statusBar.background":"#00f"}
        });
        let tokens = json!({
            "variables":"#111", "functions":{"foreground":"#abc"}, "comments":"#789",
            "numbers":{"fontStyle":"bold"}, "[*Dark*]":{"variables":"#cde"}
        });
        let mut effective = base.clone();
        effective.customize(&colors, &tokens);
        assert_eq!(effective.palette().editor, 0xcccccc);
        assert_eq!(effective.palette().editor_text, 0x112233);
        assert_eq!(effective.palette().sidebar, 0xefefef);
        assert_eq!(effective.colors["terminal.ansiBlue"], "#113355");
        assert!(!effective.colors.contains_key("ignored"));
        assert_eq!(effective.colors["statusBar.background"], "#181818");
        assert!(!effective.colors.contains_key("panel.background"));
        assert_eq!(effective.tokens["property"], "#ccddee");
        assert_eq!(effective.tokens["variable.parameter"], "#ccddee");
        assert_eq!(effective.tokens["function"], "#aabbcc");
        assert_eq!(effective.tokens["comment"], "#778899 italic");
        assert_eq!(effective.tokens["number"], "#040506 bold");
        assert_eq!(base.palette().panel, 0x664422);
        assert_eq!(effective.palette().panel, 0xcccccc);
    }
}
