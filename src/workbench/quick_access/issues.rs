//! `issue ` in Quick Open: what a report is about, the app or an extension.
use super::*;
use crate::workbench::{developer::report::OPEN, menus::MenuSpot};

pub(in crate::workbench) const SETTING: &str = "extensions.experimental.issueQuickAccess";
pub(super) const PREFIX: &str = "issue ";

/// The commands of extensions that take reports themselves.
const OWN: &str = "issue/reporter";

impl Workbench {
    /// What an extension does itself for a report about it.
    fn reporter_of(&self, id: &str) -> Option<&str> {
        let place = MenuSpot::new(OWN, Some(0), json!({}));
        let shown = self.spot_entries(&place).iter();
        let mut shown = shown.filter(|item| item.visible & item.enabled & 1 != 0);
        let ext = self.extensions.iter().find(|ext| ext.id == id)?;
        let is_own = |id: &&str| ext.commands.iter().any(|command| command.id == *id);
        shown.find_map(|item| item.id.as_deref().filter(is_own))
    }

    /// Lets the extension take the report. It can open the form itself. False
    /// if it has nothing for that.
    pub(in crate::workbench) fn runs_reporter(&mut self, id: &str) -> bool {
        let Some(command) = self.reporter_of(id).map(str::to_owned) else {
            return false;
        };
        self.send(json!({"type":"rowCommand", "place":OWN, "command":command, "target":{}}));
        true
    }

    /// Whether this prefix means anything.
    pub(super) fn takes_issues(&self) -> bool {
        self.settings.get(SETTING, "") != false
    }

    pub(super) fn list_issues(&mut self, text: &str, cx: &mut Context<Self>) {
        let term = self.quick_term(text).trim().to_owned();
        let query = Query::new(&term);
        let mut list = List::default();
        let mut add = |id: Option<&str>, name: &str| {
            let Some(found) = query.loose(name) else {
                return false;
            };
            list.add(Row::Issue(id.map(str::to_owned)), name, "");
            list.last().marks = found;
            true
        };
        let own = usize::from(add(None, "Code GPUI"));
        // Built-in extensions belong to the app.
        let mut others: Vec<_> = (self.extensions.iter())
            .filter(|ext| !self.is_builtin(&ext.id) || self.reporter_of(&ext.id).is_some())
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
        if id.is_some_and(|id| self.runs_reporter(id)) {
            return;
        }
        self.open_report(OPEN, &json!(id), w, cx);
        if id.is_none() {
            self.set_report_target(None, cx);
        }
    }
}
