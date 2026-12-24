//! Questions that the app draws itself. `window.dialogStyle` chooses between
//! them and those of the system.
use super::*;
use gpui::{
    App, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Keystroke, PromptButton, PromptHandle,
    PromptLevel, PromptResponse, RenderablePromptHandle, ScrollHandle, Subscription, WeakEntity,
    relative,
};

pub(in crate::workbench) const SETTING: &str = "window.dialogStyle";

/// All windows ask in the same way.
pub(in crate::workbench) fn sync(drawn: bool, cx: &mut App) {
    // Workflows answer the questions of the app with a builder of their own.
    if crate::workbench::services::smoke_test() && !drawn {
        return;
    }
    match drawn {
        true => cx.set_prompt_builder(build),
        false => cx.reset_prompt_builder(),
    }
}

fn build(
    level: PromptLevel,
    question: &str,
    detail: Option<&str>,
    answers: &[PromptButton],
    handle: PromptHandle,
    w: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let owner = popup_menu::workbench_of(w, cx);
    let cancel = answers.iter().position(PromptButton::is_cancel);
    let dialog = cx.new(|cx| Dialog {
        level,
        question: question.to_owned().into(),
        detail: detail.map(|text| text.to_owned().into()),
        order: arranged(answers.len(), cancel, cfg!(windows)),
        cancel: cancel.or((answers.len() == 1).then_some(0)),
        answers: answers
            .iter()
            .map(|answer| answer.label().clone())
            .collect(),
        at: 0,
        keys: false,
        escape: false,
        focus: cx.focus_handle(),
        scroll: ScrollHandle::new(),
        owner,
        _keys: Dialog::take_keys(w, cx),
    });
    handle.with_view(dialog, w, cx)
}

/// The answers from left to right, as each system arranges them.
fn arranged(count: usize, cancel: Option<usize>, windows: bool) -> Vec<usize> {
    let mut order: Vec<_> = (0..count).collect();
    if count < 2 {
        return order;
    }
    if let Some(cancel) = cancel {
        order.remove(cancel);
        order.insert(if windows { order.len() } else { 1 }, cancel);
    }
    if !windows {
        order.reverse();
    }
    order
}

struct Dialog {
    level: PromptLevel,
    question: SharedString,
    detail: Option<SharedString>,
    answers: Vec<SharedString>,
    /// Which answer is where.
    order: Vec<usize>,
    /// What closing the dialog means.
    cancel: Option<usize>,
    /// The answer that Enter gives.
    at: usize,
    /// The keyboard has moved, so its place needs a line around it.
    keys: bool,
    escape: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
    owner: Option<WeakEntity<Workbench>>,
    _keys: Subscription,
}

impl EventEmitter<PromptResponse> for Dialog {}

impl Focusable for Dialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Dialog {
    /// Nothing behind the dialog may get a key, also if a shortcut has it.
    fn take_keys(w: &Window, cx: &mut Context<Self>) -> Subscription {
        let (window, this) = (w.window_handle(), cx.weak_entity());
        cx.intercept_keystrokes(move |event, w, cx| {
            if w.window_handle() != window {
                return;
            }
            let stroke = &event.keystroke;
            let taken = this.update(cx, |dialog, cx| {
                let has_keyboard = dialog.focus.is_focused(w);
                w.focus(&dialog.focus, cx);
                !has_keyboard || dialog.key(stroke, cx)
            });
            if taken.unwrap_or(false) {
                w.prevent_default();
                cx.stop_propagation();
            }
        })
    }

    fn answer(&mut self, answer: Option<usize>, cx: &mut Context<Self>) {
        if let Some(answer) = answer {
            cx.emit(PromptResponse(answer));
        }
    }

    fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        let count = self.order.len();
        let at = self.order.iter().position(|&answer| answer == self.at);
        let next = (at.unwrap_or(0) + if back { count - 1 } else { 1 }) % count;
        self.at = self.order[next];
        self.keys = true;
        cx.notify();
    }

    /// The keys that give an answer. One that is still held down from before
    /// gives none.
    fn press(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if event.is_held || event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "enter" | "space" => self.answer(Some(self.at), cx),
            // It closes when the key comes up, so nothing else gets that.
            "escape" => self.escape = true,
            _ => {}
        }
    }

    /// Returns whether this was all that the key does.
    fn key(&mut self, stroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let mods = stroke.modifiers;
        match stroke.key.as_str() {
            "alt" | "shift" | "control" | "platform" | "function" => return false,
            "enter" | "space" | "escape" if !mods.modified() => return false,
            "tab" if !mods.control && !mods.alt && !mods.platform => self.step(mods.shift, cx),
            "left" if !mods.modified() => self.step(true, cx),
            "right" if !mods.modified() => self.step(false, cx),
            "up" if !mods.modified() => self.scroll_by(-40., cx),
            "down" if !mods.modified() => self.scroll_by(40., cx),
            // The usual key for "Don't Save" on macOS.
            "d" if cfg!(target_os = "macos") && mods.platform => {
                let second = (self.answers.len() > 1 && self.cancel != Some(1)).then_some(1);
                self.answer(second, cx);
            }
            _ => {}
        }
        true
    }

    fn scroll_by(&mut self, by: f32, cx: &mut Context<Self>) {
        let mut at = self.scroll.offset();
        at.y = (at.y - px(by)).clamp(-self.scroll.max_offset().y, px(0.));
        self.scroll.set_offset(at);
        cx.notify();
    }

    fn button(&self, answer: usize, w: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let main = answer == 0;
        let ink = |key, dark, light| gpui::rgba(theme::ink(cx, key, dark, light));
        let hover = ink("button.secondaryHoverBackground", 0x323637ff, 0xffffffff);
        let label = self.answers[answer].clone();
        let lit = self.keys && self.at == answer && self.focus.is_focused(w);
        let edge = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
        div()
            // The line around it has some space in between.
            .p(px(2.))
            .m(px(2.))
            .rounded(px(5.))
            .border_1()
            .border_color(gpui::rgba(if lit { edge << 8 | 0xff } else { 0 }))
            .min_w_0()
            .id(("dialog-answer", answer))
            .child(
                row()
                    .id("face")
                    .min_w_0()
                    .h(px(26.))
                    .px(px(12.))
                    .text_size(px(12.))
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .map(|s| match main {
                        true => s.filled(colors).hover(|s| s.bg(rgb(colors.button_hover))),
                        false => s
                            .bg(ink(
                                "button.secondaryBackground",
                                colors.hover << 8 | 0xff,
                                colors.hover << 8 | 0xff,
                            ))
                            .text_color(ink(
                                "button.secondaryForeground",
                                colors.text << 8 | 0xff,
                                colors.text << 8 | 0xff,
                            ))
                            .lined(theme::ink(cx, "button.secondaryBorder", 0, 0))
                            .hover(move |s| s.bg(hover)),
                    })
                    .named(Role::Button, label.clone())
                    .when(self.at == answer, |s| s.aria_active_descendant())
                    .child(div().truncate().child(label))
                    .on_click(cx.listener(move |dialog, _, _, cx| dialog.answer(Some(answer), cx))),
            )
    }
}

