//! Where the user put views and their containers. It belongs to the profile,
//! so every window has the same places.
use super::*;
use anyhow::Result;
use std::{fs, path::Path};

const FILE: &str = "view-places.json";
/// Containers that someone made by moving a view to a place of its own.
const MADE: &str = "workbench.views.service.";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Places {
    /// Containers that are not where they belong, and those that were made.
    containers: BTreeMap<String, Side>,
    /// Views in another container than their own.
    views: BTreeMap<String, String>,
}

fn made(container: &str) -> bool {
    container.starts_with(MADE)
}

fn part(side: Side) -> &'static str {
    match side {
        Side::Primary => "sidebar",
        Side::Secondary => "auxiliarybar",
        Side::Panel => "panel",
    }
}

impl Places {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn side(&self, container: &str) -> Option<Side> {
        self.containers.get(container).copied()
    }

    pub fn container(&self, view: &str) -> Option<&String> {
        self.views.get(view)
    }

    /// Containers that were made, in the order of their names.
    pub fn made(&self) -> impl Iterator<Item = &String> {
        self.containers.keys().filter(|id| made(id))
    }

    pub fn is_made(&self, container: &str) -> bool {
        made(container) && self.containers.contains_key(container)
    }

    /// `usual` is where the container belongs.
    pub fn move_container(&mut self, id: &str, to: Side, usual: Side) {
        if to == usual && !made(id) {
            self.containers.remove(id);
        } else {
            self.containers.insert(id.to_owned(), to);
        }
    }

    /// `own` is the container that the view comes from.
    pub fn move_view(&mut self, view: &str, to: &str, own: &str) {
        let before = match to == own {
            true => self.views.remove(view),
            false => self.views.insert(view.to_owned(), to.to_owned()),
        };
        // Nobody needs an empty container again.
        if let Some(before) = before.filter(|id| made(id))
            && !self.views.values().any(|id| *id == before)
        {
            self.containers.remove(&before);
        }
    }

    /// A new container for a view that goes to a place of its own.
    pub fn make(&mut self, side: Side) -> String {
        let id = (1..)
            .map(|number| format!("{MADE}{}.{number}", part(side)))
            .find(|id| {
                !self.containers.contains_key(id) && !self.views.values().any(|other| other == id)
            })
            .unwrap_or_default();
        self.containers.insert(id.clone(), side);
        id
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Nothing if nobody has moved anything yet.
    pub fn load(dir: &Path) -> Result<Option<Self>> {
        match fs::File::open(dir.join(FILE)) {
            Ok(file) => Ok(Some(serde_json::from_reader(file)?)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Another window may have moved something else since.
    pub fn change(dir: &Path, change: impl FnOnce(&mut Self)) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let _lock = crate::profile_lock::ProfileLock::acquire(
            dir.join("view-places.lock"),
            "The places of views are busy",
        )?;
        let mut places = Self::load(dir)?.unwrap_or_default();
        change(&mut places);
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(file.as_file_mut(), &places)?;
        crate::document::replace(file, &dir.join(FILE))?;
        Ok(places)
    }
}

impl Workbench {
    /// Move something in this window, in the profile and in the other windows.
    pub(super) fn change_places(
        &mut self,
        change: impl Fn(&mut Places),
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let saved = settings::profile().and_then(|dir| Places::change(&dir, &change));
        let places = match saved {
            Ok(places) => places,
            Err(error) => {
                self.message("error", format!("The place was not saved: {error:#}"), cx);
                let mut places = self.view_locations.places.clone();
                change(&mut places);
                places
            }
        };
        self.rearrange(|layout| layout.places = places.clone(), w, cx);
        let this = cx.entity_id();
        cx.defer(move |cx| {
            for (window, other) in windows::others(this, cx) {
                let _ = window.update(cx, |_, w, cx| {
                    let _ = other.update(cx, |app, cx| {
                        app.rearrange(|layout| layout.places = places.clone(), w, cx);
                        app.load_views();
                        app.sync_panels();
                    });
                });
            }
        });
    }

    /// What a window does that starts now.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn reload_places(&mut self, w: &Window, cx: &mut Context<Self>) {
        let places = Places::load(&settings::profile().unwrap()).unwrap();
        self.rearrange(|layout| layout.places = places.unwrap(), w, cx);
    }

    /// Earlier versions kept the places in each workspace. The first one that
    /// opens gives them to the profile.
    pub(super) fn adopt_places(&mut self, snapshot: &mut Snapshot) {
        let containers = std::mem::take(&mut snapshot.native.moved);
        let views = std::mem::take(&mut snapshot.moved);
        if containers.is_empty() && views.is_empty() {
            return;
        }
        let Ok(dir) = settings::profile() else { return };
        if !matches!(Places::load(&dir), Ok(None)) {
            return;
        }
        let adopted = Places::change(&dir, |places| {
            for kind in &containers {
                places.move_container(kind.container(), Side::Secondary, Side::Primary);
            }
            for view in &views {
                let to = places.make(view.side);
                places.move_view(&view.key.id, &to, "");
            }
        });
        if let Ok(places) = adopted {
            self.view_locations.places = places;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_containers_go_with_their_last_view() {
        let mut places = Places::default();
        let first = places.make(Side::Panel);
        places.move_view("one", &first, "box");
        places.move_view("two", &first, "box");
        let second = places.make(Side::Panel);
        assert_ne!(first, second);
        places.move_view("three", &second, "box");
        assert_eq!(places.made().count(), 2);
        places.move_view("one", "box", "box");
        assert!(places.container("one").is_none() && places.is_made(&first));
        places.move_view("two", &second, "box");
        assert!(!places.is_made(&first));
        assert_eq!(places.side(&second), Some(Side::Panel));
        // Such a container has no other place where it belongs.
        places.move_container(&second, Side::Primary, Side::Primary);
        assert_eq!(places.side(&second), Some(Side::Primary));
        places.move_view("two", "box", "box");
        places.move_view("three", "box", "box");
        assert!(places.is_empty());
    }

    #[test]
    fn a_container_that_returns_needs_no_place() {
        let mut places = Places::default();
        places.move_container("box", Side::Panel, Side::Primary);
        assert_eq!(places.side("box"), Some(Side::Panel));
        places.move_container("box", Side::Primary, Side::Primary);
        assert!(places.is_empty());
    }

    #[test]
    fn two_windows_keep_what_the_other_one_moved() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert_eq!(Places::load(dir.path())?, None);
        let panel =
            |id| move |places: &mut Places| places.move_container(id, Side::Panel, Side::Primary);
        Places::change(dir.path(), panel("one"))?;
        let places = Places::change(dir.path(), panel("two"))?;
        assert_eq!(places.side("one"), Some(Side::Panel));
        assert_eq!(Places::load(dir.path())?, Some(places));
        Places::change(dir.path(), Places::clear)?;
        assert_eq!(Places::load(dir.path())?, Some(Places::default()));
        fs::write(dir.path().join(FILE), "{")?;
        assert!(Places::change(dir.path(), panel("one")).is_err());
        Ok(())
    }
}
