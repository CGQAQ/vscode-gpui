//! Buttons that somebody can hide. A right click on one offers that, and the
//! menu behind the three dots keeps what is hidden.
use super::*;
pub(super) mod rows;
use anyhow::{Result, ensure};
use gpui::{App, Div, InteractiveElement, MouseButton, MouseDownEvent, Pixels, Point, Stateful};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    fs,
    rc::Rc,
};

/// The menus of VS Code that the buttons belong to.
pub(super) const VIEW: &str = "ViewTitle";
pub(super) const CONTAINER: &str = "ViewContainerTitle";
pub(super) const EDITOR: &str = "EditorTitle";
pub(super) const FILES: &str = "MultiDiffEditorFileToolbar";
pub(super) const CHANGES: &str = "SCMTitle";
pub(super) const GRAPH: &str = "SCMHistoryTitle";
pub(super) const TIMELINE: &str = "TimelineTitle";
pub(super) const LAYOUT: &str = "LayoutControlMenu";
pub(super) const DEBUG: &str = "DebugToolBar";

pub(super) const RESET: &str = "menu.resetHiddenStates";
const FILE: &str = "hidden-buttons.json";
const MAX_BYTES: u64 = 1024 * 1024;

/// Buttons that hide until somebody wants them.
const SHY: [&str; 6] = [
    "workbench.action.terminal.scrollToPreviousCommand",
    "workbench.action.terminal.scrollToNextCommand",
    "workbench.action.terminal.clear",
    "workbench.action.terminal.runActiveFile",
    "workbench.action.terminal.runSelectedText",
    "workbench.action.terminal.moveToEditor",
];

fn shy(menu: &str, name: &str) -> bool {
    matches!(menu, VIEW | EDITOR) && SHY.contains(&name)
}

/// The commands of each menu that somebody hid, or showed if they hide from
/// the start, in the form that VS Code keeps them in.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub(super) struct Hidden(BTreeMap<String, BTreeSet<String>>);

impl Hidden {
    pub fn has(&self, menu: &str, name: &str) -> bool {
        let changed = self.0.get(menu).is_some_and(|names| names.contains(name));
        changed != shy(menu, name)
    }

    fn set(&mut self, menu: &str, name: &str, hidden: bool) {
        if hidden != shy(menu, name) {
            let names = self.0.entry(menu.to_owned()).or_default();
            names.insert(name.to_owned());
        } else if let Some(names) = self.0.get_mut(menu) {
            names.remove(name);
            if names.is_empty() {
                self.0.remove(menu);
            }
        }
    }

    fn read(dir: &Path) -> Result<Self> {
        match fs::File::open(dir.join(FILE)) {
            Ok(file) => {
                let size = file.metadata()?.len();
                ensure!(size <= MAX_BYTES, "The list of hidden buttons is too long");
                Ok(crate::small_file::read(file)?)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    fn change(dir: &Path, change: impl FnOnce(&mut Self)) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let _lock = crate::profile_lock::ProfileLock::acquire(
            dir.join("hidden-buttons.lock"),
            "The list of hidden buttons is in use by another window",
        )?;
        // A broken file starts anew.
        let mut state = Self::read(dir).unwrap_or_default();
        change(&mut state);
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        crate::small_file::write(file.as_file_mut(), &state)?;
        crate::document::replace(file, &dir.join(FILE))?;
        Ok(state)
    }
}

/// What the windows know, by the folder of a profile.
#[derive(Default)]
struct Known(RefCell<HashMap<PathBuf, Rc<Hidden>>>);

impl gpui::Global for Known {}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) enum ButtonAction {
    /// Hide a button, or bring it back.
    Toggle {
        menu: &'static str,
        name: String,
    },
    Reset(&'static str),
    /// Show the command on the page of shortcuts.
    Keys(String),
    /// Refresh or Collapse All of a tree.
    Tree {
        action: &'static str,
        id: String,
    },
}

struct Item {
    /// The name of its command in VS Code.
    name: String,
    title: SharedString,
    /// None while it can't be pressed.
    run: Option<Box<dyn gpui::Action>>,
    /// What a button with a menu opens.
    menu: Option<NativeMenu>,
    hidden: bool,
}

/// A toolbar while it is drawn. Its menus open later and know all of it.
#[derive(Clone)]
pub(super) struct Bar {
    menu: &'static str,
    /// Tells buttons apart whose ids exist in several toolbars.
    place: Option<Rc<str>>,
    hidden: Rc<Hidden>,
    items: Rc<RefCell<Vec<Item>>>,
    kind: rows::Place,
}

#[derive(Debug, PartialEq)]
enum Line {
    Keys,
    Hide(SharedString),
    Break,
    Check {
        title: SharedString,
        name: String,
        shown: bool,
    },
    /// The last button, which stays.
    Fixed(SharedString),
    Reset,
}

impl Bar {
    pub fn at(self, place: &str) -> Self {
        let place = Some(place.into());
        Self { place, ..self }
    }

