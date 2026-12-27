//! The entries of a menu before it is built. Those of the app come from
//! `table.txt`, which has them as VS Code registers them, and those of
//! extensions stand between them. `npm run menus --prefix host` compares the
//! table with Code OSS.
use super::*;
use crate::workspace::tree::loose_key;
use host::conditions::Condition;
use std::{borrow::Cow, cmp::Ordering, collections::HashMap, sync::LazyLock};

pub(in crate::workbench) type Fact = (&'static str, Cow<'static, str>);

/// Does what an entry says, if the place of the menu has that.
pub(in crate::workbench) type Act<'a> = &'a dyn Fn(&'static str) -> Option<Box<dyn gpui::Action>>;

/// The title and the action of an entry of an extension.
type Make<'a> = &'a dyn Fn(&MenuEntry, &str) -> (String, Box<dyn gpui::Action>);

/// Whether something runs this command. The last ones are not in the palette.
#[cfg(test)]
pub(in crate::workbench) fn runs(id: &str) -> bool {
    COMMANDS.iter().any(|command| command.0 == id)
        || user::input_action(id).is_some()
        || matches!(
            id,
            gallery::manage::FILES
                | "debug.continue"
                | "diffEditor.viewMode.inlineTemporary"
                | "editor.emmet.action.expandAbbreviation"
                | "_workbench.action.openFolderSettings"
                | notebook::variables::COPY
                | "testing.run"
                | "testing.debug"
                | "testing.coverage"
                | source_control::graph::COPY_ID
                | source_control::graph::COPY_MESSAGE
        )
        || gallery::menus::handles(id)
}

/// The name of the profile, for a title.
pub(in crate::workbench) const PROFILE: &str = "profile";

/// One line of the table.
pub(in crate::workbench) struct Entry {
    pub group: &'static str,
    pub order: f64,
    /// A command, or another menu.
    pub runs: Runs,
    pub title: &'static str,
    shown: Option<Condition>,
    enabled: Option<Condition>,
    checked: Option<Condition>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Runs {
    Command(&'static str),
    Menu(&'static str),
}

/// The settings of the app that no file has to name.
static DEFAULTS: LazyLock<HashMap<String, Value>> = LazyLock::new(|| {
    let settings = view::preferences::native();
    settings.map(|item| (item.key, item.default)).collect()
});

/// All menus of the table by their names in VS Code.
pub(in crate::workbench) static TABLE: LazyLock<HashMap<&str, Vec<Entry>>> = LazyLock::new(|| {
    let mut menus = HashMap::new();
    let mut last: &mut Vec<Entry> = menus.entry("").or_default();
    for line in include_str!("table.txt").lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("## ") {
            last = menus.entry(name).or_default();
        } else if !line.is_empty() && !line.starts_with('#') {
            last.push(Entry::read(line).unwrap_or_else(|| panic!("{line}")));
        }
    }
    menus
});

impl Entry {
    /// `group@order | command or >menu | title | when | can … | on …`
    fn read(line: &'static str) -> Option<Self> {
        let mut parts = line.split(" | ").map(str::trim);
        // A group can have the sign in its name.
        let (group, order) = parts.next()?.rsplit_once('@')?;
        let runs = parts.next()?;
        let runs = match runs.strip_prefix('>') {
            Some(menu) => Runs::Menu(menu),
            None => Runs::Command(runs),
        };
        let title = parts.next()?;
        let (mut when, mut can, mut on) = (None, None, None);
        for part in parts {
            let (place, text) = if let Some(text) = part.strip_prefix("can ") {
                (&mut can, text)
            } else if let Some(text) = part.strip_prefix("on ") {
                (&mut on, text)
            } else {
                (&mut when, part)
            };
            *place = Some(text);
        }
        let read = |text: Option<&str>| match text {
            Some(text) => Condition::parse(text).map(Some),
            None => Some(None),
        };
        Some(Self {
            group,
            order: order.parse().ok()?,
            runs,
            title,
            shown: read(when)?,
            enabled: read(can)?,
            checked: read(on)?,
        })
    }

    /// What the conditions ask for.
    #[cfg(any(test, feature = "smoke"))]
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let conditions = [&self.shown, &self.enabled, &self.checked];
        conditions.into_iter().flatten().flat_map(Condition::names)
    }

    pub fn is_shown(&self, facts: &Facts) -> bool {
        facts.hold(self.shown.as_ref())
    }

    pub fn is_enabled(&self, facts: &Facts) -> bool {
        facts.hold(self.enabled.as_ref())
    }

    pub fn is_checked(&self, facts: &Facts) -> bool {
        self.checked.is_some() && facts.hold(self.checked.as_ref())
    }
}

/// What conditions of a menu can ask for: first what is special about the
/// place of the click, then the state of the window.
#[derive(Default)]
pub(in crate::workbench) struct Facts<'a> {
    /// Without a window there are only the defaults.
    settings: Option<&'a settings::Settings>,
    keys: Option<user::Keys>,
    own: Vec<Fact>,
    rows: Vec<(&'static str, Row)>,
    /// What extensions add to a menu of the bar, and for which state.
    added: Vec<(&'static str, &'a [MenuEntry])>,
    mask: u32,
    /// Commands that are on, and those that have to wait. No name tells it.
    pub on: Vec<&'static str>,
    pub off: Vec<&'static str>,
}

/// An entry that no table knows, such as a folder of Open Recent.
pub(in crate::workbench) struct Row {
    pub place: (&'static str, f64),
    pub title: SharedString,
    pub action: Box<dyn gpui::Action>,
    pub enabled: bool,
    pub checked: bool,
}

pub(in crate::workbench) fn flag(on: bool) -> Cow<'static, str> {
    if on { "true" } else { "false" }.into()
}

impl<'a> Facts<'a> {
    pub fn extend(&mut self, menu: &'static str, entries: &'a [MenuEntry], mask: u32) {
        self.added.push((menu, entries));
        self.mask = mask;
    }

    pub fn with(mut self, own: impl IntoIterator<Item = Fact>) -> Self {
        self.own.extend(own);
        self
    }

    /// Entries for one of the menus.
    pub fn list(&mut self, menu: &'static str, rows: impl IntoIterator<Item = Row>) {
        self.rows.extend(rows.into_iter().map(|row| (menu, row)));
    }

    /// A title in the language of the user. Only the one of the profiles has a
    /// place for a name.
    fn fill(&self, title: &'static str) -> SharedString {
        let title = translated(title);
        match title.contains("{0}") {
            true => {
                let name = self.value(PROFILE).unwrap_or_default();
                title.replace("{0}", &name).into()
            }
            false => title,
        }
    }

    pub fn value(&self, name: &str) -> Option<Cow<'_, str>> {
        if let Some((_, value)) = self.own.iter().rev().find(|(own, _)| *own == name) {
            return Some(Cow::Borrowed(value));
        }
        if let Some(setting) = name.strip_prefix("config.") {
            let own = self.settings.map(|settings| settings.get(setting, ""));
            let own = own.filter(|value| !value.is_null());
            return Some(match own.or_else(|| DEFAULTS.get(setting))? {
                Value::String(text) => text.into(),
                other => other.to_string().into(),
            });
        }
        self.keys.as_ref()?.value(name)
    }

    fn hold(&self, condition: Option<&Condition>) -> bool {
        condition.is_none_or(|condition| condition.holds(&|name| self.value(name)))
    }
}

enum Kind {
    Action {
        action: Box<dyn gpui::Action>,
        enabled: bool,
        checked: bool,
    },
    Submenu(Items),
}

struct Item {
    group: String,
    order: f64,
    title: SharedString,
    kind: Kind,
}

#[derive(Default)]
pub(in crate::workbench) struct Items(Vec<Item>);

/// The order in which VS Code compares the names of groups: signs come before
/// digits, and digits before letters.
fn by_name(a: &str, b: &str) -> Ordering {
    let rank = |letter: char| match letter {
        '_' => 0,
        '-' => 1,
        '.' => 2,
        '/' => 3,
        '0'..='9' => 4,
        _ => 5,
    };
    let key = |name: &str| -> Vec<_> {
        let letters = name.chars().flat_map(char::to_lowercase);
        letters.map(|letter| (rank(letter), letter)).collect()
    };
    key(a).cmp(&key(b))
}

impl Items {
    /// The entries of the app that show here. `act` says what an entry does,
    /// and leaves out what the place doesn't have.
    pub fn of(menu: &str, facts: &Facts, act: Act) -> Self {
        let mut items = Self::default();
        items.add(menu, facts, act);
        items
    }

    pub fn add(&mut self, menu: &str, facts: &Facts, act: Act) {
        let entries = TABLE.get(menu).into_iter().flatten();
        for entry in entries.filter(|entry| entry.is_shown(facts)) {
            let kind = match entry.runs {
                Runs::Command(id) => {
                    let Some(action) = act(user::canonical(id)) else {
                        continue;
                    };
                    Kind::Action {
                        action,
                        enabled: entry.is_enabled(facts) && !facts.off.contains(&id),
                        checked: entry.is_checked(facts) || facts.on.contains(&id),
                    }
                }
                Runs::Menu(name) => {
                    let inner = Self::of(name, facts, act);
                    if inner.0.is_empty() {
                        continue;
                    }
                    Kind::Submenu(inner)
                }
            };
            self.0.push(Item {
                group: entry.group.into(),
                order: entry.order,
                title: facts.fill(entry.title),
                kind,
            });
        }
        for (_, row) in facts.rows.iter().filter(|(name, _)| *name == menu) {
            self.0.push(Item {
                group: row.place.0.into(),
                order: row.place.1,
                title: row.title.clone(),
                kind: Kind::Action {
                    action: row.action.boxed_clone(),
                    enabled: row.enabled,
                    checked: row.checked,
                },
            });
        }
        for (_, entries) in facts.added.iter().filter(|(name, _)| *name == menu) {
            self.contribute(*entries, facts.mask, &|item, id| {
                (item.title.clone(), Box::new(bar::BarCommand(id.into())))
            });
        }
    }

    pub fn push(
        &mut self,
        (group, order): (&str, f64),
        title: impl Into<SharedString>,
        action: Box<dyn gpui::Action>,
        enabled: bool,
    ) {
        self.0.push(Item {
            group: group.into(),
            order,
            title: title.into(),
            kind: Kind::Action {
                action,
                enabled,
                checked: false,
            },
        });
    }

    /// A menu whose entries stand for names, such as those of branches.
    pub fn submenu(
        &mut self,
        (group, order): (&str, f64),
        title: &'static str,
        rows: impl IntoIterator<Item = Row>,
    ) {
        let mut inner = Self::default();
        for row in rows {
            inner.push(row.place, row.title, row.action, row.enabled);
        }
        self.0.push(Item {
            group: group.into(),
            order,
            title: translated(title),
            kind: Kind::Submenu(inner),
        });
    }

    /// A menu in this one by its title.
    pub fn inner(&mut self, title: &'static str) -> Option<&mut Self> {
        let title = translated(title);
        self.0.iter_mut().find_map(|item| match &mut item.kind {
            Kind::Submenu(inner) if item.title == title => Some(inner),
            _ => None,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Without the entries of one group.
    pub fn leave_out(&mut self, group: &str) {
        self.0.retain(|item| item.group != group);
    }

    /// Other names for some groups, and so another order.
    pub fn regroup(&mut self, moves: &[(&str, &str)]) {
        for item in &mut self.0 {
            if let Some((_, to)) = moves.iter().find(|(from, _)| *from == item.group) {
                item.group = (*to).into();
            }
        }
    }

    /// Another title for an entry of the table.
    pub fn rename(&mut self, title: &'static str, other: &'static str) {
        let title = translated(title);
        for item in self.0.iter_mut().filter(|item| item.title == title) {
            item.title = translated(other);
        }
    }

    /// The entries of extensions, for a state of the window that the host knows.
    pub fn contribute<'a>(
        &mut self,
        entries: impl IntoIterator<Item = &'a MenuEntry>,
        mask: u32,
        make: Make,
    ) {
        let entries = entries.into_iter();
        for entry in entries.filter(|entry| entry.visible & mask != 0) {
            let place = (entry.group.as_str(), entry.order);
            if !entry.children.is_empty() {
                let mut inner = Self::default();
                inner.contribute(&entry.children, mask, make);
                if !inner.0.is_empty() {
                    self.0.push(Item {
                        group: entry.group.clone(),
                        order: entry.order,
                        title: entry.title.clone().into(),
                        kind: Kind::Submenu(inner),
                    });
                }
            } else if let Some(id) = &entry.id {
                let (title, action) = make(entry, id);
                self.push(place, title, action, entry.enabled & mask != 0);
            }
        }
    }

    /// The navigation group comes first, then the others by name. Items
    /// without a group come last.
    fn sort(&mut self) {
        self.0.sort_by(|a, b| {
            let rank = |item: &Item| match item.group.as_str() {
                "navigation" => 0,
                "" => 2,
                _ => 1,
            };
            (rank(a).cmp(&rank(b)))
                .then_with(|| by_name(&a.group, &b.group))
                .then_with(|| a.order.total_cmp(&b.order))
                .then_with(|| loose_key(&a.title).cmp(&loose_key(&b.title)))
        });
    }

    pub fn build(self) -> NativeMenu {
        self.after(NativeMenu::new())
    }

    /// The same below what a menu has already.
    pub fn after(mut self, mut menu: NativeMenu) -> NativeMenu {
        self.sort();
        let mut group = None;
        for item in self.0 {
            if group.as_ref() != Some(&item.group) {
                menu = menu.separator();
                group = Some(item.group);
            }
            menu = match item.kind {
                Kind::Submenu(children) => menu.submenu(item.title, children.build()),
                Kind::Action {
                    action,
                    enabled,
                    checked,
                } => menu.entry(item.title, checked, !enabled, action),
            };
        }
        menu
    }

    /// The same for the menu bar.
    pub fn bar(mut self) -> Vec<gpui::MenuItem> {
        self.sort();
        let mut rows = vec![];
        let mut group = None;
        for item in self.0 {
            if group.as_ref() != Some(&item.group) {
                rows.extend(group.is_some().then(gpui::MenuItem::separator));
                group = Some(item.group);
            }
            rows.push(match item.kind {
                Kind::Action {
                    action,
                    enabled,
                    checked,
                } => gpui::MenuItem::Action {
                    name: item.title,
                    action,
                    os_action: None,
                    checked,
                    disabled: !enabled,
                },
                Kind::Submenu(items) => {
                    gpui::MenuItem::submenu(gpui::Menu::new(item.title).items(items.bar()))
                }
            });
        }
        rows
    }

    /// The titles as they stand below each other.
    #[cfg(any(test, feature = "smoke"))]
    pub fn titles(mut self) -> Vec<String> {
        self.sort();
        (self.0.into_iter())
            .map(|item| item.title.to_string())
            .collect()
    }
}

impl Workbench {
    /// Only the settings. The buttons of a row bring their own names.
    pub(in crate::workbench) fn plain_facts(&self) -> Facts<'_> {
        Facts {
            settings: Some(&self.settings),
            ..Default::default()
        }
    }

    /// What conditions of a menu ask for. `focus` is the place of the click,
    /// as in `menu_mask`.
    pub(in crate::workbench) fn facts(&self, focus: u16, w: &Window, cx: &App) -> Facts<'_> {
        Facts {
            settings: Some(&self.settings),
            keys: Some(user::Keys::new(self, focus, w, cx)),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_stand_in_the_order_of_vs_code() {
        let mut groups = [
            "6_copypath",
            "11_share",
            "1_open",
            "6.5_testing",
            "z",
            "1_close",
        ];
        groups.sort_by(|a, b| by_name(a, b));
        let expected = [
            "1_close",
            "1_open",
            "11_share",
            "6_copypath",
            "6.5_testing",
            "z",
        ];
        assert_eq!(groups, expected);
    }

    #[test]
    fn every_entry_of_the_table_is_a_command_or_a_menu() {
        let mut lost = vec![];
        for (menu, entries) in TABLE.iter() {
            for entry in entries {
                match entry.runs {
                    Runs::Menu(name) if !TABLE.contains_key(name) => lost.push((*menu, name)),
                    Runs::Command(id) if !runs(user::canonical(id)) => lost.push((*menu, id)),
                    _ => {}
                }
            }
        }
        lost.sort_unstable();
        assert_eq!(lost, []);
    }

    #[test]
    fn conditions_ask_for_settings_that_exist() {
        // VS Code has no entry for this one in its own list of settings.
        const UNLISTED: &str = "config.notebook.output.openInPreviewEditor.enabled";
        let facts = Facts::default();
        let mut names: Vec<_> = (TABLE.values().flatten().flat_map(Entry::names))
            .filter(|name| name.starts_with("config.") && facts.value(name).is_none())
            .filter(|name| *name != UNLISTED)
            .collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names, [""; 0]);
    }

    #[test]
    fn groups_mix_items_of_the_app_and_of_extensions() {
        let mut items = Items::default();
        for (group, order, title) in [
            ("7_modification", 20., "Delete"),
            ("5_cutcopypaste", 10., "Copy"),
            ("navigation", 30., "Terminal"),
            ("5_cutcopypaste", 8., "Cut"),
            ("navigation", 4., "New"),
            ("5_cutcopypaste", 9., "Between"),
            ("", 0., "Alone"),
            ("5_cutcopypaste", 10., "Also"),
            ("1_first", 0., "First"),
        ] {
            items.push((group, order), title, Box::new(Cmd("refresh")), true);
        }
        let expected = [
            "New", "Terminal", "First", "Cut", "Between", "Also", "Copy", "Delete", "Alone",
        ];
        assert_eq!(items.titles(), expected);
    }
}
