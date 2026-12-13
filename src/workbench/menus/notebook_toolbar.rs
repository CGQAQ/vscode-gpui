//! The active notebook owns a separate toolbar from the editor tab strip.
//! Token checks also apply to native popups that outlive an editor change.
use super::*;
use host::NotebookMenu;

#[derive(Clone, Copy, Debug, PartialEq)]
struct CellTarget {
    index: usize,
    handle: u64,
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct NotebookAction {
    id: String,
    token: u64,
    cell: Option<CellTarget>,
    target: Target,
}

#[derive(Clone, Debug, PartialEq)]
enum Target {
    Command(String),
    Submenu(usize),
    Overflow(f32),
}

#[derive(Clone)]
pub(in crate::workbench) struct NotebookButton {
    pub label: String,
    pub enabled: bool,
    pub art: Option<TitleArt>,
    pub width: f32,
    pub action: NotebookAction,
}

impl NotebookMenu {
    fn entries(&self, target: Option<CellTarget>) -> Option<&[MenuEntry]> {
        let Some(cell) = target else {
            return Some(&self.items);
        };
        let menus = self.cells.as_ref()?;
        let &(handle, table) = menus.rows.get(cell.index)?;
        if handle != cell.handle {
            return None;
        }
        menus.tables.get(table).map(Vec::as_slice)
    }

    fn action(&self, target: Target) -> NotebookAction {
        NotebookAction {
            id: self.id.clone(),
            token: self.token,
            cell: None,
            target,
        }
    }
}

/// Resolve icons and partition actions only once per distinct menu per frame.
/// A pending splice can change a row's index before the host publishes menus.
#[derive(Default)]
pub(in crate::workbench) struct CellButtons<'a> {
    rows: &'a [(u64, usize)],
    tables: Vec<Vec<NotebookButton>>,
}

impl CellButtons<'_> {
    pub(in crate::workbench) fn row(&self, index: usize, handle: u64) -> Vec<NotebookButton> {
        let Some(&(_, table)) = self
            .rows
            .get(index)
            .filter(|(current, _)| *current == handle)
        else {
            return Vec::new();
        };
        let Some(template) = self.tables.get(table) else {
            return Vec::new();
        };
        let mut buttons = template.clone();
        for button in &mut buttons {
            button.action.cell = Some(CellTarget { index, handle });
        }
        buttons
    }
}

#[derive(Default)]
struct Sections<'a> {
    primary: Vec<NotebookButton>,
    status: Vec<NotebookButton>,
    overflow: Vec<&'a MenuEntry>,
}

