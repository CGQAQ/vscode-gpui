//! Lists and text fields that an extension keeps open and changes. It hears
//! of active and selected rows as often, and in the same order, as in VS Code.
use super::*;
use std::time::Instant;

/// Lists that are filled at once would flash.
const BUSY: Duration = Duration::from_millis(800);

#[derive(Default)]
pub(in crate::workbench) struct Live {
    /// The active rows by their handles. There can be several, or none.
    pub active: Vec<usize>,
    /// What was last selected in a list without boxes.
    selected: Vec<usize>,
    /// The rows belong to this text.
    typed: String,
    busy: Option<(Instant, Task<()>)>,
}

impl State {
    /// It has been busy for so long that people should see it.
    pub fn is_slow(&self) -> bool {
        (self.live.busy.as_ref()).is_some_and(|(since, _)| since.elapsed() >= BUSY)
    }
}

/// The rows at the start of each group get its name. Rows that move while
/// somebody types don't stay together, so they have none.
pub(in crate::workbench) fn name_groups(list: &mut [picker::Choice], items: &[host::PickItem]) {
    let groups = items
        .iter()
        .map(|item| (item.handle, item.group.as_deref()));
    let groups: BTreeMap<_, _> = groups.collect();
    let mut last = None;
    for (ix, choice) in list.iter_mut().enumerate() {
        let group = groups.get(&choice.index).copied().flatten();
        if ix > 0 && group != last || ix == 0 && group.is_some() {
            choice.group = Some(group.unwrap_or_default().to_owned().into());
        }
        last = group;
    }
}

impl Workbench {
    /// Whether the list of an extension shows this row as active.
    pub(in crate::workbench) fn is_active_row(&self, ix: usize) -> bool {
        let input = self.picker.as_ref().and_then(Picker::input);
        match input.filter(|input| input.options.live.is_some()) {
            Some(input) => (self.choices.get(ix))
                .is_some_and(|choice| input.live.active.contains(&choice.index)),
            None => ix == self.selected,
        }
    }

    /// Changes what an open list or field shows. Updates never open one that
    /// is gone, and they leave alone what somebody types.
    pub(super) fn update_live(
        &mut self,
        mut new: Picker,
        value: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Picker::Extension { checked, input, .. } = &mut new else {
            return;
        };
        let Some(live) = input.options.live else {
            return;
        };
        let is_older =
            |old: host::LiveInput| old.session == live.session && old.revision <= live.revision;
        if !self.live_input().is_some_and(is_older) {
            return;
        }
        let Some(Picker::Extension {
            checked: old_checked,
            input: mut old,
            ..
        }) = self.picker.take()
        else {
            return;
        };
        input.live = std::mem::take(&mut old.live);
        let mut unselected = false;
        if live.fresh {
            unselected = !std::mem::take(&mut input.live.selected).is_empty()
                || old_checked.is_some_and(|old| !old.is_empty());
        } else if let (Some(checked), Some(old)) = (checked, old_checked) {
            *checked = old;
        }
        let password = input.options.password;
        let hint = match new.prompt() {
            hint if hint.contains(['\n', '\r']) => String::new(),
            hint => phrase(hint).into_owned(),
        };
        let changed = value.clone();
        self.query.update(cx, |q, cx| {
            q.set_masked(password, w, cx);
            q.set_placeholder(hint, w, cx);
            if let Some(value) = value {
                q.set_value(value, w, cx);
            }
        });
        self.picker = Some(new);
        if unselected {
            self.quick_event(live, "selection", json!([]));
        }
        self.filter(cx);
        self.apply_live(cx);
        if let Some(value) = changed {
            self.quick_event(live, "value", json!(value));
        }
    }

