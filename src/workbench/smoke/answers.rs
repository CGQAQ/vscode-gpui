//! Answers for native questions, given in advance. A question that a check
//! does not expect fails it.
use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, Global, PromptButton, PromptResponse,
    Render, Window, div, prelude::*,
};
use std::collections::VecDeque;

struct Answers(VecDeque<(String, String)>);
impl Global for Answers {}

struct Answer(FocusHandle);
impl EventEmitter<PromptResponse> for Answer {}
impl Focusable for Answer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.0.clone()
    }
}
impl Render for Answer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub(in crate::workbench) fn install(cx: &mut App) {
    cx.set_global(Answers(VecDeque::new()));
    cx.set_prompt_builder(|_, text, _, buttons, handle, w, cx| {
        let (question, button) = cx
            .global_mut::<Answers>()
            .0
            .pop_front()
            .unwrap_or_else(|| panic!("Unexpected question: {text}"));
        assert_eq!(text, question);
        let index = buttons
            .iter()
            .position(|label| {
                *label == PromptButton::from(button.as_str())
                    || *label == PromptButton::cancel(button.clone())
                    || *label == PromptButton::ok(button.clone())
            })
            .unwrap_or_else(|| panic!("{text} has no button {button}"));
        let view = cx.new(|cx| Answer(cx.focus_handle()));
        let prompt = handle.with_view(view.clone(), w, cx);
        cx.defer(move |cx| view.update(cx, |_, cx| cx.emit(PromptResponse(index))));
        prompt
    });
}

/// The same with the questions of extensions. Other checks leave them open.
pub(in crate::workbench) fn install_all(cx: &mut App) {
    cx.set_global(super::MessageProbe::default());
    install(cx);
}

/// The next question, and the button that answers it.
pub(in crate::workbench) fn expect(cx: &mut App, question: &str, button: &str) {
    let answers = &mut cx.global_mut::<Answers>().0;
    answers.push_back((question.to_owned(), button.to_owned()));
}

/// Whether every question was asked.
pub(in crate::workbench) fn done(cx: &App) -> bool {
    cx.global::<Answers>().0.is_empty()
}
