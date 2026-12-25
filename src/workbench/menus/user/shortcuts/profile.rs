//! Edits of the profile array, laid out as in VS Code. Unknown rules, comments
//! and extension arguments must not be normalized or silently dropped.
use super::*;
use crate::jsonc::{edit::Step, jsonc, stripped};
use settings::write;
use std::fs;

const LIMIT: usize = 2 * 1024 * 1024;
const EMPTY: &str = "// Place your key bindings in this file to override the defaults\n[\n]";

/// The array while it changes, as text and as values.
struct Draft {
    text: String,
    entries: Vec<Value>,
}

impl Draft {
    /// Changes a rule or a part of it. Without a value it goes away.
    fn set(&mut self, at: usize, part: Option<&str>, value: Option<Value>) -> Result<()> {
        let path = [Some(Step::At(at)), part.map(Step::Key)];
        let path: Vec<_> = path.into_iter().flatten().collect();
        let old = self.entries.get(at);
        let old = part.map_or(old, |name| old?.get(name)).cloned();
        self.text = write(&self.text, &path, old.as_ref(), value.as_ref())?;
        match (part, value) {
            (Some(name), Some(value)) => self.entries[at][name] = value,
            (Some(name), None) => {
                let rule = self.entries[at].as_object_mut();
                rule.context("Expected a shortcut")?.shift_remove(name);
            }
            (None, Some(value)) => self.entries.push(value),
            (None, None) => {
                self.entries.remove(at);
            }
        }
        Ok(())
    }

    fn add(&mut self, value: Value) -> Result<()> {
        match self.entries.contains(&value) {
            true => Ok(()),
            false => self.set(self.entries.len(), None, Some(value)),
        }
    }
}

pub(super) struct Profile {
    pub path: PathBuf,
    pub entries: Vec<Value>,
    saved: document::FileContents,
    new_file: bool,
    text: String,
}

impl Profile {
    pub(super) fn read(path: PathBuf) -> Result<Self> {
        ensure!(!path.is_symlink(), "Cannot edit a linked keybindings.json");
        let new_file = !path.try_exists()?;
        let raw = if new_file {
            String::new()
        } else {
            let meta = fs::metadata(&path)?;
            ensure!(
                meta.is_file() && meta.len() <= LIMIT as u64,
                "Expected a regular file under 2 MiB"
            );
            fs::read_to_string(&path)?
        };
        let saved = document::FileContents::from_disk(raw, document::Encoding::Utf8, None);
        let raw = saved.original.trim_start_matches('\u{feff}');
        ensure!(
            saved.original.len() - raw.len() <= 3,
            "Invalid byte order mark"
        );
        let plain = stripped(raw)?;
        let (text, entries) = if raw.is_empty() {
            (EMPTY.to_owned(), vec![])
        } else if plain.trim_ascii().is_empty() {
            (format!("{raw}\n[]"), vec![])
        } else {
            let entries = serde_json::from_slice(&plain);
            let entries = entries.context("Expected an array in keybindings.json")?;
            (raw.to_owned(), entries)
        };
        Ok(Self {
            path,
            entries,
            saved,
            new_file,
            text,
        })
    }