    /// The name that a button has in `Links`.
    pub fn id_of(&self, button: &mut Stateful<Div>) -> SharedString {
        let id = button.interactivity().element_id.as_ref();
        id.map_or_else(SharedString::default, |id| match &self.place {
            Some(place) => format!("{place}-{id}").into(),
            None => parts::header_id(id),
        })
    }

    pub fn hides(&self, name: &str) -> bool {
        self.hidden.has(self.menu, name)
    }

    /// Whether this button is in its place.
    pub fn note(
        &self,
        name: &str,
        title: impl Into<SharedString>,
        run: Option<Box<dyn gpui::Action>>,
    ) -> bool {
        let hidden = self.hides(name);
        self.items.borrow_mut().push(Item {
            name: name.to_owned(),
            title: title.into(),
            run,
            menu: None,
            hidden,
        });
        !hidden
    }

    fn some_hidden(&self) -> bool {
        self.items.borrow().iter().any(|item| item.hidden)
    }

    /// The hidden buttons at the top of a menu.
    pub fn above(&self) -> NativeMenu {
        match self.some_hidden() {
            true => self.rest().separator(),
            false => NativeMenu::new(),
        }
    }

    fn rest(&self) -> NativeMenu {
        let items = self.items.borrow();
        let hidden = items.iter().filter(|item| item.hidden);
        hidden.fold(NativeMenu::new(), |menu, item| {
            match (&item.run, &item.menu) {
                (_, Some(inner)) => menu.submenu(item.title.clone(), inner.clone()),
                (Some(run), _) => menu.menu(item.title.clone(), run.boxed_clone()),
                _ => menu.menu_with_disabled(item.title.clone(), true, Box::new(Cmd(""))),
            }
        })
    }

    fn lines(&self, name: &str) -> Vec<Line> {
        let items = self.items.borrow();
        let pressed = items.iter().find(|item| item.name == name);
        // A button with a menu has its title for a name, and no command.
        let is_menu = pressed.is_some_and(|item| item.title == item.name);
        let mut lines = vec![];
        lines.extend((!is_menu).then_some(Line::Keys));
        let last = self.keeps_last();
        let hides = pressed.filter(|_| !last);
        lines.extend(hides.map(|item| Line::Hide(item.title.clone())));
        lines.push(Line::Break);
        lines.extend(items.iter().map(|item| match last && !item.hidden {
            true => Line::Fixed(item.title.clone()),
            false => Line::Check {
                title: item.title.clone(),
                name: item.name.clone(),
                shown: !item.hidden,
            },
        }));
        if self.resets() && items.iter().any(|item| item.hidden) {
            lines.extend([Line::Break, Line::Reset]);
        }
        lines
    }

