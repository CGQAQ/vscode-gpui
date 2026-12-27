//! What extensions add to the field for a message: a button for one action,
//! and an arrow for the others.
use super::*;
use crate::{host::MenuEntry, workbench::locale::NativeMenu};
use menus::{MenuSpot, ScmTarget};
use std::sync::LazyLock;

static CANCEL: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eba5}').unwrap());

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct MessageCommand {
    /// Which provider has the field. That of Git has no number.
    pub field: Option<usize>,
    pub id: String,
}

/// The entries of submenus stand between the others.
fn flat<'a>(entries: &'a [MenuEntry], all: &mut Vec<&'a MenuEntry>) {
    for entry in entries.iter().filter(|entry| entry.visible & 1 != 0) {
        match entry.id {
            Some(_) => all.push(entry),
            None => flat(&entry.children, all),
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn message_actions(&self, field: Option<usize>) -> Vec<&MenuEntry> {
        let mut all = vec![];
        let entries = match field {
            Some(handle) => self.scm_actions(ScmTarget {
                handle,
                group: None,
                resource: None,
                menu: ScmTarget::FIELD,
            }),
            None => self.spot_entries(&MenuSpot::new("scm/inputBox", Some(0), Value::Null)),
        };
        flat(entries, &mut all);
        all
    }

    pub(super) fn message_button(
        &self,
        field: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let actions = self.message_actions(field);
        let spots = &self.contributions.spots;
        let last = |entry: &&&MenuEntry| entry.id.as_deref() == Some(spots.last.as_str());
        let entry = *actions.iter().find(last).or(actions.first())?;
        let running = spots.runs_message(field);
        let enabled = running
            || match field {
                None => !self.git.changes.is_empty(),
                Some(handle) => (self.scm.entries.get(&handle))
                    .is_some_and(|own| own.model.groups.iter().any(|g| !g.resources.is_empty())),
            };
        let colors = theme::palette(cx);
        let own = entry.icon.and_then(icons::codicon);
        let own = self.product_icons.get(
            entry.icon_id.as_deref().unwrap_or_default(),
            own.as_deref().unwrap_or(icons::GEAR),
        );
        let (title, glyph) = match running {
            true => (
                translated("Cancel"),
                self.product_icons.get("stop-circle", &CANCEL),
            ),
            false => (entry.title.clone().into(), own),
        };
        let command = MessageCommand {
            field,
            id: entry.id.clone().unwrap_or_default(),
        };
        let button = tool_button("message-action", title, cx)
            .size(px(20.))
            .child(icon(glyph, 16., colors.text))
            .when(!enabled, |s| s.opacity(0.4))
            .when(enabled, |s| {
                let run = cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.run_message_command(&command, w, cx);
                });
                self.message_part(s.on_click(run), cx)
            });
        let several = actions.len() > 1 && !running;
        let more = several.then(|| {
            tool_button("message-actions", "More Actions...", cx)
                .h(px(20.))
                .w(px(14.))
                .child(icon(icons::CHEVRON_DOWN, 12., colors.text))
                .when(!enabled, |s| s.opacity(0.4))
                .when(enabled, |s| {
                    let run = cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        let menu = app.message_menu(field);
                        app.open_menu("message", menu, w, cx);
                    });
                    self.message_part(s.on_click(run), cx)
                })
        });
        Some(row().child(button).children(more))
    }

    fn message_menu(&self, field: Option<usize>) -> NativeMenu {
        let actions = self.message_actions(field).into_iter();
        actions.fold(NativeMenu::new(), |menu, entry| {
            let id = entry.id.clone().unwrap_or_default();
            let command = MessageCommand { field, id };
            menu.name(entry.title.clone(), Box::new(command))
        })
    }

    /// While an action runs, the same stops it.
    pub(in crate::workbench) fn run_message_command(
        &mut self,
        MessageCommand { field, id }: &MessageCommand,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust_in_folder(cx) {
            return;
        }
        self.contributions.spots.last = id.clone();
        let target = match field {
            Some(handle) => json!({"handle":handle}),
            None => {
                let files = [0, 1, 2, 3].map(|group| {
                    let changes = self.changes_in(group, Path::new(""));
                    changes.map(|change| &change.path).collect::<Vec<_>>()
                });
                json!({"root":self.git_root(), "files":files})
            }
        };
        self.send(json!({"type":"messageAction", "command":id, "target":target}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_of_submenus_are_beside_the_others() {
        let entry = |id: &str, visible| json!({"id":id,"title":id,"group":"","visible":visible,"enabled":1});
        let entries: Vec<MenuEntry> = serde_json::from_value(json!([
            entry("a", 1),
            entry("hidden", 0),
            {"title":"More","group":"","visible":1,"children":[entry("b", 1)]},
            entry("c", 1),
        ]))
        .unwrap();
        let mut all = vec![];
        flat(&entries, &mut all);
        let ids: Vec<_> = all.iter().filter_map(|entry| entry.id.as_deref()).collect();
        assert_eq!(ids, ["a", "b", "c"]);
    }
}
