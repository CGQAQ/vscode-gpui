//! Where the user put views and their containers. It belongs to the profile,
//! so every window has the same places.
use super::*;
use anyhow::Result;
use std::{fs, path::Path};

mod stored;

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
    /// Bars that have another order than the usual one.
    order: BTreeMap<Side, Vec<String>>,
    /// The same for the views in a container.
    sorted: BTreeMap<String, Vec<String>>,
    /// Containers without an icon or a name in their bar.
    unpinned: BTreeSet<String>,
    /// Containers that show no number.
    quiet: BTreeSet<String>,
}

/// Where something goes among the others.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) enum Spot {
    End,
    Before(String),
    After(String),
}

impl Spot {
    fn insert(&self, id: &str, list: &mut Vec<String>) {
        list.retain(|other| other != id);
        let find = |id: &String| list.iter().position(|other| other == id);
        let at = match self {
            Self::End => None,
            Self::Before(other) => find(other),
            Self::After(other) => find(other).map(|at| at + 1),
        };
        list.insert(at.unwrap_or(list.len()), id.to_owned());
    }
}

/// A saved order may miss something, for example the views of an extension
/// that is new. Each goes behind the one that usually precedes it.
fn arranged(saved: &[String], usual: &[String]) -> Vec<String> {
    let mut all = saved.to_vec();
    for (ix, id) in usual.iter().enumerate() {
        if !all.contains(id) {
            let before = ix.checked_sub(1).map(|ix| &usual[ix]);
            let at = all.iter().position(|other| Some(other) == before);
            all.insert(at.map_or(0, |at| at + 1), id.clone());
        }
    }
    all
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
    /// Whether everything is where it belongs.
    pub fn is_empty(&self) -> bool {
        self.containers.is_empty() && self.views.is_empty()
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
        for list in self.sorted.values_mut() {
            list.retain(|other| other != view);
        }
        // It joins the others at the end.
        if let Some(list) = self.sorted.get_mut(to) {
            list.push(view.to_owned());
        }
        // Nobody needs an empty container again.
        if let Some(before) = before.filter(|id| made(id))
            && !self.views.values().any(|id| *id == before)
        {
            self.containers.remove(&before);
            self.forget(&before);
        }
    }

    /// Where a container was among the others says nothing about another bar.
    pub fn unplace(&mut self, id: &str) {
        for list in self.order.values_mut() {
            list.retain(|other| other != id);
        }
        self.unpinned.remove(id);
    }

    fn forget(&mut self, id: &str) {
        self.unplace(id);
        self.sorted.remove(id);
        self.quiet.remove(id);
    }

    /// Give a container its place in a bar. `usual` is the order that the bar
    /// has without anybody's choice.
    pub fn put(&mut self, id: &str, side: Side, spot: &Spot, usual: &[String]) {
        self.unplace(id);
        let list = self.order.entry(side).or_default();
        *list = arranged(list, usual);
        spot.insert(id, list);
    }

    /// Sort a container into a bar by its number. One without a number goes to
    /// the end.
    pub fn enter(
        &mut self,
        id: &str,
        side: Side,
        usual: &[String],
        ranks: &BTreeMap<String, usize>,
    ) {
        let list = arranged(self.order.get(&side).map_or(&[], Vec::as_slice), usual);
        let after = |own: &usize| {
            let mut others = list.iter().filter(|other| *other != id);
            others.find(|other| ranks.get(*other).is_none_or(|rank| rank >= own))
        };
        let spot = match ranks.get(id).and_then(after) {
            Some(other) => Spot::Before(other.clone()),
            None => Spot::End,
        };
        self.put(id, side, &spot, usual);
    }

    /// The same for a view in its container. `now` is the order of its views.
    pub fn sort(&mut self, view: &str, container: &str, spot: &Spot, now: &[String]) {
        let list = self.sorted.entry(container.to_owned()).or_default();
        *list = arranged(list, now);
        spot.insert(view, list);
    }

    /// The containers of a bar in the order that someone chose.
    pub fn in_bar(&self, side: Side, usual: Vec<String>) -> Vec<String> {
        Self::in_order(self.order.get(&side), usual)
    }

    /// The views of a container in the order that someone chose.
    pub fn in_stack(&self, container: &str, usual: Vec<String>) -> Vec<String> {
        Self::in_order(self.sorted.get(container), usual)
    }

    fn in_order(saved: Option<&Vec<String>>, usual: Vec<String>) -> Vec<String> {
        let Some(saved) = saved else { return usual };
        let mut all = arranged(saved, &usual);
        all.retain(|id| usual.contains(id));
        all
    }

    pub fn pinned(&self, container: &str) -> bool {
        !self.unpinned.contains(container)
    }

    pub fn pin(&mut self, container: &str, pinned: bool) {
        match pinned {
            true => self.unpinned.remove(container),
            false => self.unpinned.insert(container.to_owned()),
        };
    }

    /// Whether a container shows a number.
    pub fn counts(&self, container: &str) -> bool {
        !self.quiet.contains(container)
    }

    pub fn toggle_count(&mut self, container: &str) {
        if !self.quiet.remove(container) {
            self.quiet.insert(container.to_owned());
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

    /// Everything returns to its place. As in VS Code, this is not about the
    /// order, or about what someone has hidden.
    pub fn clear(&mut self) {
        for id in std::mem::take(&mut self.containers).keys() {
            match made(id) {
                true => self.forget(id),
                false => self.unplace(id),
            }
        }
        for view in std::mem::take(&mut self.views).keys() {
            for list in self.sorted.values_mut() {
                list.retain(|other| other != view);
            }
        }
    }

    /// Nothing if nobody has moved anything yet.
    pub fn load(dir: &Path) -> Result<Option<Self>> {
        match fs::File::open(dir.join(FILE)) {
            Ok(file) => Ok(Some(crate::small_file::read(file)?)),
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
        crate::small_file::write(file.as_file_mut(), &places)?;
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

    fn names<const N: usize>(names: [&str; N]) -> Vec<String> {
        names.map(str::to_owned).to_vec()
    }

    #[test]
    fn something_new_follows_the_one_that_usually_precedes_it() {
        let saved = names(["c", "gone", "a"]);
        let usual = names(["first", "a", "new", "newer", "c", "last"]);
        let all = ["first", "c", "last", "gone", "a", "new", "newer"];
        assert_eq!(arranged(&saved, &usual), all);
        assert_eq!(arranged(&[], &usual), usual);
        assert!(arranged(&[], &[]).is_empty());
    }

    #[test]
    fn a_bar_keeps_its_order_and_what_is_hidden() {
        let usual = || names(["files", "search", "tests"]);
        let mut places = Places::default();
        let side = Side::Primary;
        assert_eq!(places.in_bar(side, usual()), usual());
        places.pin("tests", false);
        places.put("tests", side, &Spot::Before("files".into()), &usual());
        // Something that moves gets its icon back.
        assert!(places.pinned("tests"));
        assert_eq!(places.in_bar(side, usual()), ["tests", "files", "search"]);
        places.put("tests", side, &Spot::After("files".into()), &usual());
        assert_eq!(places.in_bar(side, usual()), ["files", "tests", "search"]);
        places.put("tests", side, &Spot::After("gone".into()), &usual());
        assert_eq!(places.in_bar(side, usual()), usual());
        places.put("files", side, &Spot::End, &usual());
        // Another bar has its own order.
        assert_eq!(places.in_bar(Side::Panel, usual()), usual());
        places.pin("search", false);
        places.toggle_count("search");
        assert!(places.is_empty());
        places.move_container("files", Side::Panel, side);
        places.put("files", Side::Panel, &Spot::End, &names(["output"]));
        assert_eq!(
            places.in_bar(side, names(["search", "tests"])),
            ["search", "tests"]
        );
        places.clear();
        assert_eq!(places.in_bar(side, usual()), usual());
        assert!(!places.pinned("search") && !places.counts("search"));
        places.toggle_count("search");
        assert!(places.counts("search"));
    }

    #[test]
    fn a_container_enters_a_bar_by_its_number() {
        let ranks = ["problems", "files", "output", "search", "box"];
        let ranks = ranks.iter().zip([0, 0, 1, 1, 6]);
        let ranks = ranks.map(|(id, rank)| (id.to_string(), rank)).collect();
        let usual = names(["problems", "output", "box"]);
        let mut places = Places::default();
        for id in ["made", "search", "files"] {
            places.enter(id, Side::Panel, &usual, &ranks);
        }
        let now = names(["problems", "output", "box", "made", "search", "files"]);
        let bar = places.in_bar(Side::Panel, now.clone());
        assert_eq!(
            bar,
            ["files", "problems", "search", "output", "box", "made"]
        );
        // Someone may have changed the order. It enters before the first one
        // that has no lower number.
        places.put("made", Side::Panel, &Spot::Before("problems".into()), &bar);
        places.enter("search", Side::Panel, &usual, &ranks);
        assert_eq!(
            places.in_bar(Side::Panel, now),
            ["files", "search", "made", "problems", "output", "box"]
        );
    }

    #[test]
    fn views_keep_their_order_until_they_leave() {
        let usual = || names(["one", "two", "three"]);
        let mut places = Places::default();
        places.sort("three", "box", &Spot::Before("two".into()), &usual());
        assert_eq!(places.in_stack("box", usual()), ["one", "three", "two"]);
        places.move_view("three", "other", "box");
        places.move_view("three", "box", "box");
        assert_eq!(places.in_stack("box", usual()), usual());
        let made = places.make(Side::Panel);
        places.move_view("one", &made, "box");
        places.sort("one", &made, &Spot::End, &names(["one"]));
        places.put(&made, Side::Panel, &Spot::End, &names([&made]));
        places.toggle_count(&made);
        places.clear();
        let kept = Places {
            sorted: [("box".to_owned(), names(["two", "three"]))].into(),
            order: [(Side::Panel, vec![])].into(),
            ..Default::default()
        };
        assert_eq!(places, kept);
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
