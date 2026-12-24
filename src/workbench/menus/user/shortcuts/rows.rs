use super::*;
use std::collections::HashSet;

// GPUI input actions and aliases supplement the workbench command palette.
// This list is shared with the dispatcher's native removal check.
pub(in crate::workbench::menus) fn extra_keys(
    os: OperatingSystem,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mac = os == OperatingSystem::Mac;
    [
        ("cursorLeft", "left"),
        ("cursorRight", "right"),
        ("cursorUp", "up"),
        ("cursorDown", "down"),
        ("cursorLeftSelect", "shift-left"),
        ("cursorRightSelect", "shift-right"),
        ("cursorUpSelect", "shift-up"),
        ("cursorDownSelect", "shift-down"),
        ("cursorPageUp", "pageup"),
        ("cursorPageDown", "pagedown"),
        ("cursorHome", "home"),
        ("cursorEnd", "end"),
        ("cursorHomeSelect", "shift-home"),
        ("cursorEndSelect", "shift-end"),
        ("cursorTop", if mac { "cmd-up" } else { "ctrl-home" }),
        ("cursorBottom", if mac { "cmd-down" } else { "ctrl-end" }),
        (
            "cursorTopSelect",
            if mac {
                "cmd-shift-up"
            } else {
                "ctrl-shift-home"
            },
        ),
        (
            "cursorBottomSelect",
            if mac {
                "cmd-shift-down"
            } else {
                "ctrl-shift-end"
            },
        ),
        ("cursorWordLeft", if mac { "alt-left" } else { "ctrl-left" }),
        (
            "cursorWordEndRight",
            if mac { "alt-right" } else { "ctrl-right" },
        ),
        (
            "cursorWordLeftSelect",
            if mac {
                "alt-shift-left"
            } else {
                "ctrl-shift-left"
            },
        ),
        (
            "cursorWordEndRightSelect",
            if mac {
                "alt-shift-right"
            } else {
                "ctrl-shift-right"
            },
        ),
        ("tab", "tab"),
        ("undo", "cmd-z"),
        (
            "redo",
            if os == OperatingSystem::Windows {
                "ctrl-y"
            } else {
                "cmd-shift-z"
            },
        ),
        ("editor.action.selectAll", "cmd-a"),
        ("editor.action.clipboardCutAction", "cmd-x"),
        ("editor.action.clipboardCopyAction", "cmd-c"),
        ("editor.action.clipboardPasteAction", "cmd-v"),
        (
            "workbench.action.closeActiveEditor",
            if os == OperatingSystem::Windows {
                "ctrl-f4"
            } else {
                "cmd-w"
            },
        ),
        (frame::ZOOM_IN, "cmd-shift-="),
        (frame::ZOOM_OUT, "cmd-shift--"),
    ]
    .into_iter()
    .chain(
        [
            ("cursorWordPartLeft", "ctrl-alt-left"),
            ("cursorWordPartRight", "ctrl-alt-right"),
            ("cursorWordPartLeftSelect", "ctrl-alt-shift-left"),
            ("cursorWordPartRightSelect", "ctrl-alt-shift-right"),
        ]
        .into_iter()
        .filter(move |_| mac),
    )
    .chain(crate::workbench::explorer::keys(os))
    .chain(windows::keys(os))
    .chain(editor_commands::keys(os))
    .chain(finder::keys(os).filter(|(id, _)| !finder::needs_widget(id)))
    .chain(crate::workbench::completions::keys::trigger_keys(os))
    .chain((!mac).then_some(("quick", "ctrl-e")))
    .chain([(editor_commands::CANCEL_ANCHOR, "escape")])
}

