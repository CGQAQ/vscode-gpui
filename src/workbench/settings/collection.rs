//! A list replaces its inherited list. Maps write only the edited keys.
//! Keep unsupported fields opaque and preserve them in the target object.
use super::*;
use host::{Preference, PreferenceCollection};
use std::collections::{BTreeMap, HashSet};

const LIMIT: usize = 128;
const MAX_BYTES: usize = 16 * 1024;
pub(in crate::workbench) const PAGE: usize = 8;

#[derive(Clone)]
pub(in crate::workbench) enum Command {
    Select(usize),
    Edit(usize),
    Add,
    Remove(usize),
    /// Put an entry of a list where another one is.
    Move(usize, usize),
    Choice(usize),
    Apply,
    Back,
}

enum Target {
    Key,
    Property(String),
    Index(usize),
}

pub(in crate::workbench) struct Field {
    target: Target,
    pub title: String,
    pub schema: Preference,
    pub choice: usize,
    pub initial: String,
}

impl Field {
    pub fn key_input(&self) -> bool {
        matches!(self.target, Target::Key)
    }
}

pub(in crate::workbench) struct Row {
    pub name: String,
    pub value: Option<Value>,
    pub source: String,
    pub local: bool,
}

#[derive(PartialEq)]
struct Inherited {
    value: Value,
    sources: BTreeMap<String, String>,
}

pub(in crate::workbench) struct Collection {
    array: bool,
    inherited: Inherited,
    local: Value,
    original: Value,
    pub selected: usize,
    pub field: Option<Field>,
}

pub(in crate::workbench) fn exclude_schema() -> Box<PreferenceCollection> {
    Box::new(PreferenceCollection {
        entry: Some(Preference {
            kind: "boolean".into(),
            choices: vec![json!(true), json!(false)],
            ..Default::default()
        }),
        ..Default::default()
    })
}

/// A map with fixed names and one of several choices for each.
pub(in crate::workbench) fn choice_schema(
    names: &[&str],
    choices: &[&str],
) -> Box<PreferenceCollection> {
    let field = |name: &&str| Preference {
        key: (*name).into(),
        kind: "string".into(),
        choices: choices.iter().map(|choice| json!(choice)).collect(),
        ..Default::default()
    };
    Box::new(PreferenceCollection {
        fields: names.iter().map(field).collect(),
        ..Default::default()
    })
}

/// A map with fixed names and a number up to 100 for each.
pub(in crate::workbench) fn percent_schema(names: &[&str]) -> Box<PreferenceCollection> {
    let field = |name: &&str| Preference {
        key: (*name).into(),
        kind: "number".into(),
        minimum: Some(0.),
        maximum: Some(100.),
        ..Default::default()
    };
    Box::new(PreferenceCollection {
        fields: names.iter().map(field).collect(),
        ..Default::default()
    })
}

/// A map with fixed names that are on or off.
pub(in crate::workbench) fn switch_schema(names: &[&str]) -> Box<PreferenceCollection> {
    let field = |name: &&str| Preference {
        key: (*name).into(),
        kind: "boolean".into(),
        choices: vec![json!(true), json!(false)],
        ..Default::default()
    };
    Box::new(PreferenceCollection {
        fields: names.iter().map(field).collect(),
        ..Default::default()
    })
}

/// A map of texts.
pub(in crate::workbench) fn text_schema() -> Box<PreferenceCollection> {
    Box::new(PreferenceCollection {
        entry: Some(Preference {
            kind: "string".into(),
            ..Default::default()
        }),
        ..Default::default()
    })
}

fn exclude_map(item: &Preference) -> bool {
    item.owner.is_empty()
        && matches!(
            item.key.as_str(),
            "files.exclude" | "search.exclude" | "explorer.autoRevealExclude"
        )
}

fn safe_key(item: &Preference, key: &str) -> bool {
    if key.is_empty()
        || key.len() > 256
        || key != key.trim()
        || key.contains(char::is_control)
        || key
            .split('.')
            .any(|k| matches!(k, "__proto__" | "prototype" | "constructor"))
    {
        return false;
    }
    // Absolute paths and any pattern are fine here.
    if item.owner.is_empty()
        && matches!(
            item.key.as_str(),
            "files.associations"
                | "files.watcherExclude"
                | "workbench.editor.customLabels.patterns"
                | "workbench.externalUriOpeners"
        )
    {
        return true;
    }
    // Built-in exclusion values are booleans. A path can legitimately
    // contain a directory named "headers" or "secrets".
    if exclude_map(item) {
        return workspace::Excludes::valid_pattern(key);
    }
    let compact = key
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect::<String>();
    ![
        "password",
        "passwd",
        "passcode",
        "passphrase",
        "credential",
        "secret",
        "token",
        "apikey",
        "privatekey",
        "signingkey",
        "bearer",
        "authorization",
        "connectionstring",
        "accesskey",
        "cookie",
        "headers",
    ]
    .iter()
    .any(|part| compact.contains(part))
        && !key
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|k| matches!(k.to_ascii_lowercase().as_str(), "auth" | "pwd" | "jwt"))
}

