//! What is typed into Explorer: the name of an entry, or the start of a name
//! to go to.
use super::*;
use std::time::Instant;

/// Letters typed one after another within this time belong together.
const TOGETHER: Duration = Duration::from_millis(800);

pub(super) type Typed = Option<(String, Instant)>;

fn separator(c: char) -> bool {
    c == '/' || cfg!(windows) && c == '\\'
}

/// The folders and the name in `value`, and whether it names a folder.
/// `a/b.txt` creates `a` too, and `a/b/` always asks for a folder.
pub(super) fn parts(value: &str, folder: bool) -> Result<(Vec<&str>, bool)> {
    let value = value.trim_matches('\t');
    ensure!(!value.trim().is_empty(), "Type a file or folder name.");
    ensure!(
        !value.starts_with(separator),
        "A name cannot start with a slash."
    );
    let names: Vec<_> = value
        .split(separator)
        .filter(|name| !name.is_empty())
        .collect();
    for name in &names {
        operations::validate_name(name)?;
    }
    Ok((names, folder || value.ends_with(separator)))
}

/// A note about the name while it is being typed. The flag marks an error.
pub(in crate::workbench) fn note(edit: &Edit, value: &str) -> Option<(bool, String)> {
    if value.is_empty() {
        return None;
    }
    let names = match parts(value, edit.folder) {
        Ok((names, _)) => names,
        Err(error) => return Some((true, error.to_string())),
    };
    let base = if edit.rename {
        edit.path.parent()?
    } else {
        &edit.path
    };
    let to = base.join(names.iter().collect::<PathBuf>());
    // On a disk that ignores case, a rename may change only the case.
    let same = edit.rename
        && to.parent() == edit.path.parent()
        && name(&to).to_lowercase() == name(&edit.path).to_lowercase();
    if !same && to.symlink_metadata().is_ok() {
        return Some((
            true,
            format!(
                "“{}” already exists here. Choose another name.",
                names.join("/")
            ),
        ));
    }
    names
        .iter()
        .any(|name| name.trim() != *name)
        .then(|| (false, "The name starts or ends with a space.".to_owned()))
}

/// The next row whose name starts with the letters or, after the first
/// letter, contains them.
fn find(names: &[String], current: Option<usize>, letters: &str) -> Option<usize> {
    let letters = letters.to_lowercase();
    let single = letters.chars().nth(1).is_none();
    // A single letter goes on. More letters may still fit the same row.
    let start = current.map_or(0, |ix| ix + usize::from(single));
    (0..names.len())
        .map(|offset| (start + offset) % names.len())
        .find(|ix| {
            let name = names[*ix].to_lowercase();
            name.starts_with(&letters) || !single && name.contains(&letters)
        })
}

impl Workbench {
    /// F2 goes through the name without its extension, all of it, and the
    /// extension alone.
    pub(super) fn cycle_name_part(&mut self, folder: bool, cx: &mut Context<Self>) {
        self.explorer.input.update(cx, |input, cx| {
            let value = input.value();
            let Some(dot) = value.rfind('.').filter(|dot| !folder && *dot > 0) else {
                return;
            };
            let next = match input.selected_range() {
                range if range == (0..dot) => 0..value.len(),
                range if range == (0..value.len()) => dot + 1..value.len(),
                _ => 0..dot,
            };
            input.set_selected_range(next, cx);
        });
    }

    /// The keyboard went to another part of the window. A usable name counts.
    pub(in crate::workbench) fn leave_entry(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.explorer.edit.clone() else {
            return;
        };
        self.end_edit();
        cx.notify();
        let value = self.explorer.input.read(cx).value();
        if value.is_empty() || note(&edit, &value).is_some_and(|(error, _)| error) {
            return;
        }
        self.explorer.left = true;
        if let Err(error) = self.finish_entry(edit, &value, w, cx) {
            self.message("error", format!("{error:#}"), cx);
        }
    }

    pub(super) fn type_to_row(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let mods = event.keystroke.modifiers;
        let letters = event
            .keystroke
            .key_char
            .as_deref()
            .filter(|text| !text.chars().any(char::is_control));
        let (Some(letters), true) = (letters, self.expanded) else {
            return false;
        };
        if mods.control || mods.platform || mods.alt {
            return false;
        }
        let now = Instant::now();
        let mut typed = match self.explorer.typed.take() {
            Some((typed, at)) if now.duration_since(at) < TOGETHER => typed,
            _ => String::new(),
        };
        typed.push_str(letters);
        let rows = self.workspace.rows();
        let names: Vec<_> = rows
            .iter()
            .map(|row| {
                row.parts()
                    .map(|part| name(part))
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .collect();
        let cursor = self.explorer.selection.cursor.as_ref();
        let current = cursor.and_then(|path| self.workspace.position(path));
        if let Some(ix) = find(&names, current, &typed) {
            self.explorer
                .selection
                .select(&self.workspace, ix, false, false);
            self.tree_scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
            cx.notify();
        }
        self.explorer.typed = Some((typed, now));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_paths_name_folders_on_the_way() {
        assert_eq!(parts("a.txt", false).unwrap(), (vec!["a.txt"], false));
        assert_eq!(
            parts("a/b.txt", false).unwrap(),
            (vec!["a", "b.txt"], false)
        );
        assert_eq!(parts("\ta/b/", false).unwrap(), (vec!["a", "b"], true));
        assert_eq!(parts("a//b", true).unwrap(), (vec!["a", "b"], true));
        for bad in ["", " ", "/a", "a/../b", "."] {
            assert!(parts(bad, false).is_err(), "{bad}");
        }
        // Only Windows separates folders with a backslash.
        assert_eq!(parts("a\\b", false).is_ok(), cfg!(windows));
    }

    #[test]
    fn a_note_warns_before_the_name_is_used() -> Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("here.txt"), "")?;
        std::fs::create_dir(dir.path().join("lib"))?;
        let new = Edit {
            path: dir.path().to_owned(),
            folder: false,
            rename: false,
        };
        let error = |edit: &Edit, value: &str| note(edit, value).map(|(error, _)| error);
        for (value, expected) in [
            ("", None),
            ("free.txt", None),
            ("lib/free.txt", None),
            ("here.txt", Some(true)),
            ("lib", Some(true)),
            ("..", Some(true)),
            (" padded.txt", Some(false)),
        ] {
            assert_eq!(error(&new, value), expected, "{value}");
        }
        let rename = Edit {
            path: dir.path().join("here.txt"),
            folder: false,
            rename: true,
        };
        assert_eq!(error(&rename, "here.txt"), None);
        assert_eq!(error(&rename, "HERE.txt"), None);
        assert_eq!(error(&rename, "lib"), Some(true));
        Ok(())
    }

    #[test]
    fn letters_go_to_the_next_fitting_row() {
        let names = ["src/main", "sample.txt", "Same.txt", "main.rs"].map(String::from);
        assert_eq!(find(&names, None, "s"), Some(0));
        assert_eq!(find(&names, Some(0), "s"), Some(1));
        assert_eq!(find(&names, Some(2), "s"), Some(0));
        assert_eq!(find(&names, Some(1), "sam"), Some(1));
        assert_eq!(find(&names, Some(1), "same"), Some(2));
        assert_eq!(find(&names, None, "ma"), Some(0));
        assert_eq!(find(&names, None, "x"), None);
        assert_eq!(find(&[], None, "x"), None);
    }
}
