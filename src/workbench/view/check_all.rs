//! What a list with several choices shows beside its field: a box for all rows,
//! how many are checked, and OK.
use super::*;
use gpui::App;
use std::collections::BTreeSet;

/// Checks all rows, or none of them if all are checked. Rows that the filter
/// hides stay as they are.
fn toggle(checked: &mut BTreeSet<usize>, rows: &[usize]) {
    let all = are_checked(checked, rows);
    for row in rows {
        match all {
            true => checked.remove(row),
            false => checked.insert(*row),
        };
    }
}

fn are_checked(checked: &BTreeSet<usize>, rows: &[usize]) -> bool {
    !rows.is_empty() && rows.iter().all(|row| checked.contains(row))
}

impl Workbench {
    fn shown_boxes(&self) -> Vec<usize> {
        let rows = self.choices.iter().filter(|row| !row.header);
        rows.map(|row| row.index).collect()
    }

    pub(in crate::workbench) fn check_all(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let rows = self.shown_boxes();
        let mut change = None;
        match &mut self.picker {
            Some(Picker::Extension {
                checked: Some(checked),
                input,
                ..
            }) if !input.options.disabled => {
                toggle(checked, &rows);
                change = input.options.live.map(|live| (live, json!(checked)));
            }
            Some(Picker::Places(places)) => {
                if let Some(checked) = places.checked_mut() {
                    toggle(checked, &rows);
                }
            }
            Some(Picker::OtherSide(menu)) => toggle(&mut menu.checked, &rows),
            Some(Picker::Profiles(menu)) => {
                if let Some(checked) = menu.checked_mut() {
                    toggle(checked, &rows);
                }
            }
            _ => return,
        }
        if let Some((live, value)) = change {
            self.quick_event(live, "selection", value);
        }
        w.focus(&self.query.focus_handle(cx), cx);
        cx.notify();
    }

    /// Stands in front of the field.
    pub(in crate::workbench) fn check_all_box(
        &self,
        picker: &Picker,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        // VS Code leaves it out in the list for the graph.
        if matches!(picker, Picker::GraphNames(_) | Picker::Signs(_)) {
            return None;
        }
        let all = are_checked(picker.checked()?, &self.shown_boxes());
        let disabled = picker.input().is_some_and(|input| input.options.disabled);
        Some(
            row()
                .id("picker-check-all")
                .ticked(Role::CheckBox, say("Toggle all checkboxes"), all)
                .size(px(15.))
                .ml(px(7.))
                .mr(px(3.))
                .flex_shrink_0()
                .justify_center()
                .rounded(px(3.))
                .check_box(cx)
                .text_size(px(12.))
                .when(all, |s| s.child("✓"))
                .map(|s| match disabled {
                    true => s.opacity(0.4),
                    false => s
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, w, cx| app.check_all(w, cx))),
                }),
        )
    }

    /// Stands at the end of the field.
    pub(in crate::workbench) fn checked_count(picker: &Picker, cx: &App) -> Option<Div> {
        let colors = theme::palette(cx);
        let count = picker.checked()?.len();
        Some(
            div()
                .flex_shrink_0()
                .px(px(4.))
                .py(px(2.))
                .rounded(px(2.))
                .bg(rgb(colors.badge))
                .text_color(rgb(colors.badge_text))
                .text_size(px(11.))
                .child(translated(format!("{count} Selected"))),
        )
    }

    /// Stands behind the field.
    pub(in crate::workbench) fn accept_checked(
        &self,
        picker: &Picker,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        picker.checked()?;
        let accept = cx.listener(|app, _, w, cx| app.choose(app.selected, w, cx));
        Some(
            button_base("picker-accept", "OK", cx)
                .ml(px(3.))
                .on_click(accept),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_box_checks_all_rows_that_the_filter_shows() {
        let mut checked = BTreeSet::from([1, 7]);
        assert!(!are_checked(&checked, &[]));
        toggle(&mut checked, &[1, 2, 3]);
        assert_eq!(checked, BTreeSet::from([1, 2, 3, 7]));
        assert!(are_checked(&checked, &[1, 2, 3]));
        toggle(&mut checked, &[1, 2, 3]);
        assert_eq!(checked, BTreeSet::from([7]));
    }
}
