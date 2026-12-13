//! VS Code tool ranges are UTF-16 offsets within ChatRequest.prompt. Parse only
//! the body of an explicit participant message, after removing @name and /command.
use super::*;

const LIMIT: usize = 16;

#[derive(Debug, serde::Serialize)]
pub(super) struct Reference {
    #[serde(flatten)]
    tool: Tool,
    #[serde(skip_serializing_if = "Option::is_none")]
    range: Option<[usize; 2]>,
}

fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

pub(super) fn references(
    body: &str,
    tools: &[Tool],
    picked: &[Tool],
) -> Result<Vec<Reference>, String> {
    if picked.iter().any(|tool| !tools.contains(tool)) {
        return Err("An attached tool is no longer available. Remove it before sending.".into());
    }
    let mut refs = Vec::new();
    let mut start = 0;
    for token in body.split_inclusive(char::is_whitespace) {
        if let Some(rest) = token.strip_prefix('#') {
            let name = rest.split(|c| !name_char(c)).next().unwrap_or_default();
            let mut matches = tools.iter().filter(|t| t.name == name);
            if let Some(tool) = matches.next() {
                if matches.next().is_some() {
                    return Err(format!(
                        "Several tools use #{name}. Remove the mention and choose a tool from Add Context."
                    ));
                }
                // Reference names are ASCII, the preceding text need not be.
                refs.push(Reference {
                    tool: tool.clone(),
                    range: Some([start, start + 1 + name.len()]),
                });
                if refs.len() > LIMIT {
                    break;
                }
            }
        }
        start += token.encode_utf16().count();
    }
    for tool in picked {
        if !refs.iter().any(|r| &r.tool == tool) {
            refs.push(Reference {
                tool: tool.clone(),
                range: None,
            });
        }
    }
    if refs.len() > LIMIT {
        return Err(format!("Use at most {LIMIT} tool references per message."));
    }
    Ok(refs)
}

pub(super) fn distinct(refs: Vec<Reference>) -> Vec<Tool> {
    let mut tools = vec![];
    for reference in refs {
        if !tools.contains(&reference.tool) {
            tools.push(reference.tool);
        }
    }
    tools
}

pub(super) fn completions(tools: &[Tool], input: &str) -> Vec<Suggestion> {
    let Some((prefix, suffix)) = input.rsplit_once('#') else {
        return vec![];
    };
    if !prefix.ends_with(char::is_whitespace) || !suffix.chars().all(name_char) {
        return vec![];
    }
    let query = suffix.to_ascii_lowercase();
    tools
        .iter()
        .filter(|t| t.name.to_ascii_lowercase().starts_with(&query))
        .filter(|t| {
            !tools
                .iter()
                .any(|other| other.name == t.name && other.id != t.id)
        })
        .map(|t| Suggestion {
            label: format!("#{} · {}", t.name, t.display_name),
            detail: format!("{} · {}", t.extension_id, t.id),
            value: format!("{prefix}#{} ", t.name),
        })
        .collect()
}

impl Chat {
    pub(in crate::workbench) fn tools_changed(&mut self, tools: Vec<Tool>, cx: &gpui::App) {
        self.tools = tools;
        match self.menu {
            Some(Menu::Suggestions) => self.suggest(false, cx),
            Some(Menu::Tools | Menu::Context) => self.menu = None,
            _ => {}
        }
    }
}

impl Workbench {
    pub(super) fn pick_tool(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tool) = self.chat.tools.get(index) else {
            return;
        };
        let picked = &mut self.chat.current.tools;
        if picked.contains(tool) {
            return;
        }
        if picked.len() >= LIMIT {
            self.message("warn", "Attach at most 16 tools per message.", cx);
        } else {
            picked.push(tool.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(id: &str) -> Tool {
        Tool {
            id: id.into(),
            name: "find-it".into(),
            display_name: "Find it".into(),
            extension_id: "sample.tools".into(),
        }
    }

    #[test]
    fn tool_ranges_count_utf16_and_preserve_repeated_mentions() {
        let tools = [sample("find")];
        let list = references(
            "🔴 #find-it, \n#find-it! inline#find-it #find-it-extra",
            &tools,
            &tools,
        )
        .unwrap();
        assert_eq!(
            json!(list),
            json!([
                {"id":"find","extensionId":"sample.tools","range":[3,11]},
                {"id":"find","extensionId":"sample.tools","range":[14,22]},
            ])
        );
        assert_eq!(distinct(list), tools);
        let list = references("plain #unknown", &tools, &tools).unwrap();
        assert_eq!(
            json!(list),
            json!([{"id":"find","extensionId":"sample.tools"}])
        );
        assert!(references(&"#find-it ".repeat(17), &tools, &[]).is_err());
    }

    #[test]
    fn ambiguous_or_stale_tools_require_a_fresh_explicit_choice() {
        let tools = [sample("one"), sample("two")];
        assert_eq!(
            completions(&tools[..1], "@stats /count 👋 #F")[0].value,
            "@stats /count 👋 #find-it "
        );
        assert!(completions(&tools[..1], "@stats x#").is_empty());
        assert!(completions(&tools, "@stats #").is_empty());
        assert!(references("#find-it", &tools, &[]).is_err());
        assert!(references("hello", &tools[1..], &tools[..1]).is_err());
        assert_eq!(
            references("hello", &tools, &tools[..1]).unwrap()[0].tool.id,
            "one"
        );
    }
}
