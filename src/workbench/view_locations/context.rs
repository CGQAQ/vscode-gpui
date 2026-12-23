//! What the conditions of key bindings can ask about views.
use super::*;

impl Workbench {
    pub(in crate::workbench) fn view_context(&self) -> Vec<(String, String)> {
        let open = Side::ALL.map(|side| self.open_views(side)).concat();
        let views = self.view_locations.available.iter();
        let mut keys: Vec<_> = views
            .map(|record| {
                let id = &record.key.id;
                let shown = match Bottom::of_view(id) {
                    Some(tab) => self.tab_open(tab),
                    None => open.contains(id),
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
