//! Menus, questions and hints that say their texts in the language of the app.
use super::phrase;
use gpui::{
    Action, App, IntoElement, Pixels, Point, PromptButton, PromptLevel, SharedString, Window,
};
use gpui_kit::{
    base::input::InputContextMenuCapabilities,
    component::{input, native_menu::NativeMenu as Native, tooltip},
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

/// A menu that the system draws.
#[derive(Default)]
pub(crate) struct NativeMenu(Native);

impl NativeMenu {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn menu(self, label: impl Into<SharedString>, action: Box<dyn Action>) -> Self {
        Self(self.0.menu(translated(label), action))
    }

    /// A name that somebody gave is the same in every language.
    pub fn name(self, label: impl Into<SharedString>, action: Box<dyn Action>) -> Self {
        Self(self.0.menu(label, action))
    }

    pub fn menu_with_disabled(
        self,
        label: impl Into<SharedString>,
        disabled: bool,
        action: Box<dyn Action>,
    ) -> Self {
        Self(
            self.0
                .menu_with_disabled(translated(label), disabled, action),
        )
    }

    pub fn menu_with_check(
        self,
        label: impl Into<SharedString>,
        checked: bool,
        action: Box<dyn Action>,
    ) -> Self {
        Self(self.0.menu_with_check(translated(label), checked, action))
    }

    pub fn separator(self) -> Self {
        Self(self.0.separator())
    }

    pub fn submenu(self, label: impl Into<SharedString>, menu: NativeMenu) -> Self {
        Self(self.0.submenu(translated(label), menu.0))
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

    pub fn show(self, position: Point<Pixels>, window: &mut Window, cx: &mut App) {
        self.0.show(position, window, cx);
    }
}

/// For the menus that a text asks for.
impl From<NativeMenu> for Native {
    fn from(menu: NativeMenu) -> Self {
        menu.0
    }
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
