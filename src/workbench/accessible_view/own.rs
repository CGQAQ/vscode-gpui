//! The help that an extension brings for its view or its editor. A screen
//! reader names it until someone has opened it once.
use super::help::{Help, note};
use super::*;
use anyhow::Result;
use parts::Part;
use std::{cell::OnceCell, collections::BTreeSet, fs};

const FILE: &str = "extension-help.json";

pub(super) struct Own {
    pub id: String,
    pub title: String,
    text: String,
}

/// The views and editors whose help was open once.
#[derive(Default)]
pub(super) struct Seen(OnceCell<BTreeSet<String>>);

fn load(dir: &Path) -> Result<BTreeSet<String>> {
    match fs::File::open(dir.join(FILE)) {
        Ok(file) => Ok(crate::small_file::read(file)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(error) => Err(error.into()),
    }
}

fn store(dir: &Path, id: &str) -> Result<BTreeSet<String>> {
    fs::create_dir_all(dir)?;
    let _lock = crate::profile_lock::ProfileLock::acquire(
        dir.join("extension-help.lock"),
        "The list of help texts is busy",
    )?;
    // Another window may have added a different one.
    let mut seen = load(dir)?;
    seen.insert(id.to_owned());
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    crate::small_file::write(file.as_file_mut(), &seen)?;
    crate::document::replace(file, &dir.join(FILE))?;
    Ok(seen)
}

impl Seen {
    fn all(&self) -> &BTreeSet<String> {
        self.0.get_or_init(|| {
            let known = settings::profile().and_then(|dir| load(&dir));
            known.unwrap_or_default()
        })
    }

    pub fn has(&self, id: &str) -> bool {
        self.all().contains(id)
    }

    /// Without a place to keep it, it counts for this window.
    pub fn add(&mut self, id: &str) {
        if self.has(id) {
            return;
        }
        let stored = settings::profile().and_then(|dir| store(&dir, id));
        let stored = stored.unwrap_or_else(|_| {
            let mut seen = self.all().clone();
            seen.insert(id.to_owned());
            seen
        });
        self.0 = OnceCell::from(stored);
    }
}

/// Put keys in for `<keybinding:command>`, with the blanks and brackets that
/// extensions expect.
fn fill(text: &str, key: &dyn Fn(&str) -> Option<String>) -> (String, [Vec<String>; 2]) {
    let mut out = String::new();
    let mut commands: [Vec<String>; 2] = Default::default();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("<keybinding:") {
        let end = after
            .find(['<', '>'])
            .filter(|at| after[*at..].starts_with('>'));
        out.push_str(before);
        let Some(end) = end.filter(|at| *at > 0) else {
            out.push_str("<keybinding:");
            rest = after;
            continue;
        };
        let (name, after) = (&after[..end], &after[end + 1..]);
        let label = key(name);
        if !out.ends_with(char::is_whitespace) {
            out.push(' ');
        }
        out.push_str(&format!("({})", label.as_deref().unwrap_or("no key")));
        note(&mut commands, name, label.is_some());
        rest = after;
    }
    out.push_str(rest);
    (out, commands)
}

impl Workbench {
    /// The help of the extension whose view or editor has the keyboard.
    pub(super) fn own_help(&self, w: &Window, cx: &App) -> Option<Own> {
        if let Some((id, title, text)) = self.view_help() {
            return Some(Own {
                id: id.to_owned(),
                title: title.to_owned(),
                text: text.to_owned(),
            });
        }
        if self.groups.is_inner(self.active) || self.focused_part(w, cx) != Some(Part::Editor) {
            return None;
        }
        let id = self.tabs.get(self.active)?.custom_editor()?;
        let kind = self.editor_types.iter().find(|kind| kind.id == id)?;
        Some(Own {
            id: id.to_owned(),
            title: kind.label.clone(),
            text: kind.help.clone()?,
        })
    }

    pub(super) fn own_help_text(&self, own: &Own, cx: &App) -> Help {
        let keys = self.key_names(cx.platform_info().os);
        let key = |id: &str| self.key_of(&keys, id, cx);
        let (text, commands) = fill(own.text.trim(), &key);
        self.with_end(Help { text, commands }, false, false, &key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_stand_in_brackets_behind_what_they_do() {
        let key = |id: &str| (id == "a.find").then(|| "Ctrl+F".to_owned());
        let (text, [with, without]) = fill(
            "# Rows\nFind<keybinding:a.find>, find <keybinding:a.find> or sort <keybinding:a.sort>.",
            &key,
        );
        assert_eq!(
            text,
            "# Rows\nFind (Ctrl+F), find (Ctrl+F) or sort (no key)."
        );
        assert_eq!(
            (with, without),
            (vec!["a.find".to_owned()], vec!["a.sort".to_owned()])
        );
    }

    #[test]
    fn a_mark_without_a_command_stays_as_it_is() {
        for text in [
            "a <keybinding:> b",
            "a <keybinding:b",
            "a <keybinding:b <i>",
        ] {
            assert_eq!(fill(text, &|_| Some("K".into())).0, text);
        }
    }

    #[test]
    fn a_help_that_was_open_is_known_in_the_next_window() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).unwrap().is_empty());
        store(dir.path(), "a.rows").unwrap();
        let both = store(dir.path(), "a.board").unwrap();
        assert_eq!(both, load(dir.path()).unwrap());
        assert_eq!(Vec::from_iter(both), ["a.board", "a.rows"]);
    }
}
