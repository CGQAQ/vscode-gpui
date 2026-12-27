//! What the conditions of key bindings can ask about views.
use super::*;

impl Workbench {
    /// The view of an extension that has the keyboard, with its title and the
    /// help that it brings.
    pub(in crate::workbench) fn view_help(&self) -> Option<(&str, &str, &str)> {
        let focused = self.view_locations.panes.focused.as_ref()?;
        let view = &self.view_locations.record(focused)?.view;
        Some((&view.view_id, &view.title, view.help.as_deref()?))
    }

    pub(in crate::workbench) fn view_context(&self) -> Vec<(String, String)> {
        let views = self.view_locations.available.iter();
        let mut keys: Vec<_> = views
            .map(|record| {
                let id = &record.key.id;
                let shown = match Bottom::of_view(id) {
                    Some(tab) => self.tab_open(tab),
                    None => self.on_screen(id),
                };
                (format!("view.{}.visible", record.key.id), shown.to_string())
            })
            .collect();
        let focused = self.view_locations.panes.focused.as_ref();
        if let Some(id) = focused.filter(|id| self.view_locations.record(id).is_some()) {
            keys.push(("focusedView".into(), id.clone()));
        }
        let names = ["activeViewlet", "activeAuxiliary", "activePanel"];
        for (name, side) in names.into_iter().zip(Side::ALL) {
            let shown = self.shown_place(side).filter(|_| self.side_open(side));
            keys.push((name.into(), shown.unwrap_or_default()));
        }
        keys
    }
}
