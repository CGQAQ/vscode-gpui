//! Menus, questions and hints that say their texts in the language of the app.
use super::phrase;
use crate::workbench::view::popup_menu;
use gpui::{
    Action, App, Entity, IntoElement, OwnedMenu, OwnedMenuItem, Pixels, Point, PromptButton,
    PromptLevel, SharedString, Window,
};
use gpui_kit::{
    base::input::{InputBaseState, InputContextMenuCapabilities},
    component::{
        input::{self, InputModeKind, InputState, TextareaState},
        native_menu::NativeMenu as Native,
        tooltip,
    },
};
use std::pin::Pin;

/// The same text in the language of the app.
pub(crate) fn translated(text: impl Into<SharedString>) -> SharedString {
    let text = text.into();
    match phrase(&text) {
        std::borrow::Cow::Borrowed(same) if same == text.as_ref() => text,
        other => SharedString::from(other.into_owned()),
    }
}

/// A menu of a right click or of a button. `window.menuStyle` decides whether
/// the system draws it or the app.
#[derive(Clone, Default)]
pub(crate) struct NativeMenu(Vec<OwnedMenuItem>);

impl NativeMenu {
    pub fn new() -> Self {
        Self::default()
    }

    fn item(
        mut self,
        label: SharedString,
        checked: bool,
        disabled: bool,
        action: Box<dyn Action>,
    ) -> Self {
        self.0.push(OwnedMenuItem::Action {
            name: label.into(),
            action,
            os_action: None,
            checked,
            disabled,
        });
        self
    }

    pub fn menu(self, label: impl Into<SharedString>, action: Box<dyn Action>) -> Self {
        self.item(translated(label), false, false, action)
    }

    /// A name that somebody gave is the same in every language.
    pub fn name(self, label: impl Into<SharedString>, action: Box<dyn Action>) -> Self {
        self.item(label.into(), false, false, action)
    }

    pub fn menu_with_disabled(
        self,
        label: impl Into<SharedString>,
        disabled: bool,
        action: Box<dyn Action>,
    ) -> Self {
        self.item(translated(label), false, disabled, action)
    }

    pub fn menu_with_check(
        self,
        label: impl Into<SharedString>,
        checked: bool,
        action: Box<dyn Action>,
    ) -> Self {
        self.item(translated(label), checked, false, action)
    }

    /// A name that is in the language of the app already.
    pub fn entry(
        self,
        label: SharedString,
        checked: bool,
        disabled: bool,
        action: Box<dyn Action>,
    ) -> Self {
        self.item(label, checked, disabled, action)
    }

    pub fn separator(mut self) -> Self {
        // One is enough, and none at the start.
        if !matches!(self.0.last(), None | Some(OwnedMenuItem::Separator)) {
            self.0.push(OwnedMenuItem::Separator);
        }
        self
    }

    pub fn submenu(mut self, label: impl Into<SharedString>, menu: NativeMenu) -> Self {
        self.0.push(OwnedMenuItem::Submenu(OwnedMenu {
            name: translated(label),
            items: menu.0,
            disabled: false,
        }));
        self
    }

    /// The same for a menu with such a name.
    pub fn names(mut self, label: impl Into<SharedString>, menu: NativeMenu) -> Self {
        let named = self.0.len();
        self = self.submenu("", menu);
        if let Some(OwnedMenuItem::Submenu(menu)) = self.0.get_mut(named) {
            menu.name = label.into();
        }
        self
    }

    /// Another menu below this one.
    pub fn then(mut self, more: NativeMenu) -> Self {
        if !more.is_empty() {
            self = self.separator();
            self.0.extend(more.0);
        }
        self
    }

