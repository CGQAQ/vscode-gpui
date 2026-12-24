//! What extensions add to the menu bar: ways to share something in the menu
//! File, and ways to copy something in the menu Edit.
use super::*;
use gpui::{Menu, MenuItem};

/// The keyboard is in no text. This is how VS Code reads conditions there.
const NOWHERE: u16 = 3;

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct BarCommand(String);

#[derive(Clone, Debug, PartialEq)]
enum Line {
    Separator,
    Command {
        title: String,
        id: String,
        enabled: bool,
    },
    Menu(String, Vec<Line>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Added {
    share: Vec<Line>,
    copy: Vec<Line>,
}

fn lines(entries: &[MenuEntry], mask: u32) -> Vec<Line> {
    let mut lines = vec![];
    let mut group = None;
    for entry in entries.iter().filter(|entry| entry.visible & mask != 0) {
        let line = match &entry.id {
            Some(id) => Line::Command {
                title: entry.title.clone(),
                id: id.clone(),
                enabled: entry.enabled & mask != 0,
            },
            None => match self::lines(&entry.children, mask) {
                inner if inner.is_empty() => continue,
                inner => Line::Menu(entry.title.clone(), inner),
            },
        };
        if group.is_some_and(|group| group != entry.group.as_str()) {
            lines.push(Line::Separator);
        }
        group = Some(entry.group.as_str());
        lines.push(line);
    }
    lines
}

fn menu(title: String, lines: &[Line]) -> MenuItem {
    let items = lines.iter().map(|line| match line {
        Line::Separator => MenuItem::separator(),
        Line::Command { title, id, enabled } => {
            MenuItem::action(title.clone(), BarCommand(id.clone())).disabled(!enabled)
        }
        Line::Menu(title, lines) => menu(title.clone(), lines),
    });
    MenuItem::submenu(Menu::new(title).items(items))
}

impl Added {
    /// Below "Save All" in the menu File.
    pub(in crate::workbench) fn share(&self) -> Option<MenuItem> {
        (!self.share.is_empty()).then(|| menu(say("Share").into(), &self.share))
    }

    /// Below "Copy" in the menu Edit.
    pub(in crate::workbench) fn copy(&self) -> Option<MenuItem> {
        (!self.copy.is_empty()).then(|| menu(say("Copy As").into(), &self.copy))
    }
}

impl Workbench {
    /// What extensions have in the menu bar for the active editor.
    pub(in crate::workbench) fn sync_menu_bar(&mut self, w: &Window, cx: &mut Context<Self>) {
        let added = match self.contributions.menus() {
            None => Added::default(),
            Some(menus) => match self.menu_mask(NOWHERE, cx) {
                // The extensions have not answered for this editor yet.
                0 => return,
                mask => Added {
                    share: lines(&menus.bar.share, mask),
                    copy: lines(&menus.bar.copy, mask),
                },
            },
        };
        if !cfg!(target_os = "macos") {
            self.menu_bar.add(added);
        } else if w.is_window_active() {
            // All windows have the same menus, at the top of the screen.
            main_menu::add(added, cx);
        }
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
    use gpui::{OwnedMenu, OwnedMenuItem};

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
        let added = Added {
            share: lines(&share, 2),
            copy: vec![],
        };
        for mac in [false, true] {
            let menus = main_menu::menus(mac, &added).into_iter().map(Menu::owned);
            let menus: Vec<_> = menus.collect();
            let find = |name: &str| names(menus.iter().find(|menu| menu.name == name).unwrap());
            let file = find("File");
            let at = file.iter().position(|name| name == "Save All").unwrap();
            assert_eq!(file[at + 1], "-");
            assert_eq!(
                file[at + 2],
                r#"Share["Copy Link", "-", "More[\"Send (off)\"]"]"#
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
        let added = Added {
            share: lines(&copy, 1),
            copy: lines(&copy, 8),
        };
        let menus = main_menu::menus(false, &added).into_iter().map(Menu::owned);
        let menus: Vec<_> = menus.collect();
        let edit = names(menus.iter().find(|menu| menu.name == "Edit").unwrap());
        let at = edit.iter().position(|name| name == "Copy").unwrap();
        assert_eq!(
            edit[at + 1..at + 3],
            [r#"Copy As["Copy as HTML"]"#, "Paste"]
        );
        let file = names(menus.iter().find(|menu| menu.name == "File").unwrap());
        assert!(!file.iter().any(|name| name.starts_with("Share")));
    }
}
