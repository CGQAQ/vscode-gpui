//! The application menus, as `menus/table.txt` has them. macOS draws them
//! itself. Other systems get the menu bar in `view/menu_bar.rs`.
use super::*;
use frame::{
    on_top::{self, TOGGLE},
    tabs,
};
use gpui::{App, Menu, MenuItem};
use menus::items::{Facts, Items, PROFILE, Row};

/// The menus with their names in the table.
const BAR: [(&str, &str); 8] = [
    ("File", "MenubarFileMenu"),
    ("Edit", "MenubarEditMenu"),
    ("Selection", "MenubarSelectionMenu"),
    ("View", "MenubarViewMenu"),
    ("Go", "MenubarGoMenu"),
    ("Run", "MenubarDebugMenu"),
    ("Terminal", "MenubarTerminalMenu"),
    ("Help", "MenubarHelpMenu"),
];
/// So many folders and so many files are in Open Recent.
const RECENT: usize = 10;

/// What the user picks from a list in a menu.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) enum Listed {
    Recent(recent::Entry),
    Profile(String),
    Window(String),
}

// What macOS does for every app, if its menus ask for it.
gpui::actions!(
    mac,
    [Hide, HideOthers, ShowAll, Minimize, Zoom, BringAllToFront]
);

pub fn bind_mac(cx: &mut App) {
    cx.bind_keys([
        gpui::KeyBinding::new("cmd-h", Hide, None),
        gpui::KeyBinding::new("cmd-alt-h", HideOthers, None),
        gpui::KeyBinding::new("cmd-m", Minimize, None),
    ]);
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| in_front(cx, |w| w.minimize_window()));
    cx.on_action(|_: &Zoom, cx| in_front(cx, |w| w.zoom_window()));
    #[cfg(target_os = "macos")]
    cx.on_action(|_: &BringAllToFront, cx| {
        cx.spawn(async |_| frame::cocoa::all_to_front()).detach();
    });
}

/// The window can still be busy with the key.
fn in_front(cx: &mut App, act: fn(&Window)) {
    cx.defer(move |cx| {
        if let Some(window) = cx.active_window() {
            let _ = window.update(cx, |_, w, _| act(w));
        }
    });
}

fn item(title: &'static str, id: &'static str) -> MenuItem {
    MenuItem::action(say(title), Cmd(id))
}

fn line() -> MenuItem {
    MenuItem::separator()
}

/// What a menu of the table has now.
fn rows(name: &str, facts: &Facts) -> Vec<MenuItem> {
    let act = |id| Some(menus::user::input_action(id).unwrap_or_else(|| Box::new(Cmd(id))));
    Items::of(name, facts, &act).bar()
}

pub(super) fn menus(mac: bool, facts: &Facts) -> Vec<Menu> {
    let mut menus = vec![];
    if mac {
        let mut items = vec![item("About Code GPUI", frame::ABOUT)];
        items.extend(update_step());
        let settings = Menu::new(say("Preferences")).items(rows("MenubarPreferencesMenu", facts));
        items.extend([
            line(),
            MenuItem::submenu(settings),
            line(),
            MenuItem::os_submenu(say("Services"), gpui::SystemMenuType::Services),
            line(),
            MenuItem::action(say("Hide Code GPUI"), Hide),
            MenuItem::action(say("Hide Others"), HideOthers),
            MenuItem::action(say("Show All"), ShowAll),
            line(),
            item("Quit Code GPUI", windows::QUIT),
        ]);
        menus.push(Menu::new("Code GPUI").items(items));
    }
    for (title, name) in BAR {
        if mac && title == "Help" {
            // The system adds the windows, if the menu has this name, and most
            // commands for tabs.
            let mut items = vec![
                MenuItem::action(say("Minimize"), Minimize),
                MenuItem::action(say("Zoom"), Zoom),
                item("Always on Top", TOGGLE).checked(facts.on.contains(&TOGGLE)),
                line(),
                item("Switch Window…", windows::SWITCH),
            ];
            if !tabs::hidden(tabs::NEW) {
                items.push(item("New Tab", tabs::NEW));
            }
            items.extend([
                line(),
                MenuItem::action(say("Bring All to Front"), BringAllToFront),
            ]);
            menus.push(Menu::new(locale::menu("Window")).items(items));
        }
        menus.push(Menu::new(locale::menu(title)).items(rows(name, facts)));
    }
    menus
}

/// What comes next for a new version.
fn update_step() -> Option<MenuItem> {
    let (title, id, runs) = updates::menu_step()?;
    Some(item(title, id).disabled(!runs))
}

/// The menus before a window can say more.
pub fn publish(cx: &mut App) {
    // The next window that is drawn on macOS says what they have.
    cx.set_global(Drawn(String::new()));
    cx.set_menus(menus(cfg!(target_os = "macos"), &Facts::default()));
}