    /// The rows are new, or others fit now. Returns whether this is a list
    /// of an extension that stays open.
    pub(in crate::workbench) fn list_live(&mut self, cx: &mut Context<Self>) -> bool {
        let value = self.query.read(cx).value();
        let Some(Picker::Extension { checked, input, .. }) = &mut self.picker else {
            return false;
        };
        let Some(live) = &mut input.options.live else {
            return false;
        };
        let event = *live;
        let fresh = std::mem::take(&mut live.fresh);
        let typed = input.live.typed != value.as_ref();
        input.live.typed = value.to_string();
        if !fresh && !typed {
            let active = input.live.active.first();
            let row = active.and_then(|id| self.choices.iter().position(|row| row.index == *id));
            self.selected = row.unwrap_or(self.choices.len());
            cx.notify();
            return true;
        }
        // With boxes, no row is active before a key goes there.
        let first = self.choices.first().filter(|_| checked.is_none());
        let active: Vec<_> = first.iter().map(|row| row.index).collect();
        let old = std::mem::replace(&mut input.live.active, active.clone());
        self.selected = match active.is_empty() {
            true => self.choices.len(),
            false => 0,
        };
        let mut told = vec![];
        if !old.is_empty() && (!fresh || active.is_empty()) {
            told.push(vec![]);
        }
        if !active.is_empty() {
            told.push(active);
        }
        if fresh && input.options.active_rows.is_some() {
            // What the extension wants follows, with its own event.
            told.clear();
        }
        if !(fresh && input.options.keep_scroll) {
            self.choice_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        for rows in told {
            self.quick_event(event, "active", json!(rows));
        }
        cx.notify();
        true
    }

    /// Rows that the extension makes active or selects itself.
    pub(super) fn apply_live(&mut self, cx: &mut Context<Self>) {
        let choices = &self.choices;
        let Some(Picker::Extension {
            checked,
            items,
            input,
            ..
        }) = &mut self.picker
        else {
            return;
        };
        let Some(live) = input.options.live else {
            return;
        };
        let items = items.as_deref().unwrap_or_default();
        let mut events = vec![];
        if let Some(rows) = input.options.active_rows.take() {
            let place = |id: &usize| choices.iter().position(|row| row.index == *id);
            let rows: Vec<_> = rows.into_iter().filter(|id| place(id).is_some()).collect();
            let first = rows.first().and_then(place);
            self.selected = first.unwrap_or(choices.len());
            if first.is_some() && !input.options.keep_scroll {
                self.choice_scroll
                    .scroll_to_item(self.selected, ScrollStrategy::Nearest);
            }
            if rows != input.live.active {
                events.push(("active", json!(rows)));
                input.live.active = rows;
            }
        }
        if let Some(rows) = input.options.selected_rows.take() {
            let known = |id: &usize| items.iter().any(|item| item.handle == *id);
            let rows = rows.into_iter().filter(known);
            if let Some(checked) = checked {
                let rows = rows.collect();
                if *checked != rows {
                    events.push(("selection", json!(rows)));
                    *checked = rows;
                }
            } else {
                let rows: Vec<_> = rows.collect();
                if rows != input.live.selected {
                    events.push(("selection", json!(rows)));
                    if !rows.is_empty() {
                        events.push(("accept", Value::Null));
                    }
                    input.live.selected = rows;
                }
            }
        }
        if !input.options.busy {
            input.live.busy = None;
        } else if input.live.busy.is_none() {
            let shown = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(BUSY).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            });
            input.live.busy = Some((Instant::now(), shown));
        }
        for (action, value) in events {
            self.quick_event(live, action, value);
        }
        cx.notify();
    }

    /// A key or a click made another row active.
    pub(super) fn focus_live(&mut self) {
        let active = self.choices.get(self.selected).map(|row| row.index);
        let Some(Picker::Extension { input, .. }) = &mut self.picker else {
            return;
        };
        if let Some(live) = input.options.live
            && input.live.active != active.as_slice()
        {
            input.live.active = active.into_iter().collect();
            self.quick_event(live, "active", json!(active.as_slice()));
        }
    }

    /// Lists with boxes end at both ends. Others go around.
    pub(in crate::workbench) fn step_live(&mut self, back: bool, cx: &mut Context<Self>) -> bool {
        let boxes = matches!(&self.picker, Some(Picker::Extension { checked: Some(_), input, .. })
            if input.options.live.is_some());
        if !boxes || self.choices.is_empty() {
            return false;
        }
        let last = self.choices.len() - 1;
        self.select_choice(
            match (self.selected > last, back) {
                (true, _) => 0,
                (_, true) => self.selected.saturating_sub(1),
                (_, false) => (self.selected + 1).min(last),
            },
            cx,
        );
        true
    }

    /// Enter or a click. Only the extension or the user closes it, not this.
    pub(in crate::workbench) fn accept_live_input(
        &mut self,
        ix: usize,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(live) = self.live_input() else {
            return false;
        };
        let chosen = self.choices.get(ix).map(|row| row.index);
        let Some(Picker::Extension {
            checked,
            items,
            input,
            ..
        }) = &mut self.picker
        else {
            return false;
        };
        let field = items.is_none();
        let selection = match (items, checked) {
            (None, _) => None,
            // It knows the checked ones already, but not that none is.
            (_, Some(checked)) => checked.is_empty().then(Vec::new),
            _ => chosen.map(|row| vec![row]),
        };
        if chosen.is_some() && chosen.as_ref() != input.live.active.first() {
            self.selected = ix;
            self.focus_live();
        }
        if let Some(rows) = selection {
            self.quick_event(live, "selection", json!(rows));
        }
        // Not everything that fills a field tells that it changed.
        if field {
            let value = self.query.read(cx).value();
            self.quick_event(live, "value", json!(value.as_ref()));
        }
        self.quick_event(live, "accept", Value::Null);
        cx.notify();
        true
    }

    /// The boxes that a key or a click on this row changes.
    pub(in crate::workbench) fn boxes_at(&self, ix: usize) -> Vec<usize> {
        let input = self.picker.as_ref().and_then(Picker::input);
        let active = input.map_or(&[][..], |input| &input.live.active);
        let row = self.choices.get(ix).map(|row| row.index);
        match row {
            Some(row) if ix == self.selected && active.contains(&row) => active.to_vec(),
            row => row.into_iter().collect(),
        }
    }
}
