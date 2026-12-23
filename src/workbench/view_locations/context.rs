//! What the conditions of key bindings can ask about views.
use super::*;

impl Builtin {
    /// The name of its container.
    fn name(self) -> &'static str {
        self.container().unwrap_or(match self {
            Self::Extensions => "workbench.view.extensions",
            _ => "workbench.view.search",
        })
    }
}

fn panel_name(tab: Bottom) -> Option<&'static str> {
    Some(match tab {
        Bottom::Problems => "workbench.panel.markers",
        Bottom::Output => "workbench.panel.output",
        Bottom::Debug => "workbench.panel.repl",
        Bottom::Terminal => "terminal",
        Bottom::Comments => "workbench.panel.comments",
        Bottom::TestResults => "workbench.panel.testResults",
        Bottom::RefactorPreview => "refactorPreview",
        Bottom::Tasks | Bottom::Views => return None,
    })
}

impl Workbench {
    pub(in crate::workbench) fn view_context(&self) -> Vec<(String, String)> {
        let open = Side::ALL.map(|side| self.open_views(side)).concat();
        let views = self.view_locations.available.iter();
        let mut keys: Vec<_> = views
            .map(|record| {
                let shown = open.contains(&record.key.id);
                (format!("view.{}.visible", record.key.id), shown.to_string())
            })
            .collect();
        let focused = self.view_locations.panes.focused.as_ref();
        if let Some(id) = focused.filter(|id| self.view_locations.record(id).is_some()) {
            keys.push(("focusedView".into(), id.clone()));
        }
        let names = ["activeViewlet", "activeAuxiliary", "activePanel"];
        for (name, side) in names.into_iter().zip(Side::ALL) {
            let own = || match side {
                Side::Panel => panel_name(self.bottom),
                _ => self.shown_builtin(side).map(Builtin::name),
            };
            let shown = (self.shown_stack(side).map(|stack| stack.id))
                .or_else(|| own().map(str::to_owned))
                .filter(|_| self.side_open(side));
            keys.push((name.into(), shown.unwrap_or_default()));
        }
        keys
    }
}