    fn menu_of(&self, name: &str) -> NativeMenu {
        let toggle = |name: &str| {
            Box::new(ButtonAction::Toggle {
                menu: self.menu,
                name: name.to_owned(),
            })
        };
        let lines = self.lines(name).into_iter();
        lines.fold(NativeMenu::new(), |menu, line| match line {
            Line::Keys => {
                let keys = Box::new(ButtonAction::Keys(name.to_owned()));
                menu.menu("Configure Keybinding", keys)
            }
            Line::Hide(title) => {
                let title = super::locale::translated(title);
                menu.menu(format!("Hide '{title}'"), toggle(name))
            }
            Line::Break => menu.separator(),
            Line::Check { title, name, shown } => menu.menu_with_check(title, shown, toggle(&name)),
            Line::Fixed(title) => {
                let title = super::locale::translated(title);
                menu.entry(title, true, true, Box::new(Cmd("")))
            }
            Line::Reset => menu.menu("Reset Menu", Box::new(ButtonAction::Reset(self.menu))),
        })
    }

    #[cfg(feature = "smoke")]
    pub fn told(&self, name: &str) -> String {
        let lines = self.lines(name).into_iter().map(|line| match line {
            Line::Keys => "Configure Keybinding".into(),
            Line::Hide(title) => format!("Hide '{title}'"),
            Line::Break => "-".into(),
            Line::Check { title, shown, .. } => format!("{}{title}", if shown { "+" } else { "·" }),
            Line::Fixed(title) => format!("={title}"),
            Line::Reset => "Reset Menu".into(),
        });
        lines.collect::<Vec<_>>().join("|")
    }
}

/// A title without the keys behind it.
pub(super) fn plain(title: &str) -> &str {
    let keys = |text: &str| text.contains(['⇧', '⌘', '⌥', '+']) || text.starts_with('F');
    match title.strip_suffix(')').and_then(|t| t.rsplit_once(" (")) {
        Some((plain, inside)) if keys(inside) => plain,
        _ => title,
    }
}

pub(super) fn init(cx: &mut App) {
    cx.default_global::<Known>();
}

impl Workbench {
    fn hidden_buttons(&self, cx: &App) -> Rc<Hidden> {
        let known = cx.try_global::<Known>();
        let (Ok(dir), Some(known)) = (self.profiles.folder(), known) else {
            return Rc::default();
        };
        let mut known = known.0.borrow_mut();
        let read = |dir: &PathBuf| Rc::new(Hidden::read(dir).unwrap_or_default());
        known.entry(dir).or_insert_with_key(read).clone()
    }

    /// Begin a toolbar. Its buttons go to `on_bar`.
    pub(super) fn toolbar(&self, menu: &'static str, cx: &App) -> Bar {
        Bar {
            menu,
            place: None,
            hidden: self.hidden_buttons(cx),
            items: Rc::default(),
            kind: rows::Place::Bar,
        }
    }

    /// A button that runs a command of the app, unless it is hidden. Tab and
    /// the arrow keys reach it, as with `in_header`.
    pub(super) fn on_bar(
        &self,
        bar: &Bar,
        id: &'static str,
        title: impl Into<SharedString>,
        button: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let name = menus::shortcuts::known_name(id);
        self.on_bar_as(bar, name, title, Some(Box::new(Cmd(id))), button, cx)
    }

    pub(super) fn on_bar_as(
        &self,
        bar: &Bar,
        name: &str,
        title: impl Into<SharedString>,
        run: Option<Box<dyn gpui::Action>>,
        mut button: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !bar.note(name, title, run) {
            return None;
        }
        let id = bar.id_of(&mut button);
        self.parts.links.has_menu(id.clone(), bar, name);
        button = self.in_header_as(id, button, cx);
        #[cfg(feature = "smoke")]
        {
            button = button.child(self.parts.links.watch(bar.menu, name));
        }
        Some(self.offers_hiding(bar, name, button, cx))
    }