pub(super) fn same(a: &Value, b: &Value) -> bool {
    a == b || (a.is_number() && b.is_number() && a.as_f64() == b.as_f64())
}

fn scalar(field: &Preference, value: &Value) -> bool {
    let typed = match field.kind.as_str() {
        "string" => value.as_str().is_some_and(|s| !s.contains(['\n', '\r'])),
        "boolean" => value.is_boolean(),
        "number" | "integer" => value.is_number(),
        _ => false,
    };
    typed && editor::parsed(field, &text(value)).is_ok()
}

fn schema(item: &Preference) -> &PreferenceCollection {
    item.collection.as_deref().expect("collection setting")
}

fn property<'a>(item: &'a Preference, key: &str) -> Option<&'a Preference> {
    let shape = schema(item);
    shape
        .fields
        .iter()
        .find(|p| p.key == key)
        .or(shape.entry.as_ref())
}

fn bounds(value: &Value, array: bool) -> Result<()> {
    let len = if array {
        value.as_array().map(Vec::len)
    } else {
        value.as_object().map(|o| o.len())
    };
    ensure!(
        len.is_some_and(|n| n <= LIMIT) && value.to_string().len() <= MAX_BYTES,
        "Unsupported or large value. Use Open Settings (JSON)."
    );
    Ok(())
}

impl Inherited {
    fn read(
        item: &Preference,
        settings: &Settings,
        scope: &Scope,
        language: &str,
        project: &workspace::Project,
    ) -> Result<Self> {
        let mut scopes = vec![Scope::User];
        if scope != &Scope::User && settings.there.is_some() {
            scopes.push(Scope::There);
        }
        if matches!(scope, Scope::Workspace | Scope::Folder(_)) {
            scopes.push(Scope::Workspace);
        }
        if matches!(scope, Scope::Folder(_)) {
            scopes.push(scope.clone());
        }
        let files = scopes
            .iter()
            .map(|s| s.layer(settings).filter(|_| s.counts(settings, item)));
        let own = (!language.is_empty()).then_some(&*language::DEFAULTS);
        let layers: Vec<_> = [own, Some(&settings.defaults)]
            .into_iter()
            .chain(files)
            .collect();
        let named = |index: usize| match index {
            0 | 1 => "Default".to_string(),
            _ => scopes[index - 2].label(project),
        };
        let mut entries = Vec::new();
        // Search overlays its own rules on top of all files.exclude rules,
        // including settings in the scope being edited.
        let file_defaults;
        if exclude_map(item) && item.key == "search.exclude" {
            file_defaults = workspace::Excludes::defaults(false);
            entries.push((0, &file_defaults, "Default · files.exclude".to_string()));
            for (index, layer) in layers.iter().enumerate() {
                if let Some(value) = layer.and_then(|v| v.get("files.exclude")) {
                    entries.push((0, value, format!("{} · files.exclude", named(index))));
                }
            }
        }
        if !item.default.is_null() {
            entries.push((0, &item.default, "Default".to_string()));
        }
        let target = if language.is_empty() {
            String::new()
        } else {
            language::tag(language)
        };
        language::visit(&layers, &item.key, language, |rank, index, tag, value| {
            if index < 2 || scopes[index - 2] != *scope || tag != target {
                let mut source = named(index);
                if !tag.is_empty() {
                    source.push(' ');
                    source.push_str(tag);
                }
                entries.push((rank, value, source));
            }
        });
        entries.sort_by_key(|(rank, _, _)| *rank);
        let array = item.kind == "array";
        let mut merged = if array { json!([]) } else { json!({}) };
        let mut sources = BTreeMap::new();
        for (_, value, source) in entries {
            bounds(value, array)?;
            if array {
                merged = value.clone();
                sources.insert(String::new(), source);
            } else {
                for (key, v) in value.as_object().unwrap() {
                    merged[key] = v.clone();
                    sources.insert(key.clone(), source.clone());
                }
            }
        }
        bounds(&merged, array)?;
        Ok(Self {
            value: merged,
            sources,
        })
    }
}