/// Keys that work in a list or in a mode only. Elsewhere they mean something
/// else, so removing one of them must not take that away.
pub(super) fn list_keys(os: OperatingSystem) -> impl Iterator<Item = (&'static str, &'static str)> {
    use crate::workbench::{
        accessible_view, colors, completions, crumbs, empty_hint, hovers, linked_editing,
        list_commands, peek, quick_access, quick_diff,
    };
    quick_access::keys::keys(os)
        .chain(completions::keys::keys(os))
        .chain(hovers::keys::keys(os))
        .chain(accessible_view::keys(os))
        .chain(crate::workbench::notices::keys(os))
        .chain(finder::keys(os).filter(|(id, _)| finder::needs_widget(id)))
        .chain(peek::keys(os))
        .chain(crate::workbench::selecting::COLUMN_KEYS.iter().copied())
        .chain(crate::workbench::parts::STATUS_KEYS)
        .chain(crate::workbench::parts::banner::KEYS)
        .chain(linked_editing::KEYS)
        .chain(crate::workbench::paste_choices::keys(os))
        .chain(quick_diff::KEYS)
        .chain(crate::workbench::debug::exception_box::KEYS)
        .chain(crate::workbench::notebook::listed(os))
        .chain(crate::workbench::debug::keys(os).map(|(id, key, _)| (id, key)))
        .chain(crate::workbench::terminals::keys::keys(os))
        .chain(list_commands::keys())
        .chain(crate::workbench::tree_pins::keys(os))
        .chain(empty_hint::KEYS)
        .chain(colors::KEYS)
        .chain(crate::workbench::modal::KEYS)
        .chain(crate::workbench::details::find::keys(os).map(|(id, key, _)| (id, key)))
        .chain(crumbs::keys(os))
        .chain(crate::workbench::tasks::KEYS)
        .chain(
            crate::workbench::webviews::keys(os)
                .into_iter()
                .take(4)
                .map(|(id, key, _)| (id, key)),
        )
}

