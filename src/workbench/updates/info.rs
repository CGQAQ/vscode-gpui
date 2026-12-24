//! What a card says about a new version: Markdown, perhaps with a head that
//! describes buttons and features. The forms are the ones of VS Code.
use serde_json::{Value, from_str as parse};

const MOST: usize = 5;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub markdown: String,
    pub title: Option<String>,
    pub badge: Option<String>,
    pub buttons: Vec<Button>,
    pub features: Vec<Feature>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub label: String,
    pub command: String,
    pub args: Vec<Value>,
    /// Others look as if they were the one to press.
    pub secondary: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    /// The name of an icon.
    pub icon: String,
    pub title: String,
    /// Markdown.
    pub about: String,
}

pub fn read(text: &str) -> Info {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    whole(&text)
        .or_else(|| headed(&text))
        .unwrap_or_else(|| Info {
            markdown: text,
            ..Default::default()
        })
}

/// Everything in one object.
fn whole(text: &str) -> Option<Info> {
    let value: Value = parse(text.trim()).ok()?;
    let markdown = value.as_object()?.get("markdown")?.as_str()?;
    Some(built(markdown, &value))
}

/// An object between two lines with dashes, or on one line with them.
fn headed(text: &str) -> Option<Info> {
    let rest = text.strip_prefix("---")?;
    let (head, body) = match rest.trim_start_matches([' ', '\t']).strip_prefix('\n') {
        Some(rest) => {
            let (head, body) = rest.split_once("\n---")?;
            let (end, body) = body.split_once('\n').unwrap_or((body, ""));
            (head, end.trim().is_empty().then_some(body)?)
        }
        None => {
            let line = rest.lines().next()?;
            let end = line.rfind("---")?;
            (&rest[..end], rest[end + 3..].trim_start())
        }
    };
    let value: Value = parse(head.trim()).ok()?;
    value.is_object().then(|| built(body, &value))
}

fn built(markdown: &str, value: &Value) -> Info {
    let text = |value: &Value, key: &str| value[key].as_str().map(str::to_owned);
    let list = |key: &str| value[key].as_array().into_iter().flatten();
    Info {
        markdown: markdown.into(),
        title: text(value, "title"),
        badge: text(value, "badge"),
        buttons: list("buttons")
            .filter_map(|one| {
                Some(Button {
                    label: text(one, "label")?,
                    command: text(one, "commandId")?,
                    args: one["args"].as_array().cloned().unwrap_or_default(),
                    secondary: one["style"] == "secondary",
                })
            })
            .collect(),
        features: list("features")
            .filter_map(|one| {
                let icon = one["icon"].as_str().unwrap_or("$(sparkle)");
                Some(Feature {
                    icon: icon.trim_matches(['$', '(', ')']).into(),
                    title: text(one, "title")?,
                    about: text(one, "description")?,
                })
            })
            .take(MOST)
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_enough() {
        let info = read("\u{feff}**New**\r\n---\r\nmore");
        assert_eq!(info.markdown, "**New**\n---\nmore");
        assert_eq!((info.title, info.buttons.len()), (None, 0));
        // Neither an object without a text nor a broken one is a card.
        for text in ["{\"title\":\"a\"}", "{", "[]", "---\n{\n---\ntext"] {
            assert_eq!(read(text).markdown, text);
        }
    }

    #[test]
    fn a_head_brings_buttons_and_features() {
        let head = r#"{"title":"T","badge":"New","buttons":[{"label":"Go","commandId":"a.b","args":[1],"style":"secondary"},{"label":"No"},{"label":"Run","commandId":"c"}],"features":[{"icon":"$(lightbulb)","title":"One","description":"*a*"},{"title":"Two","description":""},{"title":"Three"}]}"#;
        for text in [
            format!("---\n{head}\n---\nbody"),
            format!("--- {head} --- body"),
            head.replacen('{', "{\"markdown\":\"body\",", 1),
        ] {
            let info = read(&text);
            assert_eq!(info.markdown, "body", "{text}");
            assert_eq!(info.title.as_deref(), Some("T"));
            assert_eq!(info.badge.as_deref(), Some("New"));
            let buttons: Vec<_> = (info.buttons.iter())
                .map(|one| (one.label.as_str(), one.args.len(), one.secondary))
                .collect();
            assert_eq!(buttons, [("Go", 1, true), ("Run", 0, false)]);
            let icons: Vec<_> = info.features.iter().map(|one| &one.icon[..]).collect();
            assert_eq!(icons, ["lightbulb", "sparkle"]);
        }
        let many = format!(
            "{{\"markdown\":\"\",\"features\":[{}]}}",
            ["{\"title\":\"a\",\"description\":\"b\"}"; 9].join(",")
        );
        assert_eq!(read(&many).features.len(), MOST);
    }
}
