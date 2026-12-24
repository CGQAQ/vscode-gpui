//! What extensions add to the menu bar: ways to share something in the menu
//! File, and ways to copy something in the menu Edit.
use super::{items::Facts, *};

/// The keyboard is in no text. This is how VS Code reads conditions there.
const NOWHERE: u16 = 3;

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct BarCommand(pub(super) String);

impl Workbench {
    /// What extensions have in the menu bar for the active editor.
    pub(in crate::workbench) fn add_to_bar<'a>(&'a self, facts: &mut Facts<'a>, cx: &App) {
        if let Some(menus) = self.contributions.menus() {
            let mask = self.menu_mask(NOWHERE, cx);
            facts.extend("MenubarShare", &menus.bar.share, mask);
            facts.extend("MenubarCopy", &menus.bar.copy, mask);
        }
    }

    /// Whether the extensions have answered for this editor.
    pub(in crate::workbench) fn bar_is_known(&self, cx: &App) -> bool {
        self.contributions.menus().is_none() || self.menu_mask(NOWHERE, cx) != 0
    }

    pub(in crate::workbench) fn run_bar_command(
        &mut self,
        BarCommand(id): &BarCommand,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.invoke_binding(id, None, None, w, cx);
    }

    /// The keys that run a command of an extension in the menu bar.
    pub(in crate::workbench) fn keys_in_bar(&self, action: &dyn gpui::Action) -> Option<String> {
        let BarCommand(id) = action.as_any().downcast_ref()?;
        let keys = self.contributions.shortcut(id, u32::MAX);
        Some(keys.unwrap_or_default().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Menu, OwnedMenu, OwnedMenuItem};

    fn names(menu: &OwnedMenu) -> Vec<String> {
        let name = |item: &OwnedMenuItem| match item {
            OwnedMenuItem::Separator => "-".to_owned(),
            OwnedMenuItem::Action { name, disabled, .. } => {
                format!("{name}{}", if *disabled { " (off)" } else { "" })
            }
            OwnedMenuItem::Submenu(menu) => format!("{}{:?}", menu.name, names(menu)),
            OwnedMenuItem::SystemMenu(_) => "system".to_owned(),
        };
        menu.items.iter().map(name).collect()
    }

    fn entries(json: Value) -> Vec<MenuEntry> {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn menus_of_extensions_are_inside_file_and_edit() {
        let all = u32::MAX;
        let share = entries(json!([
            {"id":"a.link", "title":"Copy Link", "visible":all, "enabled":all, "group":"0"},
            {"id":"a.hidden", "title":"Hidden", "visible":1, "enabled":all, "group":"0"},
            {"title":"Empty", "visible":all, "enabled":0, "group":"1", "children":[
                {"id":"a.first", "title":"First", "visible":1, "enabled":all, "group":""}
            ]},
            {"title":"More", "visible":all, "enabled":0, "group":"1", "children":[
                {"id":"a.off", "title":"Send", "visible":all, "enabled":1, "group":""}
            ]}
        ]));
        let mut facts = Facts::default().with([(items::PROFILE, "Default".into())]);
        facts.extend("MenubarShare", &share, 2);
        for mac in [false, true] {
            let menus = main_menu::menus(mac, &facts).into_iter().map(Menu::owned);
            let menus: Vec<_> = menus.collect();
            let find = |name: &str| names(menus.iter().find(|menu| menu.name == name).unwrap());
            let file = find("File");
            let at = file
                .iter()
                .position(|name| name.starts_with("Save All"))
                .unwrap();
            assert_eq!(file[at + 1], "-");
            assert_eq!(
                file[at + 2],
                r#"Share["Copy Link", "-", "More[\"Send (off)\"]", "-", "Export Profile (Default)…"]"#
            );
            assert_eq!(file[at + 3..at + 5], ["-", "Auto Save"]);
            assert!(!find("Edit").iter().any(|name| name.starts_with("Copy As")));
        }
    }

    #[test]
    fn ways_to_copy_are_below_copy() {
        let copy = entries(json!([
            {"id":"a.html", "title":"Copy as HTML", "visible":8, "enabled":8, "group":""}
        ]));
        let edit = |mask| {
            let mut facts = Facts::default();
            facts.extend("MenubarCopy", &copy, mask);
            let mut menus = main_menu::menus(false, &facts).into_iter().map(Menu::owned);
            names(&menus.find(|menu| menu.name == "Edit").unwrap())
        };
        assert!(!edit(1).iter().any(|name| name.starts_with("Copy As")));
        let edit = edit(8);
        let at = edit.iter().position(|name| name == "Copy").unwrap();
        assert_eq!(
            edit[at + 1..at + 3],
            [r#"Copy As["Copy as HTML"]"#, "Paste"]
        );
    }
}
