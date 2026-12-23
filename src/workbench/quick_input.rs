//! Native quick input state belongs to one prompt. Late validation results
//! must never approve an edit or a different extension's next prompt.
use super::*;

/// What a value of the app itself may be. Nothing if it is fine.
pub(super) type Check = Box<dyn Fn(&str) -> Option<host::InputValidation>>;

#[derive(Default)]
pub(super) struct State {
    /// The app asked, and no extension waits for a reply.
    pub answer: Option<async_channel::Sender<Value>>,
    pub check: Option<Check>,
    pub options: host::PickOptions,
    pub validation: Option<host::InputValidation>,
    pub rename_names: Vec<host::RenameName>,
    rename_value: String,
    revision: u64,
    pending: bool,
    accept: bool,
    timer: Option<Task<()>>,
}

impl State {
    pub fn new(mut options: host::PickOptions) -> Self {
        Self {
            validation: options.validation.take(),
            options,
            ..Self::default()
        }
    }

    pub fn can_accept(&mut self) -> bool {
        if self.options.disabled {
            return false;
        }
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
    pub(super) fn live_input(&self) -> Option<host::LiveInput> {
        self.picker.as_ref()?.input()?.options.live
    }

    /// Press the Back button of an extension's input, if it has one.
    pub(super) fn press_back(&self) {
        let Some(input) = self.picker.as_ref().and_then(Picker::input) else {
            return;
        };
        let back = input
            .options
            .buttons
            .iter()
            .any(|button| button.handle == -1);
        let (true, Some(live)) = (back, input.options.live) else {
            return;
        };
        self.send(json!({"type":"quickInput","session":live.session,"revision":live.revision,"action":"button","handle":-1}));
    }

    pub(super) fn open_extension_input(
        &mut self,
        mut picker: Picker,
        value: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Picker::Extension { input, .. } = &mut picker
            && input.options.rename_session.is_some()
        {
            input.rename_value = value.clone().unwrap_or_default();
        }
        let options = &picker.input().unwrap().options;
        let range = options.selection;
        let select_default =
            options.live.is_none() || options.live.is_some_and(|live| live.opening);
        if let Some(live) = options.live
            && !live.opening
        {
            // Updates are patches to a visible lifetime. Never reopen a
            // dismissed picker or replace the user's in-flight typing.
            if !self
                .live_input()
                .is_some_and(|old| old.session == live.session && old.revision <= live.revision)
            {
                return;
            }
            let hint = picker.prompt();
            self.query.update(cx, |q, cx| {
                q.set_masked(options.password, window, cx);
                q.set_placeholder(
                    if hint.contains(['\n', '\r']) {
                        String::new()
                    } else {
                        hint.to_owned()
                    },
                    window,
                    cx,
                );
                if let Some(value) = value {
                    q.set_value(value, window, cx);
                }
            });
            self.picker = Some(picker);
            self.filter(cx);
        } else {
            self.pick_with_query(picker, value.as_deref().unwrap_or_default(), window, cx);
        }
        if range.is_some() || select_default {
            self.query.update(cx, |q, cx| {
                q.set_selected_range(selection(&q.value(), range), cx)
            });
        }
    }

    pub(super) fn quick_event(&self, live: host::LiveInput, action: &str, value: Value) {
        self.send(json!({"type":"quickInput","session":live.session,"revision":live.revision,"action":action,"value":value}));
    }

    pub(super) fn choice_focused(&mut self, cx: &mut Context<Self>) {
        self.preview_choice(cx);
        self.preview_theme_row(cx);
        self.custom_symbol_preview(cx);
        self.listed_signal();
        let Some(Picker::Extension {
            input,
            items: Some(_),
            ..
        }) = &self.picker
        else {
            return;
        };
        let active = self.choices.get(self.selected).map(|row| row.index);
        if let Some(live) = input.options.live {
            self.quick_event(live, "active", json!(active.as_slice()));
        } else if let (Some(id), Some(handle)) = (input.options.focus_id, active) {
            self.send(json!({"type":"focusPick","id":id,"handle":handle}));
        }
    }

    pub(super) fn accept_live_input(&mut self, ix: usize, cx: &mut Context<Self>) -> bool {
        let Some(live) = self.live_input() else {
            return false;
        };
        if let Some(Picker::Extension {
            checked,
            items: Some(_),
            ..
        }) = &self.picker
        {
            if let Some(checked) = checked {
                self.quick_event(live, "selection", json!(checked));
            } else {
                let Some(index) = self.choices.get(ix).map(|choice| choice.index) else {
                    return true;
                };
                self.selected = ix;
                self.choice_focused(cx);
                self.quick_event(live, "selection", json!([index]));
            }
        }
        // The extension can change steps, update its validation message or
        // keep the picker open. Only hide() or user dismissal ends it.
        self.quick_event(live, "accept", Value::Null);
        cx.notify();
        true
    }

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
        if let Some(session) = input.options.rename_session {
            let value = self.query.read(cx).value();
            if input.rename_value != value.as_ref() {
                input.rename_value = value.to_string();
                if input.options.busy {
                    self.request_rename_suggestions(session, true, cx);
                }
            }
            return;
        }
        if let Some(check) = &input.check {
            input.validation = check(&self.query.read(cx).value());
            return cx.notify();
        }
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

    pub(super) fn rename_session(&self) -> Option<u64> {
        self.picker.as_ref()?.input()?.options.rename_session
    }

    pub(super) fn request_rename_suggestions(
        &mut self,
        session: u64,
        cancel: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(Picker::Extension { input, .. }) = &mut self.picker else {
            return;
        };
        if input.options.rename_session != Some(session) {
            return;
        }
        input.revision += 1;
        input.options.busy = !cancel;
        let revision = input.revision;
        let value = self.query.read(cx).value();
        self.send(
            json!({"type":"renameSuggestions", "session":session, "revision":revision,
            "value":value.as_ref(), "cancel":cancel}),
        );
        cx.notify();
    }

    pub(super) fn receive_rename_suggestions(
        &mut self,
        session: u64,
        revision: u64,
        names: Vec<host::RenameName>,
        cx: &mut Context<Self>,
    ) {
        let Some(Picker::Extension { input, .. }) = &mut self.picker else {
            return;
        };
        if input.options.rename_session != Some(session)
            || input.revision != revision
            || !input.options.busy
        {
            return;
        }
        // A refresh can prepend rows. Keep a keyboard selection by name.
        let focused = self.choices.get(self.selected).map(|row| row.title.clone());
        input.options.busy = false;
        input.rename_names = names;
        self.filter(cx);
        if let Some(name) = focused
            && let Some(index) = self.choices.iter().position(|row| row.title == name)
        {
            self.selected = index;
            self.choice_scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
        }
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
