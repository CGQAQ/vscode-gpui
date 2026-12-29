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
        (frame::ZOOM_IN, "cmd-shift-="),
    ]
    .into_iter()
    .chain((os != OperatingSystem::Linux).then_some((frame::ZOOM_OUT, "cmd-shift--")))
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
    .chain(crate::workbench::text_keys::in_text(os))
    .chain(crate::default_keys::second(os))
    .chain((!mac).then_some(("quick", "ctrl-e")))
    .chain([(editor_commands::CANCEL_ANCHOR, "escape")])
}

/// Keys that work in a list or in a mode only, with the name of that place.
/// Elsewhere they mean something else, so removing one of them must not take
/// that away.
pub(super) fn places(os: OperatingSystem) -> Vec<(&'static str, Vec<Listed>)> {
    use crate::workbench::{
        accessible_view, action_list, colors, completions, crumbs, debug, details, empty_hint,
        finder, hovers, linked_editing, list_commands, modal, notebook, notices, parts,
        paste_choices, peek, quick_access, quick_diff, selecting, tasks, terminals, text_keys,
        tree_pins, webviews,
    };
    let two = |keys: &[(&'static str, &'static str, &'static str)]| {
        keys.iter().map(|&(id, key, _)| (id, key)).collect()
    };
    let find = finder::keys(os).filter(|(id, _)| finder::needs_widget(id));
    vec![
        ("quick input", quick_access::keys::keys(os).collect()),
        ("suggestions", completions::keys::keys(os).collect()),
        ("code actions", action_list::keys(os).collect()),
        ("hover", hovers::keys::keys(os).collect()),
        ("accessible view", accessible_view::keys(os).collect()),
        ("messages", notices::keys(os).collect()),
        ("find", find.collect()),
        ("find box", finder::FIND_BOX.to_vec()),
        ("replace box", finder::replace_box(os).collect()),
        ("text field", text_keys::listed(os).collect()),
        ("peek", peek::keys(os).collect()),
        ("column selection", selecting::COLUMN_KEYS.to_vec()),
        ("status bar", parts::STATUS_KEYS.to_vec()),
        ("banner", parts::banner::KEYS.to_vec()),
        ("linked editing", linked_editing::KEYS.to_vec()),
        ("choices of a paste", paste_choices::keys(os).to_vec()),
        ("change of a line", quick_diff::KEYS.to_vec()),
        ("exception", debug::exception_box::KEYS.to_vec()),
        ("breakpoint editor", debug::edit::KEYS.to_vec()),
        ("notebook", notebook::listed(os).collect()),
        (
            "debug views",
            debug::keys(os).map(|(id, key, _)| (id, key)).collect(),
        ),
        ("terminal", terminals::keys::keys(os).collect()),
        ("list", list_commands::keys(os).collect()),
        ("sticky row", tree_pins::keys(os).collect()),
        ("empty editor", empty_hint::KEYS.to_vec()),
        ("color", colors::KEYS.to_vec()),
        ("box above the editors", modal::KEYS.to_vec()),
        ("extension page", two(&details::find::keys(os))),
        ("breadcrumbs", crumbs::keys(os).collect()),
        ("tasks", tasks::KEYS.to_vec()),
        ("web page", two(&webviews::keys(os)[..4])),
    ]
}

pub(super) type Listed = (&'static str, &'static str);

pub(super) fn list_keys(os: OperatingSystem) -> impl Iterator<Item = Listed> {
    places(os).into_iter().flat_map(|(_, keys)| keys)
}

pub(super) fn key_text(strokes: &[KeybindingKeystroke], os: OperatingSystem) -> String {
    strokes
        .iter()
        .map(|s| {
            let key = s.inner();
            let m = key.modifiers;
            let meta = match os {
                OperatingSystem::Mac => "cmd+",
                OperatingSystem::Windows => "win+",
                _ => "meta+",
            };
            let mut out = String::new();
            for (held, name) in [
                (m.control, "ctrl+"),
                (m.shift, "shift+"),
                (m.alt, "alt+"),
                (m.platform, meta),
            ] {
                if held {
                    out.push_str(name);
                }
            }
            out + key_names::written(&key.key)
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

#[derive(Default, PartialEq)]
pub(super) struct Row {
    pub id: String,
    pub title: String,
    pub strokes: Vec<KeybindingKeystroke>,
    pub source: String,
    pub when: String,
    pub args: Option<Value>,
    pub slot: Option<usize>,
    pub removed: bool,
    /// The place of the shortcut when a key is looked up.
    pub rank: usize,
}

const NATIVE: &str = "System";
const BUILT_IN: &str = "Built-in";
const EXTENSION: &str = "Extension";

impl Row {
    /// Whether this is neither from the user nor from an extension.
    pub(super) fn is_native(&self) -> bool {
        matches!(&*self.source, NATIVE | BUILT_IN)
    }

    /// The name of an extension stays as it is.
    pub(super) fn shown_source(&self) -> &str {
        match self.is_native() || self.source == EXTENSION {
            true => say(&self.source),
            false => &self.source,
        }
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
        titles.insert(command.id.as_str(), (command.title.as_str(), BUILT_IN));
    }
    for &(id, title, keys) in COMMANDS {
        titles.insert(id, (say(title), NATIVE));
        if !keys.is_empty() {
            bound.insert(id);
        }
    }
    let mut removed = vec![];
    if let Some(profile) = profile {
        for (i, value) in profile.entries.iter().enumerate() {
            let Some(rule) = Rule::parse(value, os) else {
                continue;
            };
            let binding = rule.shortcut.binding;
            let id = canonical(&binding.id);
            let when = value["when"].as_str().unwrap_or_default().to_owned();
            if rule.remove {
                removed.push((id.to_owned(), rule.shortcut.strokes.clone(), when.clone()));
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
                rank: 0,
            });
        }
    }
    let own = rows.len();
    let disabled = |id: &str, keys: &[KeybindingKeystroke], when: &str| {
        let mut removed = removed.iter();
        removed.any(|(gone, first, only)| {
            gone == canonical(id) && keys.starts_with(first) && (only.is_empty() || only == when)
        })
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
            .unwrap_or((&b.id, EXTENSION));
        rows.push(Row {
            title: title.into(),
            source: b.owner.as_deref().unwrap_or(owner).into(),
            id: b.id.clone(),
            strokes: item.strokes.clone(),
            when: when.into(),
            args: b.args.clone(),
            ..Default::default()
        });
    }
    let extensions = rows.len();
    let pages = crate::workbench::page_keys::all().chain(crate::workbench::part_keys::all());
    for (id, keys, when) in COMMANDS
        .iter()
        .map(|&(id, _, keys)| (id, keys))
        .chain([("commands", "f1")])
        .chain(extra_keys(os))
        .chain(list_keys(os))
        .map(|(id, keys)| (id, keys, ""))
        .chain(pages.map(|entry| (entry.id, entry.key(os), entry.when)))
        .filter(|(_, keys, _)| !keys.is_empty())
    {
        let Some(strokes) = parse_strokes(&native_keys(keys, os), os) else {
            continue;
        };
        bound.insert(id);
        if disabled(id, &strokes, when) {
            continue;
        }
        rows.push(Row {
            title: titles.get(id).map_or(id, |pair| pair.0).to_owned(),
            source: NATIVE.into(),
            id: id.into(),
            strokes,
            when: when.into(),
            ..Default::default()
        });
    }
    let natives = rows.len();
    for (id, (title, source)) in titles {
        if bound.contains(id) {
            continue;
        }
        rows.push(Row {
            title: title.to_owned(),
            source: source.into(),
            id: id.into(),
            ..Default::default()
        });
    }
    // The last one wins in each of these groups.
    let own = (0..own).rev();
    let others = (own.len()..extensions)
        .rev()
        .chain((extensions..natives).rev());
    for (rank, ix) in own.chain(others).chain(natives..rows.len()).enumerate() {
        rows[ix].rank = rank;
    }
    // Commands without a key come last, as in VS Code.
    rows.sort_by_cached_key(|row| (row.strokes.is_empty(), row.title.to_lowercase()));
    rows
}
