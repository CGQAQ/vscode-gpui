//! Clicks in lists that do more than one with the main button alone. The
//! middle button opens a file for good and leaves the keyboard in the list,
//! Alt opens and closes a row with all that is in it.
use super::*;
use gpui::ClickEvent;

/// Both buttons do the same with a row. What it opens can differ.
pub(super) fn both(
    row: Stateful<Div>,
    cx: &mut Context<Workbench>,
    act: impl Fn(&mut Workbench, &ClickEvent, &mut Window, &mut Context<Workbench>) + Clone + 'static,
) -> Stateful<Div> {
    let middle = act.clone();
    row.on_click(cx.listener(act)).on_aux_click(cx.listener(
        move |app, event: &ClickEvent, w, cx| {
            if event.is_middle_click() && event.click_count() == 1 {
                cx.stop_propagation();
                middle(app, event, w, cx);
            }
        },
    ))
}

/// Whether a file that is clicked gets a tab that stays.
pub(in crate::workbench) fn keeps(event: &ClickEvent) -> bool {
    event.click_count() > 1 || event.is_middle_click()
}

impl Workbench {
    /// Whether a click on a row is also about the rows inside.
    pub(in crate::workbench) fn click_takes_all(&self, event: &ClickEvent, cx: &gpui::App) -> bool {
        let keys = event.modifiers();
        keys.alt && !self.click_adds(keys, cx)
    }
}
