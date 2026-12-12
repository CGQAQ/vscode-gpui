//! Native quick input state belongs to one prompt. Late validation results
//! must never approve an edit or a different extension's next prompt.
use super::*;

#[derive(Default)]
pub(super) struct State {
    pub options: host::PickOptions,
    pub validation: Option<host::InputValidation>,
    revision: u64,
    pending: bool,
    accept: bool,
    timer: Option<Task<()>>,
}

impl State {
    pub fn new(options: host::PickOptions) -> Self {
        Self {
            options,
            ..Self::default()
        }
    }

    pub fn can_accept(&mut self) -> bool {
        if self.pending {
            self.accept = true;
            return false;
        }
        self.validation.as_ref().is_none_or(|v| v.severity != 3)
    }
}

// VS Code supplies UTF-16 offsets. Clamp out-of-range values and never put
// GPUI's byte selection inside a surrogate pair.
pub(super) fn selection(value: &str, selection: Option<[usize; 2]>) -> std::ops::Range<usize> {
    let Some([a, b]) = selection else {
        return 0..value.len();
    };
    let byte = |offset| {
        let mut units = 0;
        for (i, ch) in value.char_indices() {
            units += ch.len_utf16();
            if units > offset {
                return i;
            }
        }
        value.len()
    };
    byte(a.min(b))..byte(a.max(b))
}

impl Workbench {
    pub(super) fn clear_masked_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.query.read(cx).presentation().is_masked() {
            self.query.update(cx, |q, cx| {
                // set_value clears selection, undo history and IME state.
                q.set_value(String::new(), window, cx);
                q.set_masked(false, window, cx);
            });
        }
    }

    pub(super) fn input_changed(&mut self, cx: &mut Context<Self>) {
        let Some(Picker::Extension { input, .. }) = &mut self.picker else {
            return;
        };
        let Some(id) = input.options.validator else {
            return;
        };
        input.revision += 1;
        let revision = input.revision;
        input.accept = false;
        input.pending = true;
        input.validation = None;
        input.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(125)).await;
            let _ = this.update(cx, |app, cx| {
                if let Some(Picker::Extension { input, .. }) = &app.picker
                    && input.options.validator == Some(id) && input.revision == revision {
                    let value = app.query.read(cx).value();
                    app.send(json!({"type":"validateInput","id":id,"revision":revision,"value":value.as_ref()}));
                }
            });
        }));
    }

    pub(super) fn input_validated(
        &mut self,
        id: u64,
        revision: u64,
        validation: Option<host::InputValidation>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Picker::Extension { input, .. }) = &mut self.picker else {
            return;
        };
        if input.options.validator != Some(id) || input.revision != revision || !input.pending {
            return;
        }
        input.pending = false;
        input.validation = validation;
        if std::mem::take(&mut input.accept) {
            self.choose(self.selected, window, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf16_selection_is_bounded_and_normalized() {
        assert_eq!(selection("a🌍b", Some([1, 3])), 1..5);
        assert_eq!(selection("a🌍b", Some([3, 1])), 1..5);
        assert_eq!(selection("a🌍b", Some([2, 2])), 1..1);
        assert_eq!(selection("a🌍b", Some([3, usize::MAX])), 5..6);
        assert_eq!(selection("a🌍b", None), 0..6);
    }
}
