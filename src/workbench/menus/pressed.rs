//! What a key is about to do, for the tools that show or explain it. The
//! rules are those of `extension_key` and of the keymap, nothing runs here.
use super::*;

#[derive(Debug, PartialEq)]
pub(in crate::workbench) enum Found {
    /// No shortcut has these keys.
    Nothing,
    /// Shortcuts have these keys, but none of them applies here.
    Elsewhere,
    /// The user took the only shortcut away.
    Removed,
    Waiting {
        more: usize,
        when: Option<String>,
        source: String,
    },
    Command {
        id: String,
        when: Option<String>,
        source: String,
    },
}

#[derive(Debug, PartialEq)]
pub(in crate::workbench) struct Pressed {
    /// The key itself, as menus write it.
    pub key: String,
    /// All keys of a chord up to this one.
    pub chord: String,
    /// The place of this key in the chord.
    pub place: usize,
    /// How many shortcuts begin with these keys.
    pub entries: usize,
    pub found: Found,
}

impl Pressed {
    /// Whether the keymap decides about this key, after everything else.
    pub fn built_in(&self) -> bool {
        self.place == 0
            && !matches!(&self.found, Found::Removed)
            && !matches!(&self.found, Found::Waiting { source, .. } | Found::Command { source, .. }
                if source != BUILT_IN)
    }
}

pub(in crate::workbench) const BUILT_IN: &str = "built-in";

fn condition(when: &impl std::fmt::Display) -> String {
    when.to_string().replace("_dot_", ".")
}

/// How VS Code names the command of a native action.
fn name(action: &dyn gpui::Action, keys: &[KeybindingKeystroke], os: OperatingSystem) -> String {
    if let Some(Cmd(id)) = action.as_any().downcast_ref::<Cmd>() {
        return shortcuts::known_name(id).into();
    }
    let same = |text: &str| parse_strokes(&user::native_keys(text, os), os);
    shortcuts::extra_keys(os)
        .find(|(_, text)| same(text).is_some_and(|other| other == keys))
        .map_or(action.name().to_owned(), |(id, _)| {
            shortcuts::known_name(id).into()
        })
}

impl Workbench {
    /// The title of a command in the palette.
    pub(in crate::workbench) fn command_title(&self, id: &str) -> Option<&str> {
        let native = user::canonical(id);
        if let Some((_, title, _)) = COMMANDS.iter().find(|command| command.0 == native) {
            return Some(title);
        }
        (self.extensions.iter().flat_map(|ext| &ext.commands))
            .chain(&self.builtin_commands)
            .find(|command| command.id == id)
            .map(|command| command.title.as_str())
    }

    pub(in crate::workbench) fn pressed(&self, key: &Keystroke, w: &Window, cx: &App) -> Pressed {
        let os = cx.platform_info().os;
        let kind = self.binding_focus(w, cx);
        let mut strokes = match &self.contributions.pending {
            Some(pending) if self.in_chord(w, cx) => pending.strokes.clone(),
            _ => (w.pending_input_keystrokes().unwrap_or_default().iter())
                .map(|key| (key.clone(), shifted::written(key, cx)))
                .collect(),
        };
        let place = strokes.len();
        strokes.push((key.clone(), shifted::written(key, cx)));
        let label = |strokes: &[(Keystroke, Option<Keystroke>)]| {
            let strokes: Vec<_> = (strokes.iter())
                .map(|(key, written)| written.clone().unwrap_or_else(|| key.clone()))
                .map(KeybindingKeystroke::from_keystroke)
                .collect();
            key_label(&strokes, os)
        };
        let matches = |keys: &[KeybindingKeystroke]| {
            keys.len() >= strokes.len()
                && strokes.iter().zip(keys).all(|((key, written), target)| {
                    key.should_match(target)
                        || written.as_ref().is_some_and(|key| key.should_match(target))
                })
        };
        let context = user::Keys::new(self, kind, w, cx);
        let mask = self.menu_mask(kind, cx);
        let rules = &self.contributions.user;
        let mut entries = rules.count(matches);
        let quick = self.picker.is_some();
        let mut found = rules
            .matched_rule(&context, matches)
            .map(|(shortcut, when)| (shortcut, when.map(condition), "user".to_owned()));
        for shortcut in self.contributions.shortcuts.iter().rev() {
            if !matches(&shortcut.strokes) {
                continue;
            }
            entries += 1;
            if found.is_none()
                && !quick
                && shortcut.binding.enabled & mask != 0
                && !rules.removed(&context, shortcut)
            {
                let owner = shortcut.binding.owner.as_deref();
                let source = owner.map_or("extension".into(), |id| format!("extension {id}"));
                found = Some((shortcut, shortcut.binding.when.clone(), source));
            }
        }
        let typed: Vec<_> = strokes.iter().map(|(key, _)| key.clone()).collect();
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        entries += (keymap.bindings())
            .filter(|binding| binding.match_keystrokes(&typed).is_some())
            .count();
        let found = match found {
            Some((shortcut, when, source)) => match shortcut.strokes.len() - strokes.len() {
                0 => Found::Command {
                    id: shortcut.binding.id.clone(),
                    when,
                    source,
                },
                more => Found::Waiting { more, when, source },
            },
            None if rules.blocked(&context, matches).is_some() => Found::Removed,
            None if place == 0
                && let Some(id) = self.key_in_list(key, cx) =>
            {
                entries = entries.max(1);
                Found::Command {
                    id: id.into(),
                    when: Some("inQuickOpen".into()),
                    source: BUILT_IN.into(),
                }
            }
            None => {
                let stack = w.context_stack();
                let (bindings, waits) = keymap.bindings_for_input(&typed, &stack);
                let longer = waits.then(|| {
                    (keymap.bindings()).find(|binding| {
                        binding.match_keystrokes(&typed) == Some(true)
                            && (binding.predicate()).is_none_or(|p| p.depth_of(&stack).is_some())
                    })
                });
                let when = |binding: &gpui::KeyBinding| binding.predicate().map(|p| condition(&*p));
                match (longer.flatten(), bindings.first()) {
                    (Some(binding), _) => Found::Waiting {
                        more: binding.keystrokes().len() - strokes.len(),
                        when: when(binding),
                        source: BUILT_IN.into(),
                    },
                    (None, Some(binding)) => Found::Command {
                        id: name(binding.action(), binding.keystrokes(), os),
                        when: when(binding),
                        source: BUILT_IN.into(),
                    },
                    (None, None) if entries > 0 => Found::Elsewhere,
                    (None, None) => Found::Nothing,
                }
            }
        };
        Pressed {
            key: label(&strokes[place..]),
            chord: label(&strokes),
            place,
            entries,
            found,
        }
    }
}
