//! Icons such as `$(check)` between the words of a Markdown text. They become
//! small pictures in the color of the text.
use super::{file_icons::ProductIcons, icons};
use crate::host::HoverText;
use base64::{Engine, engine::general_purpose::STANDARD};

const SIZE: f32 = 14.;

/// The name of the icon that starts here, and the length of all of it.
fn icon_at(text: &str) -> Option<(&str, usize)> {
    let rest = text.strip_prefix("$(")?;
    let end = rest.find(')')?;
    let name = rest[..end].split('~').next().unwrap_or_default();
    let fits = |c: char| c.is_ascii_alphanumeric() || c == '-';
    (!name.is_empty() && rest[..end].chars().all(|c| fits(c) || c == '~'))
        .then_some((name, end + 3))
}

/// Replaces the icons outside of code with what `picture` makes of their names.
fn replace(text: &str, picture: impl Fn(&str) -> Option<String>) -> String {
    let mut all = String::with_capacity(text.len());
    // How many backticks end the code that began last.
    let mut code = 0;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '`' {
            let ticks = rest.len() - rest.trim_start_matches('`').len();
            let opens = code == 0 && rest[ticks..].contains(&"`".repeat(ticks));
            if opens {
                code = ticks;
            } else if code == ticks {
                code = 0;
            }
            all.push_str(&rest[..ticks]);
            rest = &rest[ticks..];
            continue;
        }
        if code == 0
            && let Some(plain) = rest.strip_prefix("\\$(")
        {
            all.push_str("$(");
            rest = plain;
            continue;
        }
        if code == 0
            && let Some((name, length)) = icon_at(rest)
            && let Some(picture) = picture(name)
        {
            all.push_str(&picture);
            rest = &rest[length..];
            continue;
        }
        all.push(c);
        rest = &rest[c.len_utf8()..];
    }
    all
}

pub(super) fn with_icons(text: &HoverText, themed: &ProductIcons, color: u32) -> String {
    // The host names none if the text may not have any.
    if text.icons.is_empty() {
        return text.value.clone();
    }
    replace(&text.value, |name| {
        let letter = *text.icons.get(name)?;
        let svg = match themed.lookup(name) {
            Some(svg) => svg.to_vec(),
            None => icons::codicon(letter)?,
        };
        let svg = String::from_utf8(svg).ok()?;
        let svg = svg.replacen(
            "<svg",
            &format!("<svg width=\"{SIZE}\" height=\"{SIZE}\" fill=\"#{color:06x}\""),
            1,
        );
        let data = STANDARD.encode(svg);
        Some(format!("![{name}](data:image/svg+xml;base64,{data})"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_stay_text_in_code() {
        let picture = |name: &str| (name != "unknown").then(|| format!("<{name}>"));
        let shown = |text: &str| replace(text, picture);
        assert_eq!(shown("$(check) Done $(sync~spin)"), "<check> Done <sync>");
        assert_eq!(
            shown("[$(git-pull-request) #1](x)"),
            "[<git-pull-request> #1](x)"
        );
        assert_eq!(shown("`$(check)` and $(x)"), "`$(check)` and <x>");
        assert_eq!(
            shown("```\n$(a)\n`$(b)`\n```\n$(c)"),
            "```\n$(a)\n`$(b)`\n```\n<c>"
        );
        // One backtick alone is a letter.
        assert_eq!(shown("it`s $(check)"), "it`s <check>");
        assert_eq!(
            shown("\\$(check) $(unknown) $(a b) $("),
            "$(check) $(unknown) $(a b) $("
        );
    }
}