impl Render for Dialog {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        let back = theme::color(cx, "editorWidget.background", colors.editor, colors.sidebar);
        let text = theme::color(cx, "editorWidget.foreground", back, colors.text);
        let (glyph, name, tint) = match self.level {
            PromptLevel::Info => (
                icons::INFO,
                "Info",
                theme::tint(cx, "problemsInfoIcon.foreground", 0x59a4f9, 0x0063d3),
            ),
            PromptLevel::Warning => (
                icons::WARNING,
                "Warning",
                theme::tint(cx, "problemsWarningIcon.foreground", 0xe5ba7d, 0xb69500),
            ),
            PromptLevel::Critical => (
                icons::ERROR,
                "Error",
                theme::tint(cx, "problemsErrorIcon.foreground", 0xf48771, 0xad0707),
            ),
        };
        let size = w.viewport_size();
        let spoken = roles::words([
            name,
            &self.question,
            self.detail.as_deref().unwrap_or_default(),
        ]);
        let question = self.detail.as_ref().map(|_| {
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .min_h(px(22.))
                .mb(px(4.))
                .child(self.question.clone())
        });
        let detail = self.detail.clone().unwrap_or_else(|| self.question.clone());
        let close = self.cancel.map(|cancel| {
            tool_button("dialog-close", "Close Dialog", cx)
                .size(px(20.))
                .child(icon(icons::CLOSE, 16., text))
                .on_click(cx.listener(move |dialog, _, _, cx| dialog.answer(Some(cancel), cx)))
        });
        let buttons: Vec<_> = (self.order.iter())
            .map(|&answer| self.button(answer, w, cx))
            .collect();
        div()
            .size_full()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(gpui::rgba(0x00000080))
            .text_size(px(13.))
            .text_color(rgb(text))
            .child(
                col()
                    .id("dialog")
                    .role(Role::AlertDialog)
                    .aria_label(spoken)
                    .track_focus(&self.focus)
                    .key_context("Dialog")
                    .on_key_down(cx.listener(Self::press))
                    .on_key_up(cx.listener(|dialog, event: &gpui::KeyUpEvent, _, cx| {
                        if event.keystroke.key == "escape" && std::mem::take(&mut dialog.escape) {
                            dialog.answer(dialog.cancel, cx);
                        }
                    }))
                    .relative()
                    .min_w(px(480.).min(size.width * 0.9))
                    .max_w((size.width * 0.9).min(px(720.)))
                    .max_h(size.height * 0.9)
                    .p(px(8.))
                    .rounded(px(12.))
                    .bg(rgb(back))
                    .border_1()
                    .border_color(theme::line(cx, "contrastBorder"))
                    .raised(colors)
                    .children(self.owner.clone().and_then(cutout))
                    .child(
                        row()
                            .h(px(24.))
                            .flex_shrink_0()
                            .justify_end()
                            .children(close),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .pl(px(12.))
                            .pr(px(8.))
                            .child(div().flex_shrink_0().child(icon(glyph, 24., tint)))
                            .child(
                                col()
                                    .id("dialog-text")
                                    .flex_1()
                                    .min_w_0()
                                    .pl(px(12.))
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .children(question)
                                    .child(div().line_height(px(20.)).child(detail)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .flex_shrink_0()
                            .justify_end()
                            .pt(px(16.))
                            // Long answers begin below the text.
                            .ml(px(44.))
                            .max_w(relative(1.))
                            .children(buttons),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_system_has_its_place_for_cancel() {
        // Save, Don't Save, Cancel.
        assert_eq!(arranged(3, Some(2), true), [0, 1, 2]);
        assert_eq!(arranged(3, Some(2), false), [1, 2, 0]);
        assert_eq!(arranged(3, Some(0), true), [1, 2, 0]);
        assert_eq!(arranged(2, None, true), [0, 1]);
        assert_eq!(arranged(2, None, false), [1, 0]);
        assert_eq!(arranged(1, Some(0), false), [0]);
    }
}
