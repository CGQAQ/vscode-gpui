//! Byte-preserving edits to the profile array. Unknown rules, comments and
//! extension arguments must not be normalized or silently dropped.
use super::*;
use crate::jsonc::{jsonc, stripped};
use std::{fs, ops::Range};

const LIMIT: usize = 2 * 1024 * 1024;

struct Slot {
    span: Range<usize>,
    comma: Option<usize>,
}

pub(super) struct Profile {
    pub path: PathBuf,
    pub entries: Vec<Value>,
    saved: document::FileContents,
    new_file: bool,
    text: String,
    slots: Vec<Slot>,
    end: usize,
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
        let text = if raw.trim().is_empty() { "[\n]\n" } else { raw }.to_owned();
        let mut plain = stripped(&text)?;
        let entries: Vec<Value> =
            serde_json::from_slice(&plain).context("Expected an array in keybindings.json")?;
        let end = plain
            .iter()
            .rposition(|c| *c == b']')
            .context("Missing array end")?;
        // stripped() masks trailing commas. A sentinel keeps the final separator
        // visible even when followed by an inline comment containing commas.
        if !entries.is_empty() {
            let mut probe = text[..end].to_owned();
            probe.push_str(" 0");
            plain = stripped(&probe)?;
        }
        let mut at = plain
            .iter()
            .position(|c| *c == b'[')
            .context("Missing array start")?
            + 1;
        let mut slots = Vec::with_capacity(entries.len());
        let skip = |at: &mut usize| {
            while plain.get(*at).is_some_and(u8::is_ascii_whitespace) {
                *at += 1;
            }
        };
        for _ in &entries {
            skip(&mut at);
            let mut deserializer = serde_json::Deserializer::from_slice(&plain[at..])
                .into_iter::<serde::de::IgnoredAny>();
            deserializer.next().context("Missing shortcut")??;
            let start = at;
            at += deserializer.byte_offset();
            let span = start..at;
            skip(&mut at);
            let comma = (plain.get(at) == Some(&b',')).then_some(at);
            at += usize::from(comma.is_some());
            slots.push(Slot { span, comma });
        }
        Ok(Self {
            path,
            entries,
            saved,
            new_file,
            text,
            slots,
            end,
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

    /// `names` has what a condition can ask for.
    fn edited(&self, row: &Row, edit: &Edit, names: &Keys, os: OperatingSystem) -> Result<String> {
        ensure!(
            !row.id.is_empty() && !row.id.starts_with('-')
                || matches!(edit, Edit::Remove | Edit::Reset),
            "This rule can only be edited in JSON."
        );
        let mut replace = None;
        let mut delete = Vec::new();
        let mut append = Vec::new();
        let binding = |key: &str, when: &str| {
            let mut binding = json!({"command": row.id, "key": key});
            if !when.is_empty() {
                binding["when"] = json!(when);
            }
            if let Some(args) = &row.args {
                binding["args"] = args.clone();
            }
            binding
        };
        let check = |value: &Value| -> Result<()> {
            let rule = Rule::parse(value, os)
                .context("Unsupported shortcut or condition. Edit in JSON.")?;
            ensure!(
                (rule.when.as_ref()).is_none_or(|when| supported(when, names)),
                "Unsupported condition. Edit in JSON."
            );
            Ok(())
        };
        let mut add_binding = |value: Value| -> Result<()> {
            check(&value)?;
            append.push(value.to_string());
            Ok(())
        };
        match (edit, row.slot) {
            (Edit::Reset, _) => {
                delete = self.for_command(&row.id);
                ensure!(
                    delete
                        .iter()
                        .all(|&i| Rule::parse(&self.entries[i], os).is_some()),
                    "Some rules for this command are only available in JSON. Edit them there."
                );
            }
            (Edit::Remove, Some(index)) => delete.push(index),
            (Edit::When(when), Some(index)) => {
                let entry = &self.text[self.slots[index].span.clone()];
                let updated = match when.is_empty() {
                    true => settings::without(entry, "when")?,
                    false => settings::updated(entry, "when", &json!(when))?,
                };
                check(&jsonc(&updated)?)?;
                replace = Some((index, updated));
            }
            (Edit::Add(key), _) => add_binding(binding(key, &row.when))?,
            (Edit::Assign(key), Some(index)) => {
                let entry = &self.text[self.slots[index].span.clone()];
                let updated = settings::updated(entry, "key", &json!(key))?;
                ensure!(
                    Rule::parse(&jsonc(&updated)?, os).is_some(),
                    "Unsupported shortcut"
                );
                delete.push(index);
                append.push(updated);
            }
            (Edit::Remove | Edit::Assign(_) | Edit::When(_), None) => {
                if !row.strokes.is_empty() {
                    let mut removal = json!({"command": format!("-{}", row.id)});
                    if !row.when.is_empty() {
                        removal["when"] = json!(row.when);
                    }
                    removal["key"] = json!(json_keys(&row.strokes, os));
                    let parsed = Rule::parse(&removal, os)
                        .context("Cannot disable this shortcut automatically. Edit in JSON.")?;
                    ensure!(
                        parsed.shortcut.strokes == row.strokes,
                        "Unsupported default shortcut"
                    );
                    add_binding(removal)?;
                }
                match edit {
                    Edit::Assign(key) => add_binding(binding(key, &row.when))?,
                    Edit::When(when) => {
                        add_binding(binding(&json_keys(&row.strokes, os), when))?;
                    }
                    _ => {}
                }
            }
        }
        ensure!(
            !append.is_empty() || !delete.is_empty() || replace.is_some(),
            "No changes to save"
        );
        let mut changes = Vec::new();
        let mut expected = Vec::new();
        let mut last = None;
        let mut removed = delete.into_iter().peekable();
        for (index, slot) in self.slots.iter().enumerate() {
            if removed.next_if_eq(&index).is_some() {
                changes.push((slot.span.clone(), String::new()));
                if let Some(i) = slot.comma {
                    changes.push((i..i + 1, String::new()));
                }
            } else {
                last = Some(slot);
                expected.push(match &replace {
                    Some((at, updated)) if *at == index => {
                        changes.push((slot.span.clone(), updated.clone()));
                        jsonc(updated)?
                    }
                    _ => self.entries[index].clone(),
                });
            }
        }
        ensure!(
            removed.peek().is_none(),
            "Shortcut missing. Refresh before editing."
        );
        if !append.is_empty() {
            if let Some(slot) = last.filter(|slot| slot.comma.is_none()) {
                changes.push((slot.span.end..slot.span.end, ",".into()));
            }
            let nl = if self.saved.crlf { "\r\n" } else { "\n" };
            let mut addition = String::new();
            if !self.text[..self.end].ends_with('\n') {
                addition.push_str(nl);
            }
            for (i, raw) in append.iter().enumerate() {
                expected.push(jsonc(raw)?);
                addition.push_str("    ");
                addition.push_str(raw);
                if i + 1 != append.len() {
                    addition.push(',');
                }
                addition.push_str(nl);
            }
            changes.push((self.end..self.end, addition));
        }
        let mut next = String::with_capacity(self.text.len());
        let mut start = 0;
        for (span, value) in changes {
            next.push_str(&self.text[start..span.start]);
            next.push_str(&value);
            start = span.end;
        }
        next.push_str(&self.text[start..]);
        ensure!(
            jsonc(&next)? == Value::Array(expected),
            "Could not update shortcuts safely"
        );
        ensure!(
            next.len() + if self.saved.bom { 3 } else { 0 } <= LIMIT,
            "Shortcut file would exceed 2 MiB"
        );
        Ok(next)
    }

    pub(super) fn save(
        &self,
        row: &Row,
        edit: &Edit,
        names: &Keys,
        os: OperatingSystem,
    ) -> Result<Bindings> {
        let next = self.edited(row, edit, names, os)?;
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

pub(super) fn supported(expr: &Predicate, names: &Keys) -> bool {
    use Predicate::*;
    match expr {
        Identifier(k) | Equal(k, _) | NotEqual(k, _) => {
            names.get(&k.replace("_dot_", ".")).is_some()
        }
        Not(a) => supported(a, names),
        And(a, b) | Or(a, b) => supported(a, names) && supported(b, names),
        Descendant(..) => false,
    }
}
