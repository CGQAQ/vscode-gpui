//! What the profile and the folder remember about the shelves.
use super::Shelf;
use crate::profile_lock::ProfileLock;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

const FILE: &str = "extension-shelves.json";

/// Names stay as they are, so that another version can add shelves.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Kept {
    /// What differs from the usual choice.
    hidden: BTreeMap<String, bool>,
    order: Vec<String>,
}

impl Kept {
    pub fn hidden(&self, shelf: Shelf) -> bool {
        let usual = shelf.hidden_at_first();
        self.hidden.get(shelf.id()).copied().unwrap_or(usual)
    }

    pub fn hide(&mut self, shelf: Shelf, hidden: bool) {
        self.hidden.insert(shelf.id().to_owned(), hidden);
    }

    /// All shelves, the way the user put them.
    fn order(&self) -> Vec<Shelf> {
        let mut order: Vec<_> = (self.order.iter())
            .filter_map(|id| Shelf::named(id))
            .collect();
        for (at, shelf) in Shelf::ALL.into_iter().enumerate() {
            if !order.contains(&shelf) {
                // A new one comes after its usual neighbour.
                let before = Shelf::ALL[..at].iter().rev();
                let slot = before.filter_map(|near| order.iter().position(|own| own == near));
                order.insert(slot.map(|at| at + 1).next().unwrap_or(0), shelf);
            }
        }
        order
    }

    pub fn place(&self, shelf: Shelf) -> usize {
        let order = self.order();
        order.iter().position(|own| *own == shelf).unwrap()
    }

    pub fn put(&mut self, shelf: Shelf, to: Shelf, after: bool) {
        let mut order = self.order();
        order.retain(|own| *own != shelf);
        let at = order.iter().position(|own| *own == to).unwrap();
        order.insert(at + usize::from(after), shelf);
        self.order = order.iter().map(|shelf| shelf.id().to_owned()).collect();
    }
}

pub(super) fn load(dir: &Path) -> Result<Kept> {
    match fs::File::open(dir.join(FILE)) {
        Ok(file) => Ok(crate::small_file::read(file)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default()),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn change(dir: &Path, change: impl Fn(&mut Kept)) -> Result<Kept> {
    fs::create_dir_all(dir)?;
    let lock = dir.join("extension-shelves.lock");
    let _lock = ProfileLock::acquire(lock, "The views of Extensions are busy")?;
    // Another window may have changed something else.
    let mut kept = load(dir)?;
    change(&mut kept);
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    crate::small_file::write(file.as_file_mut(), &kept)?;
    crate::document::replace(file, &dir.join(FILE))?;
    Ok(kept)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Shape {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    collapsed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Memory {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    shapes: BTreeMap<String, Shape>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
}

impl Memory {
    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty() && self.search.is_none()
    }

    fn shape(&self, shelf: Shelf) -> Shape {
        self.shapes.get(shelf.id()).copied().unwrap_or_default()
    }

    pub fn collapsed(&self, shelf: Shelf) -> bool {
        let usual = shelf.closed_at_first();
        self.shape(shelf).collapsed.unwrap_or(usual)
    }

    pub fn collapse(&mut self, shelf: Shelf, collapsed: bool) {
        let shape = self.shapes.entry(shelf.id().to_owned()).or_default();
        shape.collapsed = Some(collapsed);
    }

    pub fn share(&self, shelf: Shelf) -> Option<f32> {
        let size = self.shape(shelf).size;
        size.filter(|size| size.is_finite() && *size > 0.)
    }

    pub fn size(&mut self, shelf: Shelf, size: f32) {
        self.shapes.entry(shelf.id().to_owned()).or_default().size = Some(size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Shelf::*;

    #[test]
    fn two_windows_hide_and_move_different_shelves() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let first = load(dir.path())?;
        let shown = |kept: &Kept| Shelf::OWN.map(|shelf| !kept.hidden(shelf));
        assert_eq!(shown(&first), [true, true, true, false, false]);
        change(dir.path(), |kept| kept.hide(Enabled, false))?;
        change(dir.path(), |kept| kept.hide(Recommended, true))?;
        let next = change(dir.path(), |kept| kept.put(Recommended, Installed, false))?;
        assert_eq!(shown(&next), [true, true, false, true, false]);
        assert_eq!(next, load(dir.path())?);
        fs::write(dir.path().join(FILE), "[1]")?;
        assert!(load(dir.path()).is_err());
        assert!(change(dir.path(), |_| ()).is_err());
        Ok(())
    }

    #[test]
    fn the_order_survives_names_that_only_another_version_knows() {
        let mut kept = Kept::default();
        assert_eq!(kept.order(), Shelf::ALL);
        kept.put(Installed, Recommended, true);
        assert!(kept.place(Recommended) < kept.place(Installed));
        assert!(kept.place(Installed) < kept.place(Enabled));
        kept.order = ["some.other", Disabled.id(), Installed.id()]
            .map(String::from)
            .into();
        let order = kept.order();
        assert_eq!(order.len(), Shelf::ALL.len());
        assert_eq!(order[0], Disabled);
        assert!(kept.place(Installed) < kept.place(Session));
        assert!(kept.place(Session) < kept.place(Popular));
    }

    #[test]
    fn the_folder_keeps_sizes_closed_shelves_and_the_search() -> Result<()> {
        let mut memory = Memory::default();
        assert!(memory.is_empty() && memory.collapsed(Popular) && !memory.collapsed(Installed));
        memory.collapse(Installed, true);
        memory.size(Recommended, 130.);
        memory.search = Some("@installed git".into());
        let saved: Memory = serde_json::from_str(&serde_json::to_string(&memory)?)?;
        assert_eq!(saved, memory);
        assert!(saved.collapsed(Installed));
        assert_eq!(saved.share(Recommended), Some(130.));
        memory.size(Recommended, f32::NAN);
        assert_eq!(memory.share(Recommended), None);
        assert_eq!(serde_json::from_str::<Memory>("{}")?, Memory::default());
        Ok(())
    }
}