    /// What every text offers, like `input::default_context_menu`.
    pub fn text(mut self, text: InputContextMenuCapabilities) -> Self {
        let enabled = !text.is_disabled();
        let editable = enabled && !text.is_readonly();
        if text.is_code_editor() {
            self = self
                .menu_with_disabled(
                    "Go to Definition",
                    !(enabled && text.has_definition()),
                    Box::new(input::GoToDefinition),
                )
                .menu_with_disabled(
                    "Show Code Actions",
                    !(editable && text.has_code_actions()),
                    Box::new(input::ToggleCodeActions),
                )
                .separator();
        }
        self.menu_with_disabled(
            "Cut",
            !(editable && text.is_copyable()),
            Box::new(input::Cut),
        )
        .menu_with_disabled("Copy", !text.is_copyable(), Box::new(input::Copy))
        .menu_with_disabled("Paste", !editable, Box::new(input::Paste))
        .separator()
        .menu("Select All", Box::new(input::SelectAll))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What can be chosen, also in the menus inside, for the checks of the desktop.
    #[cfg(feature = "smoke")]
    pub fn choices(&self) -> Vec<(String, Box<dyn Action>)> {
        fn add(items: &[OwnedMenuItem], all: &mut Vec<(String, Box<dyn Action>)>) {
            for item in items {
                match item {
                    OwnedMenuItem::Action {
                        name,
                        action,
                        disabled: false,
                        ..
                    } => all.push((name.to_string(), action.boxed_clone())),
                    OwnedMenuItem::Submenu(menu) => add(&menu.items, all),
                    _ => {}
                }
            }
        }
        let mut all = vec![];
        add(&self.0, &mut all);
        all
    }

    pub fn show(self, position: Point<Pixels>, window: &mut Window, cx: &mut App) {
        match popup_menu::draws(window, cx) {
            true => popup_menu::open(self.0, position, window, cx),
            false => {
                // AppKit measures without the zoom of the window.
                #[cfg(target_os = "macos")]
                let position = position * crate::webview::zoom(window) as f32;
                native(self.0).show(position, window, cx);
            }
        }
    }

    /// For the menu that a text asks for. The text shows what this returns,
    /// which is nothing if the app draws the menu or has to find its place.
    pub fn in_text(self, window: &mut Window, cx: &mut App) -> Native {
        if !popup_menu::draws(window, cx) && !finds_place(window) {
            return native(self.0);
        }
        let position = window.mouse_position();
        window.defer(cx, move |window, cx| self.show(position, window, cx));
        Native::new()
    }
}

/// Whether a menu of the system would be in the wrong place of a zoomed window.
fn finds_place(window: &Window) -> bool {
    cfg!(target_os = "macos") && crate::webview::zoom(window) != 1.
}

/// The menu of a text that has nothing of its own in it.
pub(crate) fn text_menu<M: InputModeKind>(
    state: &Entity<InputBaseState<M>>,
) -> impl Fn(Native, &mut Window, &mut App) -> Native + 'static {
    let state = state.downgrade();
    move |menu, window, cx| {
        let Some(state) = state.upgrade() else {
            return menu;
        };
        let state = state.read(cx);
        let text = state.context_menu_capabilities();
        if popup_menu::draws(window, cx) || finds_place(window) {
            return NativeMenu::new().text(text).in_text(window, cx);
        }
        let word = state.context_menu_misspelling(cx);
        input::default_context_menu(input::spelling_context_menu(menu, word.as_ref()), text)
    }
}

/// A field for one line.
pub(crate) struct Input;

impl Input {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(state: &Entity<InputState>) -> input::Input {
        input::Input::new(state).context_menu(text_menu(state))
    }
}

/// A field for several lines.
pub(crate) struct Textarea;

impl Textarea {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(state: &Entity<TextareaState>) -> input::Textarea {
        input::Textarea::new(state).context_menu(text_menu(state))
    }
}

/// The same menu for the system.
fn native(items: Vec<OwnedMenuItem>) -> Native {
    items
        .into_iter()
        .fold(Native::new(), |menu, item| match item {
            OwnedMenuItem::Separator => menu.separator(),
            OwnedMenuItem::Submenu(inner) => menu.submenu(inner.name, native(inner.items)),
            OwnedMenuItem::Action {
                name,
                action,
                checked,
                disabled,
                ..
            } => match checked {
                true => menu.menu_with_check(name, true, action),
                false => menu.menu_with_disabled(name, disabled, action),
            },
            // Only the bar at the top of macOS has these.
            OwnedMenuItem::SystemMenu(_) => menu,
        })
}

/// The text beside the pointer.
pub(crate) struct Tooltip;

impl Tooltip {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(text: impl Into<SharedString>) -> tooltip::Tooltip {
        tooltip::Tooltip::new(translated(text))
    }

    pub fn element<E: IntoElement>(
        draw: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> tooltip::Tooltip {
        tooltip::Tooltip::element(draw)
    }
}

/// The window went away without an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Unanswered;

impl std::fmt::Display for Unanswered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Nobody answered")
    }
}

impl std::error::Error for Unanswered {}

type Answer = Pin<Box<dyn Future<Output = Result<usize, Unanswered>>>>;

pub(crate) trait Ask {
    /// A question of the app. The answer is the place of its button.
    fn ask(
        &mut self,
        level: PromptLevel,
        question: &str,
        detail: Option<&str>,
        answers: &[impl Clone + Into<PromptButton>],
        cx: &mut App,
    ) -> Answer;
}

impl Ask for Window {
    fn ask(
        &mut self,
        level: PromptLevel,
        question: &str,
        detail: Option<&str>,
        answers: &[impl Clone + Into<PromptButton>],
        cx: &mut App,
    ) -> Answer {
        let answers = answers.iter().map(|answer| match answer.clone().into() {
            PromptButton::Ok(text) => PromptButton::Ok(translated(text)),
            PromptButton::Cancel(text) => PromptButton::Cancel(translated(text)),
            PromptButton::Other(text) => PromptButton::Other(translated(text)),
        });
        let answers: Vec<_> = answers.collect();
        let detail = detail.map(phrase);
        let answer = self.prompt(level, &phrase(question), detail.as_deref(), &answers, cx);
        Box::pin(async move { answer.await.map_err(|_| Unanswered) })
    }
}
