//! Index the effective local tasks without serializing the rest of the user's
//! JSONC. All ranges refer to the original UTF-8 bytes, including any BOM.
use super::*;
use crate::jsonc::{end, member, skip, stripped};
use std::ops::Range;

#[cfg(target_os = "macos")]
const PLATFORM: &str = "osx";
#[cfg(windows)]
const PLATFORM: &str = "windows";
#[cfg(not(any(target_os = "macos", windows)))]
const PLATFORM: &str = "linux";

pub(super) struct Entry {
    at: usize,
    group_owner: usize,
    pub label: String,
    pub kind: String,
    pub group: Option<String>,
    pub default: bool,
    pub hidden: bool,
    pub folder_open: bool,
}

pub(super) struct File<'a> {
    raw: &'a str,
    plain: Vec<u8>,
    config: Option<usize>,
    array: Option<usize>,
    pub entries: Vec<Entry>,
}

type Edit = (Range<usize>, String);

fn field(plain: &[u8], at: usize, key: &str) -> Result<Option<Range<usize>>> {
    Ok(member(&plain[at..], key)?.map(|r| at + r.start..at + r.end))
}

impl<'a> File<'a> {
    pub fn parse(raw: &'a str, workspace: bool) -> Result<Self> {
        let mut plain = stripped(raw)?;
        plain.splice(0..0, std::iter::repeat_n(b' ', raw.len() - plain.len()));
        serde_json::from_slice::<Value>(&plain)?;
        let root = skip(&plain, 0);
        ensure!(plain[root] == b'{', "Expected an object");
        let config = if workspace {
            field(&plain, root, "tasks")?.map(|r| r.start)
        } else {
            Some(root)
        };
        let mut file = Self {
            raw,
            plain,
            config,
            array: None,
            entries: vec![],
        };
        let Some(config) = config else {
            return Ok(file);
        };
        let plain = &file.plain;
        if let Some(r) = field(plain, config, "version")? {
            ensure!(
                serde_json::from_slice::<String>(&plain[r])? == "2.0.0",
                "Expected tasks version 2.0.0"
            );
        }
        let mut options = field(plain, config, "runOptions")?;
        let mut list = field(plain, config, "tasks")?;
        if let Some(platform) = field(plain, config, PLATFORM)? {
            list = field(plain, platform.start, "tasks")?.or(list);
            options = field(plain, platform.start, "runOptions")?.or(options);
        }
        let Some(list) = list else { return Ok(file) };
        ensure!(plain[list.start] == b'[', "Expected a tasks array");
        let defaults = options
            .map(|r| serde_json::from_slice::<Value>(&plain[r]))
            .transpose()?
            .unwrap_or_default();
        file.array = Some(list.start);
        let mut at = skip(plain, list.start + 1);
        while at < list.end - 1 {
            ensure!(
                file.entries.len() < 4096,
                "Too many tasks to configure automatically"
            );
            let stop = end(plain, at)?;
            let task = serde_json::from_slice::<Value>(&plain[at..stop])?;
            let platform = field(plain, at, PLATFORM)?;
            let get = |key: &str| task[PLATFORM].get(key).unwrap_or(&task[key]);
            let kind = get("type").as_str().unwrap_or("shell");
            let label = ["label", "task", "script"]
                .into_iter()
                .filter_map(|key| get(key).as_str())
                .find(|s| !s.is_empty())
                .unwrap_or(kind);
            let group_owner = if let Some(r) = platform
                && field(plain, r.start, "group")?.is_some()
            {
                r.start
            } else {
                at
            };
            let group = get("group");
            field(plain, group_owner, "group")?;
            file.entries.push(Entry {
                at,
                group_owner,
                label: label.to_string(),
                kind: kind.to_string(),
                group: group
                    .as_str()
                    .or_else(|| group["kind"].as_str())
                    .map(str::to_owned),
                default: group["isDefault"] == true,
                hidden: get("hide") == true,
                folder_open: get("runOptions").get("runOn").unwrap_or(&defaults["runOn"])
                    == "folderOpen",
            });
            at = skip(plain, stop);
            if plain[at] == b',' {
                at = skip(plain, at + 1)
            }
        }
        Ok(file)
    }

    pub fn position(&self, index: usize) -> Pos {
        let prefix = self
            .entries
            .get(index)
            .map(|e| &self.raw[..e.at])
            .unwrap_or_default()
            .trim_start_matches('\u{feff}');
        Pos {
            line: prefix.matches('\n').count(),
            character: prefix
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .encode_utf16()
                .count(),
        }
    }

