//! `issue ` in Quick Open: what a report is about, the app or an extension.
use super::*;
use crate::workbench::developer::report::OPEN;

pub(in crate::workbench) const SETTING: &str = "extensions.experimental.issueQuickAccess";
pub(super) const PREFIX: &str = "issue ";

impl Workbench {
    /// Whether this prefix means anything.
    pub(super) fn takes_issues(&self) -> bool {
        self.settings.get(SETTING, "") != false
    }

    pub(super) fn list_issues(&mut self, text: &str, cx: &mut Context<Self>) {
        let term = self.quick_term(text).trim().to_owned();
        let mut list = List::default();
        let mut add = |id: Option<&str>, name: &str| {
            let Some(found) = marks(name, &term) else {
                return false;
            };
            list.add(Row::Issue(id.map(str::to_owned)), name, "");
            list.last().marks = found;
            true
        };
        let own = usize::from(add(None, "Code GPUI"));
        // Built-in extensions belong to the app.
        let mut others: Vec<_> = (self.extensions.iter())
            .filter(|ext| !self.is_builtin(&ext.id))
            .map(|ext| (ext.name.to_lowercase(), &ext.name, &ext.id))
            .collect();
        others.sort();
        for (_, name, id) in others {
            add(Some(id), name);
        }
        list.group(own, "Extensions");
        self.show_rows(list, cx);
    }

    /// The form for a report, about this extension or about the app.
    pub(super) fn report_issue_of(
        &mut self,
        id: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_report(OPEN, &json!(id), w, cx);
        if id.is_none() {
            self.set_report_target(None, cx);
        }
    }
}