/// What the menus of macOS show, to change them only if they have to.
struct Drawn(String);
impl gpui::Global for Drawn {}

fn words(items: &[MenuItem], text: &mut String) {
    for item in items {
        match item {
            MenuItem::Action {
                name,
                checked,
                disabled,
                ..
            } => *text += &format!("{name}\t{checked}\t{disabled}\n"),
            MenuItem::Submenu(menu) => {
                *text += &format!("{}\n", menu.name);
                words(&menu.items, text);
            }
            _ => text.push('\n'),
        }
    }
}

impl Workbench {
    pub(super) fn bar_facts(&self, w: &Window, cx: &App) -> Facts<'_> {
        let profiles = self.profile_names(cx);
        let own = profiles.iter().find(|(_, _, own)| *own);
        let name = own.map_or(String::new(), |(_, name, _)| name.clone());
        let mut facts =
            (self.facts(self.binding_focus(w, cx), w, cx)).with([(PROFILE, name.into())]);
        let row = |group, order: usize, title: String, does: Listed| Row {
            place: (group, order as f64),
            title: title.into(),
            action: Box::new(does),
            enabled: true,
            checked: false,
        };
        self.add_to_bar(&mut facts, cx);
        if on_top::now(w) {
            facts.on.push(TOGGLE);
        }
        let recent = recent::known(cx);
        for (group, files) in [("2_folders", false), ("3_files", true)] {
            let entries = recent.iter().enumerate();
            let entries = entries
                .filter(|(_, entry)| matches!(entry, recent::Entry::File(_)) == files)
                .take(RECENT);
            facts.list(
                "MenubarRecentMenu",
                entries.map(|(order, entry)| {
                    row(group, order, entry.whole(), Listed::Recent(entry.clone()))
                }),
            );
        }
        for (order, (id, name, own)) in profiles.into_iter().enumerate() {
            let group = "0_profiles";
            let opens = row(group, order, name.clone(), Listed::Window(id.clone()));
            facts.list("OpenProfile", [opens]);
            let enters = Row {
                checked: own,
                ..row(group, order, name, Listed::Profile(id))
            };
            facts.list("Profiles", [enters]);
        }
        if let Some((title, id, enabled)) = updates::menu_step()
            && !cfg!(target_os = "macos")
        {
            let step = Row {
                place: ("y_update", 0.),
                title: translated(title),
                action: Box::new(Cmd(id)),
                enabled,
                checked: false,
            };
            facts.list("MenubarHelpMenu", [step]);
        }
        facts
    }

    pub(super) fn run_listed(&mut self, listed: &Listed, w: &mut Window, cx: &mut Context<Self>) {
        match listed {
            Listed::Recent(entry) => {
                let place = windows::place(w.modifiers(), cx);
                self.open_recent(entry.clone(), place, w, cx);
            }
            Listed::Profile(id) => self.enter_profile(id, w, cx),
            Listed::Window(id) => self.window_with_profile(profiles::Ask::Id(id.clone()), cx),
        }
    }

    /// macOS draws the menus itself, so it has to hear what changes in them.
    pub(super) fn sync_menus(&mut self, w: &Window, cx: &mut Context<Self>) {
        if !cfg!(target_os = "macos") || self.menu_bar.sync.is_some() || !w.is_window_active() {
            return;
        }
        self.menu_bar.sync = Some(cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.menu_bar.sync = None;
                if !app.bar_is_known(cx) {
                    return;
                }
                let menus = menus(true, &app.bar_facts(w, cx));
                let mut text = String::new();
                for menu in &menus {
                    words(&menu.items, &mut text);
                }
                if cx.global::<Drawn>().0 != text {
                    cx.set_global(Drawn(text));
                    cx.set_menus(menus);
                }
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{OwnedMenu, OwnedMenuItem};

    #[test]
    fn every_item_runs_a_command_and_no_menu_repeats_a_name() {
        fn check(menu: &OwnedMenu) {
            let mut names = std::collections::HashSet::new();
            for item in &menu.items {
                match item {
                    OwnedMenuItem::Action { name, action, .. } => {
                        assert!(names.insert(name.to_string()), "{name}");
                        if let Some(Cmd(id)) = action.as_any().downcast_ref() {
                            assert!(menus::items::runs(id), "{id}");
                        }
                    }
                    OwnedMenuItem::Submenu(menu) => {
                        assert!(names.insert(menu.name.to_string()), "{}", menu.name);
                        check(menu);
                    }
                    _ => {}
                }
            }
        }
        for mac in [false, true] {
            menus(mac, &Facts::default())
                .into_iter()
                .map(Menu::owned)
                .for_each(|menu| check(&menu));
        }
    }
}
