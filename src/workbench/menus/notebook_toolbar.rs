//! The active notebook owns a separate toolbar from the editor tab strip.
//! Token checks also apply to native popups that outlive an editor change.
use super::*;
use host::NotebookMenu;

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct NotebookAction {
    id: String,
    token: u64,
    target: Target,
}

#[derive(Clone, Debug, PartialEq)]
enum Target {
    Command(String),
    Submenu(usize),
    Overflow(f32),
}

pub(in crate::workbench) struct NotebookButton {
    pub label: String,
    pub enabled: bool,
    pub art: Option<TitleArt>,
    pub width: f32,
    pub action: NotebookAction,
}

impl NotebookMenu {
    fn action(&self, target: Target) -> NotebookAction {
        NotebookAction {
            id: self.id.clone(),
            token: self.token,
            target,
        }
    }
}

#[derive(Default)]
struct Sections<'a> {
    primary: Vec<NotebookButton>,
    status: Vec<NotebookButton>,
    overflow: Vec<&'a MenuEntry>,
}

fn sections<'a>(
    menu: &'a NotebookMenu,
    width: f32,
    theme: &file_icons::ProductIcons,
) -> Sections<'a> {
    let mut result = Sections::default();
    // Keep room for the built-in cell controls and an overflow button.
    let mut available = width - 280.;
    let mut entries = menu
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| title::visible(item, 1))
        .collect::<Vec<_>>();
    // NotebookEditorToolbar places navigation/* before plain navigation.
    entries.sort_by_key(|(_, item)| match item.group.as_str() {
        group if group.starts_with("navigation") && group != "navigation" => 0,
        "navigation" => 1,
        group if group.starts_with("status") => 2,
        _ => 3,
    });
    for (index, item) in entries {
        let status = item.group.starts_with("status");
        if !status && !item.group.starts_with("navigation") {
            result.overflow.push(item);
            continue;
        }
        let art = title::art(item, theme);
        let width = if art.is_some() {
            23.
        } else {
            (item.title.chars().count() as f32 * 7. + 12.).clamp(36., 116.)
        };
        if available < width + 4. {
            result.overflow.push(item);
            continue;
        }
        available -= width + 4.;
        let target = match &item.id {
            Some(id) => Target::Command(id.clone()),
            None => Target::Submenu(index),
        };
        let button = NotebookButton {
            label: item.title.clone(),
            enabled: title::enabled(item, 1),
            art,
            width,
            action: menu.action(target),
        };
        if status {
            result.status.push(button);
        } else {
            result.primary.push(button);
        }
    }
    if !result.overflow.is_empty() {
        result.primary.push(NotebookButton {
            label: "More Notebook Actions".into(),
            enabled: true,
            width: 23.,
            art: Some(TitleArt::Glyph(
                theme.get("ellipsis", icons::ELLIPSIS).to_vec(),
            )),
            action: menu.action(Target::Overflow(width)),
        });
    }
    result
}

impl Workbench {
    fn notebook_menu(&self, id: &str) -> Option<&NotebookMenu> {
        let Tab::Notebook(book) = self.tabs.get(self.active)? else {
            return None;
        };
        let menu = self.contributions.state.as_ref()?.notebook.as_deref()?;
        (book.id == id && menu.id == id).then_some(menu)
    }

    pub(in crate::workbench) fn notebook_buttons(
        &self,
        id: &str,
        width: f32,
    ) -> (Vec<NotebookButton>, Vec<NotebookButton>) {
        let Some(menu) = self.notebook_menu(id) else {
            return Default::default();
        };
        let actions = sections(menu, width, &self.product_icons);
        (actions.primary, actions.status)
    }

    pub(in crate::workbench) fn run_notebook_toolbar(
        &mut self,
        action: &NotebookAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self
            .notebook_menu(&action.id)
            .filter(|m| m.token == action.token)
        else {
            return;
        };
        let entries = match &action.target {
            Target::Command(command) => {
                self.send(json!({"type":"notebookToolbarCommand","id":action.id,"token":action.token,"command":command}));
                return;
            }
            Target::Submenu(index) => {
                let Some(item) = menu.items.get(*index) else {
                    return;
                };
                item.children.iter().collect()
            }
            Target::Overflow(width) => sections(menu, *width, &self.product_icons).overflow,
        };
        Contributions::build_menu(entries, 1, &|item, id| {
            (
                item.title.clone(),
                Box::new(menu.action(Target::Command(id.into()))),
            )
        })
        .show(window.mouse_position(), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notebook_toolbar_orders_navigation_reserves_status_and_collapses_into_more() {
        let menu: NotebookMenu = serde_json::from_value(json!({"id":"book","token":3,"items":[
            {"id":"plain","title":"Plain","visible":1,"enabled":1,"group":"navigation"},
            {"id":"inspect","title":"Inspect","visible":1,"enabled":0,"group":"navigation/execute","icon":"\u{ea6d}"},
            {"id":"status","title":"Controller","visible":1,"enabled":1,"group":"status"},
            {"id":"hidden","title":"Hidden","visible":0,"enabled":1,"group":"tools"},
            {"title":"Tools","visible":1,"group":"tools","children":[{"id":"extra","title":"Extra","visible":1,"enabled":1,"group":""}]}
        ]})).unwrap();
        let theme = file_icons::ProductIcons::default();
        let wide = sections(&menu, 810., &theme);
        assert_eq!(wide.primary.len(), 3);
        assert_eq!(wide.primary[0].label, "Inspect");
        assert!(!wide.primary[0].enabled);
        assert!(wide.primary[0].art.is_some());
        assert_eq!(wide.primary[1].label, "Plain");
        assert!(wide.primary[1].art.is_none());
        assert_eq!(wide.status[0].label, "Controller");
        assert_eq!(wide.overflow.len(), 1);
        assert_eq!(wide.overflow[0].title, "Tools");
        let small = sections(&menu, 280., &theme);
        assert_eq!(small.primary.len(), 1);
        assert!(matches!(
            small.primary[0].action.target,
            Target::Overflow(_)
        ));
        assert!(small.status.is_empty());
        assert_eq!(small.overflow.len(), 4);
    }
}
