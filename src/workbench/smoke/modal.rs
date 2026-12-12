//! Exercise Window::prompt without showing a system sheet or requesting
//! user input. GPUI delivers the same PromptResponse as a clicked button.
use super::*;
use gpui::{EventEmitter, PromptButton, PromptResponse};

struct HiddenPrompt(FocusHandle);
impl EventEmitter<PromptResponse> for HiddenPrompt {}

impl Focusable for HiddenPrompt {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.0.clone()
    }
}

impl Render for HiddenPrompt {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::div()
    }
}

struct Record {
    level: PromptLevel,
    text: String,
    detail: Option<String>,
    buttons: Vec<PromptButton>,
}

#[derive(Default)]
pub(in crate::workbench) struct MessageProbe(Vec<Record>);
impl gpui::Global for MessageProbe {}

pub(super) fn install(cx: &mut App) {
    cx.set_global(MessageProbe::default());
    cx.set_prompt_builder(|level, text, detail, buttons, handle, window, cx| {
        let probe = cx.global_mut::<MessageProbe>();
        let answer = match probe.0.len() {
            0 => 0, // synthetic OK
            1 => 1, // second of two identically named actions
            _ => buttons
                .iter()
                .position(PromptButton::is_cancel)
                .unwrap_or(0),
        };
        probe.0.push(Record {
            level,
            text: text.into(),
            detail: detail.map(str::to_string),
            buttons: buttons.to_vec(),
        });
        let view = cx.new(|cx| HiddenPrompt(cx.focus_handle()));
        let prompt = handle.with_view(view.clone(), window, cx);
        cx.defer(move |cx| view.update(cx, |_, cx| cx.emit(PromptResponse(answer))));
        prompt
    });
}

pub(super) fn verify(cx: &App) {
    let prompts = &cx.global::<MessageProbe>().0;
    assert_eq!(prompts.len(), 3);
    assert_eq!(prompts[0].level, PromptLevel::Info);
    assert_eq!(prompts[0].text, "Sync complete");
    assert_eq!(prompts[0].buttons, [PromptButton::ok("OK")]);
    assert_eq!(prompts[1].level, PromptLevel::Warning);
    assert_eq!(
        prompts[1].detail.as_deref(),
        Some("Two copies remain.\nChoose one.")
    );
    let label = if cfg!(windows) {
        "&Save && exit"
    } else {
        "Save & exit"
    };
    assert_eq!(
        prompts[1].buttons,
        [
            PromptButton::new(label),
            PromptButton::new(label),
            PromptButton::cancel("Stay")
        ]
    );
    assert_eq!(prompts[2].level, PromptLevel::Critical);
    assert_eq!(
        prompts[2].buttons,
        [PromptButton::new("Retry"), PromptButton::cancel("Ignore")]
    );
}