    fn offers_hiding(
        &self,
        bar: &Bar,
        name: &str,
        button: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (bar, name) = (bar.clone(), name.to_owned());
        button.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                cx.stop_propagation();
                app.button_menu(&bar, &name, event.position, w, cx);
            }),
        )
    }

    pub(super) fn button_menu(
        &self,
        bar: &Bar,
        name: &str,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(feature = "smoke")]
        if smoke::keeps_menu(&bar.told(name), at) {
            return;
        }
        bar.menu_of(name).show(at, w, cx);
    }

    /// The menu of hidden buttons, for a toolbar that has no such button.
    pub(super) fn hidden_rest(&self, bar: &Bar) -> Option<NativeMenu> {
        bar.some_hidden().then(|| bar.rest())
    }

    pub(super) fn button_action(
        &mut self,
        action: &ButtonAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            ButtonAction::Toggle { menu, name } => {
                let hidden = !self.hidden_buttons(cx).has(menu, name);
                self.change_buttons(|state| state.set(menu, name, hidden), cx);
            }
            ButtonAction::Reset(menu) => {
                self.change_buttons(|state| drop(state.0.remove(*menu)), cx);
            }
            ButtonAction::Keys(name) => {
                self.search_shortcuts(&format!("@command:{name}"), w, cx);
            }
            ButtonAction::Tree { action, id } => {
                self.send(json!({"type":"treeAction","action":action,"id":id}));
            }
        }
    }

    pub(super) fn reset_buttons(&mut self, cx: &mut Context<Self>) {
        self.change_buttons(|state| state.0.clear(), cx);
    }

    /// Every window with this profile follows.
    fn change_buttons(&mut self, change: impl Fn(&mut Hidden), cx: &mut Context<Self>) {
        let mut state = Hidden::clone(&self.hidden_buttons(cx));
        let dir = self.profiles.folder();
        match dir.as_ref().map(|dir| Hidden::change(dir, &change)) {
            Ok(Ok(stored)) => state = stored,
            Ok(Err(error)) => {
                change(&mut state);
                let text = format!("The hidden buttons were not saved: {error:#}");
                self.message("warn", text, cx);
            }
            Err(error) => return self.message("warn", format!("{error:#}"), cx),
        }
        if let Ok(dir) = dir {
            let known = cx.default_global::<Known>().0.get_mut();
            known.insert(dir, Rc::new(state));
        }
        #[cfg(feature = "smoke")]
        self.parts.links.forget_places();
        cx.refresh_windows();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(hidden: &[&str]) -> Bar {
        let mut state = Hidden::default();
        for name in hidden {
            state.set(VIEW, name, true);
        }
        Bar {
            menu: VIEW,
            place: None,
            hidden: Rc::new(state),
            items: Rc::default(),
            kind: rows::Place::Bar,
        }
    }

    fn check(title: &'static str, name: &str, shown: bool) -> Line {
        Line::Check {
            title: title.into(),
            name: name.into(),
            shown,
        }
    }

    #[test]
    fn the_same_button_in_two_places_has_two_names() {
        let mut button = gpui::div().id("split");
        assert_eq!(bar(&[]).id_of(&mut button), "header-split");
        let place = bar(&[]).at("group-1");
        assert_eq!(place.id_of(&mut button), "group-1-split");
    }

    #[test]
    fn a_right_click_lists_every_button_and_what_is_hidden() {
        let bar = bar(&["b", "elsewhere"]);
        assert!(bar.note("a", "First", None));
        let asked = bar.lines("a");
        assert_eq!(
            asked,
            [
                Line::Keys,
                Line::Hide("First".into()),
                Line::Break,
                check("First", "a", true),
            ]
        );
        assert!(!bar.some_hidden() && bar.above().is_empty());
        assert!(!bar.note("b", "Second", Some(Box::new(Cmd("b")))));
        assert_eq!(
            bar.lines("a")[3..],
            [
                check("First", "a", true),
                check("Second", "b", false),
                Line::Break,
                Line::Reset,
            ]
        );
        assert!(bar.some_hidden() && !bar.above().is_empty());
    }

    #[test]
    fn rows_keep_hidden_buttons_in_their_own_way() {
        let of = |kind, hidden: &[&str]| {
            let bar = Bar {
                kind,
                ..bar(hidden)
            };
            for (name, title) in [("a", "First"), ("b", "Second")] {
                bar.note(name, title, None);
            }
            bar.lines("a")
        };
        // Source Control has three dots and no reset.
        assert_eq!(
            of(rows::Place::Row, &["b"])[1..],
            [
                Line::Hide("First".into()),
                Line::Break,
                check("First", "a", true),
                check("Second", "b", false),
            ]
        );
        // Search always has one button left.
        assert!(of(rows::Place::Gone, &[]).contains(&Line::Hide("First".into())));
        assert_eq!(
            of(rows::Place::Gone, &["b"]),
            [
                Line::Keys,
                Line::Break,
                Line::Fixed("First".into()),
                check("Second", "b", false),
                Line::Break,
                Line::Reset,
            ]
        );
    }

    #[test]
    fn a_button_with_a_menu_has_no_keys() {
        let bar = bar(&[]);
        bar.note("Run or Debug...", "Run or Debug...", None);
        let lines = bar.lines("Run or Debug...");
        assert_eq!(
            lines[..2],
            [Line::Hide("Run or Debug...".into()), Line::Break]
        );
        assert_eq!(bar.lines("a")[0], Line::Keys);
    }

    #[test]
    fn the_same_command_can_be_hidden_in_one_menu_only() {
        let mut state = Hidden::default();
        state.set(VIEW, "x", true);
        assert!(state.has(VIEW, "x") && !state.has(EDITOR, "x"));
        state.set(EDITOR, "x", true);
        state.set(VIEW, "x", false);
        state.set(VIEW, "never", false);
        assert_eq!(
            serde_json::to_string(&state).unwrap(),
            r#"{"EditorTitle":["x"]}"#
        );
    }

    #[test]
    fn some_buttons_hide_until_somebody_wants_them() {
        let clear = "workbench.action.terminal.clear";
        let mut state = Hidden::default();
        assert!(state.has(VIEW, clear) && !state.has(DEBUG, clear));
        state.set(VIEW, clear, true);
        assert_eq!(state, Hidden::default());
        state.set(VIEW, clear, false);
        assert!(!state.has(VIEW, clear) && state.has(EDITOR, clear));
        let text = serde_json::to_string(&state).unwrap();
        assert_eq!(text, r#"{"ViewTitle":["workbench.action.terminal.clear"]}"#);
    }

    #[test]
    fn the_profile_keeps_hidden_buttons() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dir = dir.path();
        assert_eq!(Hidden::read(dir)?, Hidden::default());
        Hidden::change(dir, |state| state.set(VIEW, "a", true))?;
        // Another window hides another one.
        Hidden::change(dir, |state| state.set(EDITOR, "b", true))?;
        let state = Hidden::read(dir)?;
        assert!(state.has(VIEW, "a") && state.has(EDITOR, "b"));
        fs::write(dir.join(FILE), "[")?;
        assert!(Hidden::read(dir).is_err());
        let state = Hidden::change(dir, |state| state.set(VIEW, "c", true))?;
        assert!(state.has(VIEW, "c") && !state.has(VIEW, "a"));
        Ok(())
    }

    #[test]
    fn a_title_loses_its_keys_and_nothing_else() {
        for (title, short) in [
            ("Step Over (F10)", "Step Over"),
            ("Stop (⇧F5)", "Stop"),
            ("Restart (Ctrl+Shift+F5)", "Restart"),
            (
                "Create New Terminal (With Profile)",
                "Create New Terminal (With Profile)",
            ),
            ("Step Back", "Step Back"),
        ] {
            assert_eq!(plain(title), short);
        }
    }
}