pub(super) fn key_text(strokes: &[KeybindingKeystroke], os: OperatingSystem) -> String {
    strokes
        .iter()
        .map(|s| {
            let key = s.inner();
            let m = key.modifiers;
            let mut out = String::new();
            if m.control {
                out.push_str("ctrl+");
            }
            if m.platform {
                out.push_str(if os == OperatingSystem::Mac {
                    "cmd+"
                } else {
                    "win+"
                });
            }
            if m.alt {
                out.push_str("alt+");
            }
            if m.shift {
                out.push_str("shift+");
            }
            out.push_str(&key.key);
            out
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn recorded(
    event: &Keystroke,
    first: bool,
    os: OperatingSystem,
) -> Result<KeybindingKeystroke> {
    let m = event.modifiers;
    let name = event.key.as_str();
    ensure!(
        !event.is_modifier_key()
            && !m.function
            && !name.is_empty()
            && name.is_ascii()
            && (name.len() == 1 && name.as_bytes()[0].is_ascii_graphic()
                || name.len() <= 16 && name.bytes().all(|c| c.is_ascii_alphanumeric())),
        "Unsupported key. Try a different combination."
    );
    if first && !m.platform && !m.control && !m.alt {
        ensure!(
            name.starts_with('f') && name[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n))
                || matches!(
                    name,
                    "left"
                        | "up"
                        | "down"
                        | "right"
                        | "home"
                        | "end"
                        | "pageup"
                        | "pagedown"
                        | "insert"
                        | "delete"
                ),
            "Use a modifier or a function key to keep typing available."
        );
    }
    let key = key_text(&[KeybindingKeystroke::from_keystroke(event.clone())], os);
    let mut keys = chord(&key.to_ascii_lowercase())
        .and_then(|value| parse_strokes(&value, os))
        .context("Unsupported shortcut")?;
    ensure!(
        keys.len() == 1 && event.should_match(&keys[0]),
        "Unsupported keyboard layout for this shortcut"
    );
    Ok(keys.remove(0))
}

#[derive(PartialEq)]
pub(super) struct Row {
    pub id: String,
    pub title: String,
    pub strokes: Vec<KeybindingKeystroke>,
    pub source: String,
    pub when: String,
    pub args: Option<Value>,
    pub slot: Option<usize>,
    pub removed: bool,
}

impl Row {
    pub(super) fn matches(&self, filter: &str, os: OperatingSystem) -> bool {
        let keys = key_text(&self.strokes, os);
        if let Some(text) = filter.strip_prefix("@key:") {
            return chord(text.trim())
                .and_then(|s| parse_strokes(&s, os))
                .is_some_and(|keys| self.conflict(&keys).is_some());
        }
        let haystack = format!(
            "{} {} {} {} {}",
            self.id, self.title, self.when, self.source, keys
        )
        .to_lowercase();
        filter.split_whitespace().all(|word| {
            if let Some(id) = word.strip_prefix("@command:") {
                self.id.eq_ignore_ascii_case(id)
            } else if let Some(source) = word.strip_prefix("@source:") {
                self.source.to_lowercase().contains(source)
            } else if let Some(id) = word.strip_prefix("@ext:") {
                self.source.eq_ignore_ascii_case(id)
            } else {
                haystack.contains(word)
            }
        })
    }

    pub(super) fn conflict(&self, keys: &[KeybindingKeystroke]) -> Option<&'static str> {
        if self.removed || keys.is_empty() || self.strokes.is_empty() {
            return None;
        }
        if self.strokes == keys {
            Some("Same shortcut")
        } else if self.strokes.starts_with(keys) {
            Some("Starts with these keys")
        } else if keys.starts_with(&self.strokes) {
            Some("Chord prefix")
        } else {
            None
        }
    }
}

pub(super) fn catalog(app: &Workbench, profile: Option<&Profile>, os: OperatingSystem) -> Vec<Row> {
    let mut titles = BTreeMap::new();
    let mut rows = vec![];
    let mut bound = HashSet::new();
    for ext in &app.extensions {
        for command in &ext.commands {
            titles.insert(
                command.id.as_str(),
                (command.title.as_str(), ext.id.as_str()),
            );
        }
    }
    for command in &app.builtin_commands {
        titles.insert(command.id.as_str(), (command.title.as_str(), "Built-in"));
    }
    for &(id, title, keys) in COMMANDS {
        titles.insert(id, (say(title), "Default"));
        if !keys.is_empty() {
            bound.insert(id);
        }
    }
    let mut removed = HashSet::new();
    if let Some(profile) = profile {
        for (i, value) in profile.entries.iter().enumerate() {
            let Some(rule) = Rule::parse(value, os) else {
                continue;
            };
            let binding = rule.shortcut.binding;
            let id = canonical(&binding.id);
            let when = value["when"].as_str().unwrap_or_default().to_owned();
            if rule.remove {
                removed.insert((id.to_owned(), rule.shortcut.strokes.clone(), when.clone()));
            }
            rows.push(Row {
                title: titles.get(id).map_or(id, |pair| pair.0).to_owned(),
                source: if rule.remove {
                    "User · Removed"
                } else {
                    "User"
                }
                .into(),
                id: binding.id,
                strokes: rule.shortcut.strokes,
                when,
                args: binding.args,
                slot: Some(i),
                removed: rule.remove,
            });
        }
    }
    let disabled = |id: &str, keys: &Vec<KeybindingKeystroke>, when: &str| {
        removed.contains(&(canonical(id).to_owned(), keys.clone(), String::new()))
            || (!when.is_empty()
                && removed.contains(&(canonical(id).to_owned(), keys.clone(), when.to_owned())))
    };
    for item in &app.contributions.shortcuts {
        let b = &item.binding;
        bound.insert(&b.id);
        let when = b.when.as_deref().unwrap_or_default();
        if disabled(&b.id, &item.strokes, when) {
            continue;
        }
        let (title, owner) = titles
            .get(b.id.as_str())
            .copied()
            .unwrap_or((&b.id, "Extension"));
        rows.push(Row {
            title: title.into(),
            source: b.owner.as_deref().unwrap_or(owner).into(),
            id: b.id.clone(),
            strokes: item.strokes.clone(),
            when: when.into(),
            args: b.args.clone(),
            slot: None,
            removed: false,
        });
    }
    for (id, keys) in COMMANDS
        .iter()
        .map(|&(id, _, keys)| (id, keys))
        .chain([("commands", "f1")])
        .chain(extra_keys(os))
        .chain(list_keys(os))
    {
        let Some(strokes) = parse_strokes(&native_keys(keys, os), os) else {
            continue;
        };
        bound.insert(id);
        if disabled(id, &strokes, "") {
            continue;
        }
        rows.push(Row {
            title: titles.get(id).map_or(id, |pair| pair.0).to_owned(),
            source: "Default".into(),
            id: id.into(),
            strokes,
            when: String::new(),
            args: None,
            slot: None,
            removed: false,
        });
    }
    for (id, (title, source)) in titles {
        if bound.contains(id) {
            continue;
        }
        rows.push(Row {
            title: title.to_owned(),
            source: source.into(),
            id: id.into(),
            strokes: vec![],
            when: String::new(),
            args: None,
            slot: None,
            removed: false,
        });
    }
    rows.sort_by_cached_key(|row| row.title.to_lowercase());
    rows
}
