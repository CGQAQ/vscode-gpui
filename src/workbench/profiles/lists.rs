//! The lists that ask for a profile.
use super::*;
use crate::workbench::locale::say;
use std::collections::BTreeSet;

/// What happens to the chosen profiles.
enum Then {
    Switch,
    Window,
    Delete(BTreeSet<usize>),
    /// The folder gets the profile.
    Folder(Entry),
}

pub(in crate::workbench) struct Menu {
    items: Vec<Held>,
    current: Option<usize>,
    then: Then,
}

impl Menu {
    fn new(items: Vec<Held>, current: &str, then: Then) -> Self {
        Self {
            current: items.iter().position(|held| held.profile.id == current),
            items,
            then,
        }
    }

    pub(super) fn switch(mut items: Vec<Held>, current: &str) -> Self {
        items.sort_by_key(|held| held.profile.name.to_lowercase());
        Self::new(items, current, Then::Switch)
    }

    pub(super) fn window(items: Vec<Held>) -> Self {
        Self::new(items, "", Then::Window)
    }

    pub(super) fn delete(items: Vec<Profile>, current: &str) -> Self {
        let items = items.into_iter().filter(|profile| !profile.is_default());
        let items = items.map(Held::from).collect();
        Self::new(items, current, Then::Delete(BTreeSet::new()))
    }

    pub(super) fn folder(items: Vec<Profile>, current: &str, folder: Entry) -> Self {
        let items = items.into_iter().map(Held::from).collect();
        Self::new(items, current, Then::Folder(folder))
    }

    pub fn prompt(&self) -> &'static str {
        match self.then {
            Then::Delete(_) => "Select Profiles to Delete",
            _ => "Select Profile",
        }
    }

    pub fn checked(&self) -> Option<&BTreeSet<usize>> {
        match &self.then {
            Then::Delete(checked) => Some(checked),
            _ => None,
        }
    }

    pub fn checked_mut(&mut self) -> Option<&mut BTreeSet<usize>> {
        match &mut self.then {
            Then::Delete(checked) => Some(checked),
            _ => None,
        }
    }

    /// Returns false for a list with one answer.
    pub fn toggle(&mut self, item: usize) -> bool {
        let Then::Delete(checked) = &mut self.then else {
            return false;
        };
        if !checked.remove(&item) {
            checked.insert(item);
        }
        true
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        for (ix, held) in self.items.iter().enumerate() {
            let here = self.current == Some(ix) && self.checked().is_some();
            add(
                ix,
                &held.profile.name,
                if here { say("Current") } else { "" },
            );
        }
    }

    /// The mark before a row.
    pub fn glyph(&self, item: usize) -> Option<&'static [u8]> {
        (self.current == Some(item) && self.checked().is_none()).then(|| icons::drawn('\u{eab2}'))
    }

    pub fn submit(
        self,
        item: Option<usize>,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        if let Then::Delete(checked) = self.then {
            let ids = checked.iter().filter_map(|&ix| self.items.get(ix));
            let ids: Vec<_> = ids.map(|held| held.profile.id.clone()).collect();
            if !ids.is_empty() {
                let result = app.delete_profiles(&ids, w, cx);
                app.profile_failed(result, cx);
            }
            return;
        }
        let Some(held) = item.and_then(|ix| self.items.get(ix)).cloned() else {
            return;
        };
        match self.then {
            Then::Switch => app.switch_profile(held, w, cx),
            Then::Window => app.window_with_profile(Ask::Id(held.profile.id), cx),
            Then::Folder(folder) => {
                let associate = |registry: &mut Registry| {
                    registry.associate(folder, &held.profile.id);
                    Ok(())
                };
                let result = app.edit_profiles(associate, w, cx);
                app.profile_failed(result, cx);
            }
            Then::Delete(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(menu: &Menu) -> Vec<String> {
        let mut rows = vec![];
        menu.choices(|_, title, detail| rows.push(format!("{title} {detail}").trim().into()));
        rows
    }

    #[test]
    fn lists_match_vs_code() {
        let rust = Profile::new("rust", None, Default::default());
        let all = vec![
            Profile::default(),
            Profile::new("Zig", None, Default::default()),
            rust.clone(),
        ];
        let held = || all.iter().cloned().map(Held::from).collect::<Vec<_>>();
        let menu = Menu::switch(held(), &rust.id);
        assert_eq!(menu.prompt(), "Select Profile");
        assert_eq!(rows(&menu), ["Default", "rust", "Zig"]);
        assert_eq!(
            (0..3)
                .map(|ix| menu.glyph(ix).is_some())
                .collect::<Vec<_>>(),
            [false, true, false]
        );
        assert_eq!(rows(&Menu::window(held())), ["Default", "Zig", "rust"]);

        let mut menu = Menu::delete(all.clone(), &rust.id);
        assert_eq!(menu.prompt(), "Select Profiles to Delete");
        assert_eq!(rows(&menu), ["Zig", "rust Current"]);
        assert!(menu.toggle(0) && menu.toggle(1) && menu.toggle(0));
        assert_eq!(menu.checked().unwrap().iter().collect::<Vec<_>>(), [&1]);
        assert!(menu.glyph(1).is_none());
        assert!(!Menu::window(held()).toggle(0));
    }
}