    // Insert before existing trivia so a comment introducing the previous
    // first entry stays attached to it. No changes to existing trailing commas.
    fn insert(&self, at: usize, text: String) -> Edit {
        let next = skip(&self.plain, at + 1);
        let empty = matches!(self.plain[next], b'}' | b']');
        let before = &self.raw[at + 1..next];
        let sep = if before.contains('\n') {
            let nl = if before.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            let pad = before
                .rsplit('\n')
                .next()
                .unwrap_or("")
                .chars()
                .take_while(|c| matches!(c, ' ' | '\t'))
                .collect::<String>();
            format!("{nl}{pad}{}", if empty { "    " } else { "" })
        } else if before.is_empty() {
            String::new()
        } else {
            " ".to_string()
        };
        let comma = if empty { "" } else { "," };
        (at + 1..at + 1, format!("{sep}{text}{comma}"))
    }

    fn set_group(&self, entry: &Entry, kind: &str, on: bool, edits: &mut Vec<Edit>) -> Result<()> {
        let owner = entry.group_owner;
        let value = format!(r#"{{ "kind": "{kind}", "isDefault": {on} }}"#);
        let Some(span) = field(&self.plain, owner, "group")? else {
            edits.push(self.insert(owner, format!(r#""group": {value}"#)));
            return Ok(());
        };
        if self.plain[span.start] == b'"' {
            edits.push((span, value));
            return Ok(());
        }
        let mut missing = vec![];
        for (key, value) in [("kind", json!(kind)), ("isDefault", json!(on))] {
            if let Some(range) = field(&self.plain, span.start, key)? {
                let old: Value = serde_json::from_slice(&self.plain[range.clone()])?;
                ensure!(
                    key != "isDefault" || old.is_boolean(),
                    "Edit conditional defaults manually"
                );
                if value != old {
                    edits.push((range, value.to_string()));
                }
            } else {
                missing.push(format!(r#""{key}": {value}"#));
            }
        }
        if !missing.is_empty() {
            edits.push(self.insert(span.start, missing.join(", ")))
        }
        Ok(())
    }

    // None/None clears the default for the chosen group. Other groups and
    // other configuration files retain their own independent defaults.
    pub fn change(
        &self,
        group: Option<&str>,
        selected: Option<usize>,
        new: Option<Value>,
    ) -> Result<String> {
        let mut edits = vec![];
        if let Some(kind) = group {
            for (i, entry) in self.entries.iter().enumerate() {
                if selected == Some(i) {
                    ensure!(!entry.hidden, "Hidden tasks cannot be defaults");
                    self.set_group(entry, kind, true, &mut edits)?;
                } else if entry.default && entry.group.as_deref() == Some(kind) {
                    self.set_group(entry, kind, false, &mut edits)?;
                }
            }
        }
        if let Some(mut task) = new {
            ensure!(
                self.entries
                    .iter()
                    .all(|entry| entry.label != task["label"]),
                "A task with this label already exists"
            );
            if let Some(kind) = group {
                task["group"] = json!({"kind":kind,"isDefault":true});
            }
            if let Some(array) = self.array {
                edits.push(self.insert(array, task.to_string()));
            } else if let Some(config) = self.config {
                edits.push(self.insert(config, format!(r#""tasks": [{task}]"#)));
            } else {
                let config = json!({"version":"2.0.0","tasks":[task]});
                edits.push(self.insert(skip(&self.plain, 0), format!(r#""tasks": {config}"#)));
            }
        }
        edits.sort_unstable_by_key(|(r, _)| r.start);
        let mut text = self.raw.to_owned();
        for (r, value) in edits.into_iter().rev() {
            text.replace_range(r, &value);
        }
        ensure!(text.len() <= LIMIT, "Tasks configuration exceeds 2 MiB");
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jsonc::jsonc;

    #[test]
    fn preserves_existing_jsonc_and_byte_offsets_when_reassigning_or_clearing_a_default() {
        let raw = concat!(
            "\u{feff}{\r\n\t// 😀 keep all comments\r\n\t\"tasks\": [\r\n",
            r#"        {"label":"old","group":{"kind":"build","isDefault":/*yes*/true,},"args":["}"],},"#,
            "\r\n",
            r#"        {"label":"build","group": {"ki\u006ed": "build", /*note*/ "other":1,},"runOptions":{"runOn":"folderOpen"}},"#,
            "\r\n",
            r#"        {"label":"test","group":{"kind":"test","isDefault":true}},"#,
            "\r\n\t],\r\n}\r\n"
        );
        let file = File::parse(raw, false).unwrap();
        assert_eq!(
            file.position(1),
            Pos {
                line: 4,
                character: 8
            }
        );
        let change = file.change(Some("build"), Some(1), None).unwrap();
        assert_eq!(
            change,
            raw.replace("/*yes*/true", "/*yes*/false")
                .replace(r#""group": {"#, r#""group": {"isDefault": true,"#)
        );
        let updated = File::parse(&change, false).unwrap();
        assert!(
            !updated.entries[0].default && updated.entries[1].default && updated.entries[2].default
        );
        let cleared = updated.change(Some("build"), None, None).unwrap();
        let entries = File::parse(&cleared, false).unwrap().entries;
        assert!(!entries[0].default && !entries[1].default && entries[2].default);
    }

    #[test]
    fn appends_a_workspace_section_or_array_without_rewriting_other_settings() {
        let task = json!({"type":"process","label":"Print \"one\"","command":"a b"});
        for raw in [
            r#"{"folders":[],/* keep */}"#,
            r#"{"folders":[],"tasks":{/* keep */}}"#,
            r#"{"folders":[],"tasks":{"tasks":[/* keep */]}}"#,
        ] {
            let source = File::parse(raw, true).unwrap();
            let text = source
                .change(Some("test"), None, Some(task.clone()))
                .unwrap();
            let data = jsonc(&text).unwrap();
            assert!(text.contains("/* keep */"));
            assert_eq!(data["folders"], json!([]));
            assert_eq!(data["tasks"]["tasks"][0]["command"], "a b");
            let file = File::parse(&text, true).unwrap();
            assert_eq!(file.entries.len(), 1);
            assert!(file.entries[0].default);
            assert!(file.change(None, None, Some(task.clone())).is_err());
        }
    }

    #[test]
    fn effective_platform_tasks_preserve_other_platforms_and_count_utf16_columns() {
        let raw = format!(
            r#"{{"tasks":[{{"label":"☀️"}}],"{PLATFORM}":{{"tasks":[/*😀*/{{"label":"base","group":"test","{PLATFORM}":{{"label":"local","group":"build"}}}}]}}}}"#
        );
        let file = File::parse(&raw, false).unwrap();
        assert_eq!(file.entries[0].label, "local");
        let expected = raw
            .split_once(r#"{"label":"base"#)
            .unwrap()
            .0
            .encode_utf16()
            .count();
        assert_eq!(
            file.position(0),
            Pos {
                line: 0,
                character: expected
            }
        );
        let text = file.change(Some("build"), Some(0), None).unwrap();
        let data = jsonc(&text).unwrap();
        assert_eq!(data["tasks"][0]["label"], "☀️");
        assert_eq!(data[PLATFORM]["tasks"][0]["group"], "test");
        assert_eq!(
            data[PLATFORM]["tasks"][0][PLATFORM]["group"]["isDefault"],
            true
        );
    }

    #[test]
    fn reject_ambiguous_or_unsupported_configurations() {
        for text in [
            r#"{"tasks":[],"tasks":[]}"#,
            r#"{"tasks":42}"#,
            r#"{"tasks":[null]}"#,
            r#"{"tasks":[{"group":"build","group":"test"}]}"#,
            r#"{"version":"0.1.0","tasks":[]}"#,
            "[]",
            "/*",
        ] {
            assert!(File::parse(text, false).is_err(), "{text}");
        }
        for text in [
            r#"{"tasks":[{"hide":true}]}"#,
            r#"{"tasks":[{"group":{"kind":"build","isDefault":"*.rs"}}]}"#,
            r#"{"tasks":[{"group":{"kind":"build","isDefault":false,"isDefault":true}}]}"#,
        ] {
            assert!(
                File::parse(text, false)
                    .unwrap()
                    .change(Some("build"), Some(0), None)
                    .is_err(),
                "{text}"
            );
        }
    }

    #[test]
    fn detected_tasks_must_be_plain_data() {
        let item = json!({"label":"Greeting","definition":{"type":"sample","text":"Hello"},"execution":{"command":"bad"}});
        assert_eq!(
            provider_task(&item).unwrap(),
            json!({"label":"Greeting","type":"sample","text":"Hello"})
        );
        for (key, value) in [
            ("type", json!("shell")),
            ("command", json!("bad")),
            ("args", json!("bad")),
            ("windows", json!({})),
            ("dependsOn", json!("x")),
            ("runOptions", json!({"runOn":"folderOpen"})),
            ("text", json!("${command:bad}")),
        ] {
            let mut changed = item.clone();
            changed["definition"][key] = value;
            assert!(provider_task(&changed).is_none(), "{key}");
        }
    }
}
