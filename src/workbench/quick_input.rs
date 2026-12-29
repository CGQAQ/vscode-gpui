//! Native quick input state belongs to one prompt. Late validation results
//! must never approve an edit or a different extension's next prompt.
use super::*;

mod live;
pub(super) mod matching;

use live::Live;
pub(super) use live::name_groups;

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
    pub live: Live,
}

/// Rows of the app itself name each group once, at its first row, and keep
/// their order. Those that are always there move to the end as soon as somebody
/// types. In a list without groups, the best match comes first instead.
pub(super) fn arrange(list: &mut [picker::Choice], items: &[host::PickItem], typed: bool) {
    let item = |choice: &picker::Choice| items.iter().find(|item| item.handle == choice.index);
    if typed && items.iter().all(|item| item.group.is_none()) {
        return;
    }
    if typed {
        list.sort_by_key(|choice| item(choice).is_some_and(|item| item.always_show));
    }
    for choice in &mut *list {
        choice.score = 0;
    }
    name_groups(list, items);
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
        // An extension decides itself what a mistake means.
        if self.options.live.is_some() {
            return true;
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
        let live = options.live;
        let opening = live.is_none_or(|live| live.opening);
        if opening {
            self.pick_with_query(picker, value.as_deref().unwrap_or_default(), window, cx);
            self.apply_live(cx);
        } else {
            let session = live.map(|live| live.session);
            self.update_live(picker, value, window, cx);
            if self.live_input().map(|live| live.session) != session {
                return;
            }
        }
        if range.is_some() || opening {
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
        self.preview_terminal_link(cx);
        self.preview_run(cx);
        self.custom_symbol_preview(cx);
        self.listed_signal();
        self.focus_live();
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
            cx.notify();
        }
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
        let count = names.len();
        input.rename_names = names;
        self.speak(&format!("Received {count} rename suggestions"), cx);
        self.filter(cx);
        if let Some(name) = focused
            && let Some(index) = self.choices.iter().position(|row| row.title == name)
        {
            self.selected = index;
            self.choice_scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_keep_their_order_only_in_groups() {
        let item = |handle, group: Option<&str>, always_show| host::PickItem {
            handle,
            group: group.map(str::to_owned),
            always_show,
            ..Default::default()
        };
        let choice = |(index, score)| picker::Choice {
            index,
            score,
            ..Default::default()
        };
        let list = || [(0, 9), (1, 5), (2, 7), (3, 1)].map(choice).to_vec();
        let shown = |list: Vec<picker::Choice>| {
            let row = |row: &picker::Choice| {
                let group = row.group.as_ref().map(|group| group.to_string());
                (row.index, row.score, group)
            };
            list.iter().map(row).collect::<Vec<_>>()
        };
        let (a, b) = (Some("a"), Some("b"));
        let items = [
            item(0, None, true),
            item(1, a, false),
            item(2, a, false),
            item(3, b, false),
        ];
        let name = |name: &str| Some(name.to_owned());
        let mut rows = list();
        arrange(&mut rows, &items, false);
        let all = [
            (0, 0, None),
            (1, 0, name("a")),
            (2, 0, None),
            (3, 0, name("b")),
        ];
        assert_eq!(shown(rows), all);
        let mut rows = list();
        arrange(&mut rows, &items, true);
        let all = [
            (1, 0, name("a")),
            (2, 0, None),
            (3, 0, name("b")),
            (0, 0, name("")),
        ];
        assert_eq!(shown(rows), all);
        let items = [0, 1, 2, 3].map(|handle| item(handle, None, false));
        let mut rows = list();
        arrange(&mut rows, &items, true);
        assert_eq!(shown(rows)[1], (1, 5, None));
    }

    #[test]
    fn utf16_selection_is_bounded_and_normalized() {
        assert_eq!(selection("a🌍b", Some([1, 3])), 1..5);
        assert_eq!(selection("a🌍b", Some([3, 1])), 1..5);
        assert_eq!(selection("a🌍b", Some([2, 2])), 1..1);
        assert_eq!(selection("a🌍b", Some([3, usize::MAX])), 5..6);
        assert_eq!(selection("a🌍b", None), 0..6);
    }
}