fn sections<'a>(
    menu: &NotebookMenu,
    items: &'a [MenuEntry],
    cell: bool,
    width: f32,
    theme: &file_icons::ProductIcons,
) -> Sections<'a> {
    let mut result = Sections::default();
    // Reserve space for the built-in controls, margins and overflow.
    let mut available = width - if cell { 400. } else { 280. };
    let mut entries = items
        .iter()
        .enumerate()
        .filter(|(_, item)| title::visible(item, 1))
        .collect::<Vec<_>>();
    // NotebookEditorToolbar places navigation/* before plain navigation.
    if !cell {
        entries.sort_by_key(|(_, item)| match item.group.as_str() {
            group if group.starts_with("navigation") && group != "navigation" => 0,
            "navigation" => 1,
            group if group.starts_with("status") => 2,
            _ => 3,
        });
    }
    for (index, item) in entries {
        let status = !cell && item.group.starts_with("status");
        let primary = item
            .group
            .starts_with(if cell { "inline" } else { "navigation" });
        if !status && !primary {
            result.overflow.push(item);
            continue;
        }
        let art = title::art(item, theme);
        let width = if art.is_some() {
            23.
        } else {
            (item.title.chars().count() as f32 * 7. + 12.).clamp(36., 116.)
        };
        let slot = width + if cell { 6. } else { 4. };
        if available < slot {
            result.overflow.push(item);
            continue;
        }
        available -= slot;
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
            label: if cell {
                "More Cell Actions"
            } else {
                "More Notebook Actions"
            }
            .into(),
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
        let actions = sections(menu, &menu.items, false, width, &self.product_icons);
        (actions.primary, actions.status)
    }

    pub(in crate::workbench) fn notebook_cell_buttons(
        &self,
        id: &str,
        width: f32,
    ) -> CellButtons<'_> {
        let Some(menu) = self.notebook_menu(id) else {
            return CellButtons::default();
        };
        let Some(cells) = &menu.cells else {
            return CellButtons::default();
        };
        CellButtons {
            rows: &cells.rows,
            tables: cells
                .tables
                .iter()
                .map(|items| sections(menu, items, true, width, &self.product_icons).primary)
                .collect(),
        }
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
        let Some(items) = menu.entries(action.cell) else {
            return;
        };
        if let Some(cell) = action.cell
            && !matches!(&self.tabs[self.active], Tab::Notebook(book) if book.cell_handle(cell.index) == Some(cell.handle))
        {
            return;
        }
        let entries = match &action.target {
            Target::Command(command) => {
                let event = match action.cell {
                    Some(cell) => {
                        json!({"type":"notebookCellCommand", "index":cell.index, "handle":cell.handle,
                        "id":action.id, "token":action.token, "command":command})
                    }
                    None => {
                        json!({"type":"notebookToolbarCommand","id":action.id,"token":action.token,"command":command})
                    }
                };
                self.send(event);
                return;
            }
            Target::Submenu(index) => {
                let Some(item) = items.get(*index) else {
                    return;
                };
                item.children.iter().collect()
            }
            Target::Overflow(width) => {
                sections(
                    menu,
                    items,
                    action.cell.is_some(),
                    *width,
                    &self.product_icons,
                )
                .overflow
            }
        };
        Contributions::build_menu(entries, 1, &|item, id| {
            (
                item.title.clone(),
                Box::new(NotebookAction {
                    target: Target::Command(id.into()),
                    ..action.clone()
                }),
            )
        })
        .show(window.mouse_position(), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_cell_menus_keep_distinct_targets_and_reject_stale_indices() {
        let menu: NotebookMenu = serde_json::from_value(json!({"id":"book","token":7,"items":[],
            "cells":{"rows":[[5,0],[8,0],[10,1]],"tables":[[
                {"id":"inspect","title":"Inspect","visible":1,"enabled":1,"group":"inline/inspect","icon":"\u{ea6d}"},
                {"id":"extra","title":"Extra","visible":1,"enabled":1,"group":"navigation"}
            ],[]]}})).unwrap();
        let cells = menu.cells.as_ref().unwrap();
        let theme = file_icons::ProductIcons::default();
        let table = sections(&menu, &cells.tables[0], true, 750., &theme);
        assert_eq!(table.primary.len(), 2);
        assert_eq!(table.primary[0].label, "Inspect");
        assert_eq!(table.primary[1].label, "More Cell Actions");
        assert_eq!(table.overflow[0].title, "Extra");
        let buttons = CellButtons {
            rows: &cells.rows,
            tables: vec![table.primary, Vec::new()],
        };
        let first = buttons.row(0, 5);
        let second = buttons.row(1, 8);
        assert_ne!(first[0].action, second[0].action);
        assert_eq!(second[0].action.cell, second[1].action.cell);
        assert_eq!(menu.entries(second[1].action.cell).unwrap().len(), 2);
        assert!(buttons.row(1, 5).is_empty());
        assert!(buttons.row(2, 10).is_empty());
        assert!(
            menu.entries(Some(CellTarget {
                index: 1,
                handle: 5
            }))
            .is_none()
        );
    }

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
        let wide = sections(&menu, &menu.items, false, 810., &theme);
        assert_eq!(wide.primary.len(), 3);
        assert_eq!(wide.primary[0].label, "Inspect");
        assert!(!wide.primary[0].enabled);
        assert!(wide.primary[0].art.is_some());
        assert_eq!(wide.primary[1].label, "Plain");
        assert!(wide.primary[1].art.is_none());
        assert_eq!(wide.status[0].label, "Controller");
        assert_eq!(wide.overflow.len(), 1);
        assert_eq!(wide.overflow[0].title, "Tools");
        let small = sections(&menu, &menu.items, false, 280., &theme);
        assert_eq!(small.primary.len(), 1);
        assert!(matches!(
            small.primary[0].action.target,
            Target::Overflow(_)
        ));
        assert!(small.status.is_empty());
        assert_eq!(small.overflow.len(), 4);
    }
}