    pub(super) fn for_command(&self, id: &str) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                let cmd = v.get("command")?.as_str()?;
                (canonical(cmd.strip_prefix('-').unwrap_or(cmd)) == canonical(id)).then_some(i)
            })
            .collect()
    }

    fn edited(&self, row: &Row, edit: &Edit, os: OperatingSystem) -> Result<String> {
        ensure!(
            !row.id.is_empty() && !row.id.starts_with('-')
                || matches!(edit, Edit::Remove | Edit::Reset),
            "This rule can only be edited in JSON."
        );
        let mut draft = Draft {
            text: self.text.clone(),
            entries: self.entries.clone(),
        };
        let rule = |key: &str, when: &str, gone: bool| {
            let sign = if gone { "-" } else { "" };
            let command = format!("{sign}{}", known_name(&row.id));
            let mut rule = json!({"key": key, "command": command});
            if !when.is_empty() {
                rule["when"] = json!(when);
            }
            if let Some(args) = row.args.as_ref().filter(|_| !gone) {
                rule["args"] = args.clone();
            }
            rule
        };
        let check = |value: &Value| -> Result<Rule> {
            let rule = Rule::parse(value, os)
                .context("Unsupported shortcut or condition. Edit in JSON.")?;
            ensure!(
                rule.when.as_ref().is_none_or(Clause::is_plain),
                "Unsupported condition. Edit in JSON."
            );
            Ok(rule)
        };
        let old = key_text(&row.strokes, os);
        match (edit, row.slot) {
            (Edit::Reset, _) => {
                let rules = self.for_command(&row.id);
                ensure!(
                    (rules.iter()).all(|&i| Rule::parse(&self.entries[i], os).is_some()),
                    "Some rules for this command are only available in JSON. Edit them there."
                );
                ensure!(!rules.is_empty(), "No changes to save");
                for at in rules.into_iter().rev() {
                    draft.set(at, None, None)?;
                }
            }
            (Edit::Remove, Some(at)) => draft.set(at, None, None)?,
            (Edit::When(when), Some(at)) => {
                let when = (!when.is_empty()).then(|| json!(when));
                draft.set(at, Some("when"), when)?;
                check(&draft.entries[at])?;
            }
            (Edit::Assign(key), Some(at)) => {
                draft.set(at, Some("key"), Some(json!(key)))?;
                Rule::parse(&draft.entries[at], os).context("Unsupported shortcut")?;
            }
            (Edit::Add(key), _) => {
                let rule = rule(key, &row.when, false);
                check(&rule)?;
                draft.add(rule)?;
            }
            (Edit::Remove | Edit::Assign(_) | Edit::When(_), None) => {
                let new = match edit {
                    Edit::Assign(key) => Some(rule(key, &row.when, false)),
                    Edit::When(when) => Some(rule(&old, when, false)),
                    _ => None,
                };
                if let Some(rule) = new {
                    check(&rule)?;
                    draft.add(rule)?;
                }
                if !row.strokes.is_empty() {
                    let removal = rule(&old, &row.when, true);
                    ensure!(
                        check(&removal)?.shortcut.strokes == row.strokes,
                        "Cannot disable this shortcut automatically. Edit in JSON."
                    );
                    draft.add(removal)?;
                }
            }
        }
        let next = draft.text;
        ensure!(next != self.text, "No changes to save");
        ensure!(
            jsonc(&next)? == Value::Array(draft.entries),
            "Could not update shortcuts safely"
        );
        ensure!(
            next.len() + if self.saved.bom { 3 } else { 0 } <= LIMIT,
            "Shortcut file would exceed 2 MiB"
        );
        Ok(next)
    }

    pub(super) fn save(&self, row: &Row, edit: &Edit, os: OperatingSystem) -> Result<Bindings> {
        let next = self.edited(row, edit, os)?;
        let parent = self.path.parent().context("Missing profile directory")?;
        ensure!(
            !parent.is_symlink() && !self.path.is_symlink(),
            "Cannot edit linked shortcuts"
        );
        fs::create_dir_all(parent)?;
        let value = jsonc(&next)?;
        let bindings = Bindings(
            value
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|v| Rule::parse(v, os))
                .collect(),
        );
        document::save_eol(&self.path, &next, &self.saved, self.new_file, false)
            .context("Cannot save keybindings.json. Refresh before retrying.")?;
        Ok(bindings)
    }
}

impl Clause {
    /// Whether it looks like a condition. The host knows more than this.
    pub(super) fn is_plain(&self) -> bool {
        const MORE: [&str; 5] = ["=~", " in ", "<", ">", "=="];
        self.simple.is_some() || MORE.iter().any(|sign| self.text.contains(sign))
    }
}