impl Collection {
    pub(super) fn new(
        item: &Preference,
        settings: &Settings,
        scope: &Scope,
        language: &str,
        project: &workspace::Project,
    ) -> Result<Self> {
        let inherited = Inherited::read(item, settings, scope, language, project)?;
        let array = item.kind == "array";
        let local = scope
            .slot(settings, &item.key, language)
            .cloned()
            .unwrap_or_else(|| {
                if array {
                    inherited.value.clone()
                } else {
                    json!({})
                }
            });
        bounds(&local, array)?;
        if array {
            let entry = schema(item).entry.as_ref().context("Missing item schema")?;
            ensure!(
                local
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|value| scalar(entry, value)),
                "This list contains unsupported values. Use Open Settings (JSON)."
            );
        }
        Ok(Self {
            array,
            inherited,
            original: local.clone(),
            local,
            selected: 0,
            field: None,
        })
    }

    pub fn rows(&self, item: &Preference) -> (Vec<Row>, usize) {
        if let Some(list) = self.local.as_array() {
            return (
                list.iter()
                    .enumerate()
                    .map(|(i, v)| Row {
                        name: format!("Item {}", i + 1),
                        value: Some(v.clone()),
                        source: String::new(),
                        local: true,
                    })
                    .collect(),
                0,
            );
        }
        let mut hidden = 0;
        let mut seen = HashSet::new();
        let fields = schema(item).fields.iter().map(|f| &f.key);
        let mut rows = vec![];
        for key in fields
            .chain(self.inherited.sources.keys())
            .chain(self.local.as_object().unwrap().keys())
        {
            if !seen.insert(key) {
                continue;
            }
            let current = self.local.get(key);
            let value = current.or_else(|| self.inherited.value.get(key));
            if !safe_key(item, key)
                || !property(item, key).is_some_and(|p| value.is_none_or(|v| scalar(p, v)))
            {
                hidden += 1;
                continue;
            }
            let source = if current.is_some() {
                "This scope".into()
            } else {
                self.inherited
                    .sources
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| "Not set".into())
            };
            rows.push(Row {
                name: key.clone(),
                value: value.cloned(),
                source,
                local: current.is_some(),
            });
        }
        (rows, hidden)
    }

    pub fn list_source(&self) -> Option<&str> {
        self.inherited.sources.get("").map(String::as_str)
    }

    pub fn typing(&self) -> bool {
        self.field
            .as_ref()
            .is_some_and(|f| f.schema.choices.is_empty())
    }

    fn begin(&mut self, title: String, target: Target, schema: &Preference, value: Option<&Value>) {
        let choice = schema
            .choices
            .iter()
            .position(|v| value.is_some_and(|current| same(v, current)))
            .unwrap_or_default();
        self.field = Some(Field {
            title,
            target,
            schema: schema.clone(),
            choice,
            initial: value.map(text).unwrap_or_default(),
        });
    }

    /// Whether an entry has another value where this scope has none.
    pub(super) fn overrides(&self, item: &Preference, index: usize) -> bool {
        !self.array
            && (self.rows(item).0.get(index))
                .is_some_and(|row| row.local && self.inherited.value.get(&row.name).is_some())
    }

    pub(super) fn act(&mut self, item: &Preference, command: Command, input: &str) -> Result<()> {
        ensure!(
            self.field.is_none()
                || matches!(command, Command::Choice(_) | Command::Apply | Command::Back),
            "Finish editing this entry first."
        );
        let shape = schema(item);
        let (rows, _) = self.rows(item);
        let row = |i: usize| rows.get(i).context("Select an entry first.");
        match command {
            Command::Select(i) => self.selected = i.min(rows.len().saturating_sub(1)),
            Command::Add => {
                let field = shape.entry.as_ref().context("Select a listed property.")?;
                if self.array {
                    self.begin("Add item".into(), Target::Index(rows.len()), field, None);
                } else {
                    self.begin(
                        "New key".into(),
                        Target::Key,
                        &Preference {
                            kind: "string".into(),
                            ..Default::default()
                        },
                        None,
                    );
                }
            }
            Command::Edit(i) => {
                let entry = row(i)?;
                self.selected = i;
                let target = if self.array {
                    Target::Index(i)
                } else {
                    Target::Property(entry.name.clone())
                };
                self.begin(
                    entry.name.clone(),
                    target,
                    property(item, &entry.name).context("Missing field")?,
                    entry.value.as_ref(),
                );
            }
            Command::Remove(i) => {
                let entry = row(i)?;
                ensure!(
                    entry.local,
                    "Inherited entries can be changed here or removed at their source."
                );
                if self.array {
                    self.local.as_array_mut().unwrap().remove(i);
                } else {
                    self.local.as_object_mut().unwrap().remove(&entry.name);
                }
                self.selected = i.min(self.rows(item).0.len().saturating_sub(1));
            }
            Command::Move(from, to) => {
                ensure!(self.array, "Only entries of a list have an order.");
                let list = self.local.as_array_mut().unwrap();
                ensure!(
                    from.max(to) < list.len(),
                    "This list changed. Choose an entry again."
                );
                let entry = list.remove(from);
                list.insert(to, entry);
                self.selected = to;
            }
            Command::Back => self.field = None,
            Command::Choice(i) => {
                let field = self.field.as_mut().context("Select a value.")?;
                ensure!(i < field.schema.choices.len(), "Choose a listed value.");
                field.choice = i;
            }
            Command::Apply => {
                let field = self.field.as_ref().context("Select a value.")?;
                if matches!(field.target, Target::Key) {
                    ensure!(
                        safe_key(item, input),
                        "{}",
                        if exclude_map(item) {
                            "Enter a valid workspace-relative glob."
                        } else {
                            "Use a non-sensitive key of at most 256 bytes without surrounding spaces."
                        }
                    );
                    ensure!(
                        self.local.get(input).is_none()
                            && self.inherited.value.get(input).is_none()
                            && !shape.fields.iter().any(|p| p.key == input),
                        "This key already exists. Edit its row."
                    );
                    self.begin(
                        input.to_owned(),
                        Target::Property(input.to_owned()),
                        shape.entry.as_ref().context("No map schema")?,
                        None,
                    );
                    return Ok(());
                }
                let value = if field.schema.choices.is_empty() {
                    ensure!(
                        !input.contains(['\r', '\n']),
                        "Edit multiline values in JSON."
                    );
                    editor::parsed(&field.schema, input)?
                } else {
                    let value = field
                        .schema
                        .choices
                        .get(field.choice)
                        .context("Choose a listed value.")?;
                    ensure!(scalar(&field.schema, value), "Invalid choice.");
                    value.clone()
                };
                let mut next = self.local.clone();
                match &field.target {
                    Target::Index(i) => {
                        let list = next.as_array_mut().unwrap();
                        ensure!(
                            *i <= list.len(),
                            "This list changed. Choose an entry again."
                        );
                        if *i == list.len() {
                            list.push(value);
                        } else {
                            list[*i] = value;
                        }
                    }
                    Target::Property(key) => next[key] = value,
                    Target::Key => unreachable!(),
                }
                self.validate(item, &next, false)?;
                let name = field.title.clone();
                self.local = next;
                self.field = None;
                let rows = self.rows(item).0;
                self.selected = rows
                    .iter()
                    .position(|r| r.name == name)
                    .unwrap_or_else(|| rows.len().saturating_sub(1));
            }
        }
        Ok(())
    }

    fn validate(&self, item: &Preference, value: &Value, final_check: bool) -> Result<()> {
        bounds(value, self.array)?;
        let shape = schema(item);
        let count = if let Some(entries) = value.as_array() {
            if shape.unique {
                for (i, entry) in entries.iter().enumerate() {
                    ensure!(
                        !entries[..i].iter().any(|e| same(e, entry)),
                        "Each list entry must be unique."
                    );
                }
            }
            entries.len()
        } else {
            let mut keys = self.inherited.value.as_object().unwrap().clone();
            keys.extend(value.as_object().unwrap().clone());
            ensure!(
                !final_check || shape.required.iter().all(|key| keys.contains_key(key)),
                "Set all required fields before saving."
            );
            keys.len()
        };
        ensure!(
            !final_check || count >= shape.min_count,
            "At least {} entries required.",
            shape.min_count
        );
        ensure!(
            count <= shape.max_count.unwrap_or(LIMIT).min(LIMIT),
            "Too many entries."
        );
        Ok(())
    }

    pub(super) fn finish(
        &self,
        item: &Preference,
        current: &Settings,
        scope: &Scope,
        language: &str,
        project: &workspace::Project,
    ) -> Result<Option<Value>> {
        ensure!(self.field.is_none(), "Apply or cancel this entry first.");
        ensure!(self.local != self.original, "No changes to save.");
        ensure!(
            Inherited::read(item, current, scope, language, project)? == self.inherited,
            "Inherited settings changed. Cancel and review the current values."
        );
        self.validate(item, &self.local, true)?;
        Ok((!self.local.as_object().is_some_and(|o| o.is_empty())).then(|| self.local.clone()))
    }
}

#[cfg(test)]
mod tests;
