//! What extensions add to the rows of Git, which has no provider in the host.
use super::*;
use menus::MenuSpot;

impl Workbench {
    fn git_spot(&self, key: &Key) -> Option<MenuSpot> {
        let (place, path) = match key {
            Key::Group(_) => ("scm/resourceGroup/context", Path::new("")),
            Key::Folder(_, path) => ("scm/resourceFolder/context", &**path),
            Key::File(_, path) => ("scm/resourceState/context", &**path),
            Key::Repository | Key::Message(_) => return None,
        };
        let group = key.group();
        let mut spot = MenuSpot::new(place, Some(group), Value::Null);
        if self.scm.active.is_some() || self.spot_entries(&spot).is_empty() {
            return None;
        }
        let changes = self.changes_in(group, path);
        let files = changes
            .map(|change| json!({"path":change.path, "from":change.from, "status":change.status}));
        let files: Vec<_> = files.collect();
        spot.target = json!({"group":group, "files":files});
        Some(spot)
    }

    pub(super) fn add_to_row(&self, menu: NativeMenu, key: &Key) -> NativeMenu {
        match self.git_spot(key) {
            Some(spot) => self.spot_menu(menu, &spot),
            None => menu,
        }
    }

    pub(super) fn added_buttons(
        &self,
        key: &Key,
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let spot = self.git_spot(key);
        spot.map_or_else(Vec::new, |spot| {
            self.spot_buttons(&spot, "change", shown, cx)
        })
    }

    /// The menu of the view and that of a repository.
    pub(super) fn add_to_repository(
        &self,
        menu: NativeMenu,
        place: &'static str,
        root: &Path,
    ) -> NativeMenu {
        let spot = MenuSpot::new(place, Some(0), json!({"root":root}));
        self.spot_menu(menu, &spot)
    }

    pub(super) fn repository_added(
        &self,
        root: &Path,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let spot = MenuSpot::new("scm/repository", Some(0), json!({"root":root}));
        self.spot_buttons(&spot, "repository", false, cx)
    }
}
