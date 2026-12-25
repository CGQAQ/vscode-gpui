//! How the editors of a merge are placed, and whether one closes without a
//! question. All windows of a profile share it.
use super::*;
use anyhow::{Result, ensure};
use std::fs;

const FILE: &str = "merge-editor.json";
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Layout {
    /// The result is between both sides and not below them.
    pub columns: bool,
    pub show_base: bool,
    /// The base is above both sides and not between them. Columns always
    /// have it above.
    pub base_at_top: bool,
    /// Also mark changes that only one side has.
    pub show_non_conflicting_changes: bool,
    pub sizes: sizes::Sizes,
}

/// What the file has.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Stored {
    #[serde(flatten)]
    layout: Layout,
    /// Merges with conflicts close without a question.
    close_with_conflicts: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            columns: false,
            show_base: false,
            base_at_top: true,
            show_non_conflicting_changes: false,
            sizes: Default::default(),
        }
    }
}

impl Layout {
    /// What a command makes of it.
    pub fn after(mut self, id: &str) -> Self {
        let old = self;
        let mut base = |top: bool| {
            self.show_base = !self.show_base || self.base_at_top != top;
            self.base_at_top = top;
        };
        match id {
            commands::MIXED => self.columns = false,
            commands::COLUMNS => self.columns = true,
            commands::BASE => self.show_base = !self.show_base,
            commands::BASE_TOP => base(true),
            commands::BASE_CENTER => base(false),
            commands::ALL_CHANGES => {
                self.show_non_conflicting_changes = !self.show_non_conflicting_changes;
            }
            _ => {}
        }
        // The editors have other places.
        let places = |layout: Self| (layout.columns, layout.show_base, layout.center());
        if places(self) != places(old) {
            self.sizes = Default::default();
        }
        self
    }

    /// Whether the base is between both sides.
    pub fn center(self) -> bool {
        self.show_base && !self.base_at_top && !self.columns
    }

    pub fn rules(self) -> align::Rules {
        align::Rules {
            result: self.columns,
            base: self.center(),
            all: self.show_non_conflicting_changes,
        }
    }

    pub fn load() -> Self {
        settings::profile()
            .and_then(|dir| read(&dir))
            .unwrap_or_default()
            .layout
    }

    pub fn store(self) -> Result<()> {
        change(&settings::profile()?, |stored| stored.layout = self)
    }
}

pub(super) fn closes_with_conflicts() -> bool {
    let stored = settings::profile().and_then(|dir| read(&dir));
    stored.is_ok_and(|stored| stored.close_with_conflicts)
}

pub(super) fn close_with_conflicts(always: bool) -> Result<()> {
    let dir = settings::profile()?;
    if read(&dir).is_ok_and(|stored| stored.close_with_conflicts == always) {
        return Ok(());
    }
    change(&dir, |stored| stored.close_with_conflicts = always)
}

fn read(dir: &Path) -> Result<Stored> {
    match fs::File::open(dir.join(FILE)) {
        Ok(file) => {
            ensure!(
                file.metadata()?.len() <= MAX_BYTES,
                "The state of the merge editor is too large"
            );
            Ok(crate::small_file::read(file)?)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(error) => Err(error.into()),
    }
}

fn change(dir: &Path, change: impl FnOnce(&mut Stored)) -> Result<()> {
    fs::create_dir_all(dir)?;
    let _lock = crate::profile_lock::ProfileLock::acquire(
        dir.join("merge-editor.lock"),
        "The state of the merge editor is busy",
    )?;
    // A broken file starts anew.
    let mut state = read(dir).unwrap_or_default();
    change(&mut state);
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    crate::small_file::write(file.as_file_mut(), &state)?;
    document::replace(file, &dir.join(FILE))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_base_appears_where_a_command_wants_it() {
        let start = Layout::default();
        let top = start.after(commands::BASE_TOP);
        assert!(top.show_base && top.base_at_top && !top.center());
        let center = top.after(commands::BASE_CENTER);
        assert!(center.center() && center.rules().base);
        assert!(!center.after(commands::BASE_CENTER).show_base);
        assert_eq!(top.after(commands::BASE_TOP), start);
        // Columns have no place for it between the sides.
        let columns = center.after(commands::COLUMNS);
        assert!(columns.show_base && !columns.center() && columns.rules().result);
        assert_eq!(columns.after(commands::MIXED), center);
        assert!(!columns.after(commands::BASE).show_base);
    }

    #[test]
    fn the_layout_is_kept_and_a_broken_file_does_no_harm() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()).unwrap(), Stored::default());
        let layout = Layout::default()
            .after(commands::COLUMNS)
            .after(commands::ALL_CHANGES);
        change(dir.path(), |stored| stored.close_with_conflicts = true).unwrap();
        change(dir.path(), |stored| stored.layout = layout).unwrap();
        let stored = Stored {
            layout,
            close_with_conflicts: true,
        };
        assert_eq!(read(dir.path()).unwrap(), stored);
        fs::write(dir.path().join(FILE), r#"{"columns":true,"later":1}"#).unwrap();
        let part = read(dir.path()).unwrap();
        assert!(part.layout.columns && part.layout.base_at_top && !part.close_with_conflicts);
        fs::write(dir.path().join(FILE), "broken").unwrap();
        assert!(read(dir.path()).is_err());
        change(dir.path(), |stored| stored.layout = layout).unwrap();
        assert_eq!(read(dir.path()).unwrap().layout, layout);
    }
}
