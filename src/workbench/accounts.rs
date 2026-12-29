//! The Accounts button and the gear at the end of the activity bar, or in the
//! title bar while the icons are in the side bars.
use super::*;
use crate::host::accounts::Accounts;
use crate::workbench::locale::say;
use gpui::{Bounds, Pixels, point, px};
use std::{cell::Cell, rc::Rc};

pub(super) const ACCOUNTS: &str = "workbench.actions.accounts";
pub(super) const MANAGE: &str = "workbench.actions.manage";
const PREFERENCES: &str = "Manage Extension Account Preferences...";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, ACCOUNTS | MANAGE)
}

#[derive(Default)]
pub(super) struct State {
    pub now: Accounts,
    /// Where the two buttons are. Their menus open there.
    places: [Rc<Cell<Option<Bounds<Pixels>>>>; 2],
}

/// What an entry of the two menus does.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Step {
    Trust {
        provider: String,
        account: String,
    },
    SignOut {
        provider: String,
        account: String,
    },
    Request(u64),
    /// For one extension, or for one that somebody chooses first.
    Preferences(Option<String>),
    /// Show or hide the Accounts button.
    Toggle,
    Profile(String),
    Run(&'static str),
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct AccountAction(pub Step);

#[derive(Clone, Debug, PartialEq)]
enum Entry {
    Item(String, Step),
    Check(String, bool, Step),
    /// Only a text.
    Note(String),
    Line,
    Group(String, Vec<Entry>),
}

impl Entry {
    fn item(text: impl Into<String>, step: Step) -> Self {
        Self::Item(text.into(), step)
    }
}

fn native(entries: Vec<Entry>) -> NativeMenu {
    let act = |step| Box::new(AccountAction(step));
    (entries.into_iter()).fold(NativeMenu::new(), |menu, entry| match entry {
        Entry::Item(text, step) => menu.menu(text, act(step)),
        Entry::Check(text, on, step) => menu.menu_with_check(text, on, act(step)),
        Entry::Note(text) => menu.menu_with_disabled(text, true, act(Step::Toggle)),
        Entry::Line => menu.separator(),
        Entry::Group(text, entries) => menu.submenu(text, native(entries)),
    })
}

fn accounts_menu(now: &Accounts, runs: bool) -> Vec<Entry> {
    let mut menu = vec![];
    for provider in &now.providers {
        if provider.failed {
            let text = format!("{} is currently unavailable", provider.label);
            menu.push(Entry::Note(text));
            continue;
        }
        for account in &provider.accounts {
            let (provider_id, account_name) = (provider.id.clone(), account.clone());
            let trust = Step::Trust {
                provider: provider_id.clone(),
                account: account_name.clone(),
            };
            let out = Step::SignOut {
                provider: provider_id,
                account: account_name,
            };
            menu.push(Entry::Group(
                format!("{account} ({})", provider.label),
                vec![
                    Entry::item("Manage Trusted Extensions", trust),
                    Entry::item("Sign Out", out),
                ],
            ));
        }
    }
    if menu.is_empty() {
        menu.push(Entry::Note("There are no active accounts.".into()));
    }
    if runs {
        menu.push(Entry::Line);
        menu.push(Entry::item(PREFERENCES, Step::Preferences(None)));
    }
    for access in [false, true] {
        let mut requests = (now.requests.iter())
            .filter(|request| request.access == access)
            .map(|request| Entry::item(&request.title, Step::Request(request.id)))
            .peekable();
        if requests.peek().is_some() {
            menu.push(Entry::Line);
            menu.extend(requests);
        }
    }
    menu
}

/// `profiles` are IDs and names, with a mark at the one of this window.
fn manage_menu(
    profiles: Vec<(String, String, bool)>,
    densities: Vec<(&str, &'static str, bool)>,
) -> Vec<Entry> {
    let run = |text: &str, id| Entry::item(text, Step::Run(id));
    let current = (profiles.iter()).find(|profile| profile.2);
    let profiles = match current.map(|profile| format!("Profile ({})", profile.1)) {
        Some(title) if profiles.len() > 1 => {
            let mut list: Vec<_> = (profiles.into_iter())
                .map(|(id, name, on)| Entry::Check(name, on, Step::Profile(id)))
                .collect();
            list.extend([Entry::Line, run("Profiles", profiles::MANAGE)]);
            Entry::Group(title, list)
        }
        _ => run("Profiles", profiles::MANAGE),
    };
    let themes = vec![
        run("Color Theme", "theme"),
        run("File Icon Theme", "workbench.action.selectIconTheme"),
        run(
            "Product Icon Theme",
            "workbench.action.selectProductIconTheme",
        ),
    ];
    let mut menu = vec![
        run("Command Palette...", "commands"),
        Entry::Line,
        profiles,
        run("Settings", "settings"),
        run("Extensions", "extensions"),
        run(
            "Keyboard Shortcuts",
            "workbench.action.openGlobalKeybindings",
        ),
        run("Snippets", snippet_files::OPEN),
        run("Tasks", tasks::USER),
        Entry::Group(say("Themes").into(), themes),
    ];
    if !densities.is_empty() {
        let check = |(name, id, on): (&str, _, _)| Entry::Check(name.into(), on, Step::Run(id));
        let list = densities.into_iter().map(check).collect();
        menu.push(Entry::Group("Layout Density".into(), list));
    }
    menu
}

impl Workbench {
    pub(super) fn accounts_shown(&self) -> bool {
        self.arrangement.stored.accounts()
    }

    /// How many extensions wait for a session.
    pub(super) fn account_badge(&self) -> Option<u64> {
        let count = self.accounts.now.requests.len() as u64;
        (count > 0).then_some(count)
    }

    pub(super) fn accounts_hint(&self) -> &'static str {
        match self.account_badge() {
            Some(_) => "Accounts - Sign in requested",
            None => "Accounts",
        }
    }

    pub(super) fn manage_hint(&self, cx: &gpui::App) -> String {
        let hint = match self.profiles.mark() {
            Some((name, _)) => format!("Manage {name} (Profile)"),
            None => "Manage".into(),
        };
        match self.update_badge(cx) {
            Some((news, _)) => format!("{} - {}", phrase(&hint), say(news)),
            None => hint,
        }
    }

    /// Put this in one of the buttons.
    pub(super) fn place_of(&self, id: &str) -> gpui::AnyElement {
        let place = self.accounts.places[usize::from(id == MANAGE)].clone();
        gpui::canvas(move |bounds, _, _| place.set(Some(bounds)), |_, _, _, _| {})
            .absolute()
            .inset_0()
            .into_any_element()
    }

    #[cfg(feature = "smoke")]
    pub(super) fn button_bounds(&self, id: &str) -> Option<Bounds<Pixels>> {
        self.accounts.places[usize::from(id == MANAGE)].get()
    }

    pub(super) fn account_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let entries = match id {
            ACCOUNTS => {
                if self.accounts.now.providers.iter().any(|one| one.failed) {
                    self.send(json!({"type":"accountAction","action":"retry"}));
                }
                accounts_menu(&self.accounts.now, self.host.is_some())
            }
            _ => {
                let mut menu = manage_menu(self.profile_names(cx), self.densities());
                let updates = updates::menu(cx);
                menu.extend((!updates.is_empty()).then_some(Entry::Line));
                menu.extend(updates.into_iter().map(|(text, id, runs)| match runs {
                    true => Entry::Item(text, Step::Run(id)),
                    false => Entry::Note(text),
                }));
                menu
            }
        };
        let bar = self.activity_bar();
        let shown =
            (bar.inside() || self.activity_width() > 0.) && (id == MANAGE || self.accounts_shown());
        let place = self.accounts.places[usize::from(id == MANAGE)].get();
        // Beside the bar, or below the title bar. A shortcut works without
        // the button, too.
        let at = match place.filter(|_| shown) {
            Some(place) if bar.inside() => place.bottom_left(),
            Some(place) if self.side_right() => place.origin,
            Some(place) => place.top_right(),
            None => point(px(0.), px(self.frame.top)),
        };
        self.open_menu_at(id, native(entries), at, w, cx);
    }

    /// Hide the button, or bring it back. `about` is the clicked one.
    pub(super) fn hide_menu(&self, about: &str, w: &mut Window, cx: &mut Context<Self>) {
        let menu = match about == ACCOUNTS {
            true => native(vec![
                Entry::item("Hide Accounts", Step::Toggle),
                Entry::Line,
            ]),
            false => NativeMenu::new(),
        };
        if !self.activity_bar().inside() {
            return self.bar_menu_after(menu, view_locations::Side::Primary, about, w, cx);
        }
        let menu = self.accounts_toggle(menu).menu_with_check(
            "Manage",
            true,
            Box::new(AccountAction(Step::Run(MANAGE))),
        );
        self.open_menu(about, menu, w, cx);
    }

    pub(super) fn accounts_toggle(&self, menu: NativeMenu) -> NativeMenu {
        let act = Box::new(AccountAction(Step::Toggle));
        menu.menu_with_check("Accounts", self.accounts_shown(), act)
    }

    pub(super) fn account_action(
        &mut self,
        AccountAction(step): &AccountAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let act = |action, provider: &str, account: &str| json!({"type":"accountAction","action":action,"provider":provider,"account":account});
        match step {
            Step::Trust { provider, account } => self.send(act("trust", provider, account)),
            Step::SignOut { provider, account } => self.send(act("signOut", provider, account)),
            Step::Request(id) => {
                self.send(json!({"type":"accountAction","action":"request","id":id}));
            }
            Step::Preferences(extension) => {
                self.send(json!({"type":"accountAction","action":"prefer","extension":extension}));
            }
            Step::Toggle => {
                let shown = !self.accounts_shown();
                self.show_accounts(shown, cx);
            }
            Step::Profile(id) => self.enter_profile(id, w, cx),
            Step::Run(id) => self.command(&Cmd(id), w, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(entries: &[Entry]) -> Vec<String> {
        let mut rows = vec![];
        for entry in entries {
            match entry {
                Entry::Item(text, _) => rows.push(text.clone()),
                Entry::Check(text, on, _) => {
                    rows.push(format!("{} {text}", if *on { "x" } else { "-" }))
                }
                Entry::Note(text) => rows.push(format!("({text})")),
                Entry::Line => rows.push("--".into()),
                Entry::Group(title, entries) => {
                    rows.push(format!("{title}:"));
                    rows.extend(text_in(entries));
                }
            }
        }
        rows
    }

    fn text_in(entries: &[Entry]) -> impl Iterator<Item = String> {
        text(entries).into_iter().map(|row| format!("  {row}"))
    }

    fn accounts(value: Value) -> Accounts {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn accounts_come_before_what_extensions_wait_for() {
        let now = accounts(json!({
            "providers": [
                {"id": "test", "label": "Local", "accounts": ["Alice", "Bob"]},
                {"id": "none", "label": "None", "accounts": []},
                {"id": "away", "label": "Away", "accounts": ["Eve"], "failed": true},
            ],
            "requests": [
                {"id": 4, "title": "Grant access to Local for Notes... (1)", "access": true},
                {"id": 5, "title": "Sign in with None to use Notes (1)"},
            ],
        }));
        let menu = accounts_menu(&now, true);
        assert_eq!(
            text(&menu),
            [
                "Alice (Local):",
                "  Manage Trusted Extensions",
                "  Sign Out",
                "Bob (Local):",
                "  Manage Trusted Extensions",
                "  Sign Out",
                "(Away is currently unavailable)",
                "--",
                PREFERENCES,
                "--",
                "Sign in with None to use Notes (1)",
                "--",
                "Grant access to Local for Notes... (1)",
            ]
        );
        let Entry::Group(_, bob) = &menu[1] else {
            panic!("{menu:?}")
        };
        let out = Step::SignOut {
            provider: "test".into(),
            account: "Bob".into(),
        };
        assert_eq!(bob[1], Entry::item("Sign Out", out));
        assert_eq!(
            menu[6],
            Entry::item("Sign in with None to use Notes (1)", Step::Request(5))
        );
    }

    #[test]
    fn an_empty_menu_says_so() {
        let none = "(There are no active accounts.)";
        assert_eq!(text(&accounts_menu(&Accounts::default(), false)), [none]);
        let now = accounts(json!({"providers": [{"id": "a", "label": "A"}]}));
        assert_eq!(text(&accounts_menu(&now, true)), [none, "--", PREFERENCES]);
    }

    #[test]
    fn the_gear_lists_profiles_only_if_there_are_several() {
        let row = |id: &str, name: &str, on| (id.to_owned(), name.to_owned(), on);
        let menu = manage_menu(vec![row("default", "Default", true)], vec![]);
        let rows = [
            "Command Palette...",
            "--",
            "Profiles",
            "Settings",
            "Extensions",
            "Keyboard Shortcuts",
            "Snippets",
            "Tasks",
            "Themes:",
            "  Color Theme",
            "  File Icon Theme",
            "  Product Icon Theme",
        ];
        assert_eq!(text(&menu), rows);
        let several = vec![row("default", "Default", false), row("rust", "Rust", true)];
        let densities = vec![
            ("Default", cards::DEFAULT, false),
            ("Compact", cards::COMPACT, true),
        ];
        let menu = manage_menu(several, densities);
        let list = [
            "Profile (Rust):",
            "  - Default",
            "  x Rust",
            "  --",
            "  Profiles",
        ];
        assert_eq!(text(&menu)[2..7], list);
        assert_eq!(
            text(&menu)[16..],
            ["Layout Density:", "  - Default", "  x Compact"]
        );
    }

    #[test]
    fn every_entry_of_the_gear_is_a_command() {
        fn check(entries: Vec<Entry>) {
            for entry in entries {
                match entry {
                    Entry::Item(text, Step::Run(id)) => {
                        assert!(COMMANDS.iter().any(|row| row.0 == id), "{text}: {id}");
                    }
                    Entry::Group(_, entries) => check(entries),
                    _ => {}
                }
            }
        }
        check(manage_menu(vec![], vec![("Default", cards::DEFAULT, true)]));
    }
}
