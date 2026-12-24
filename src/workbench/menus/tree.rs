use super::*;

/// A provider can reuse both the row number and handle after a refresh.
/// The token identifies one complete snapshot, even across host restarts.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct TreeTarget {
    id: String,
    token: String,
    row: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct TreeCommand {
    pub target: TreeTarget,
    pub id: String,
}

impl TreeTarget {
    pub(in crate::workbench) fn new(tree: &host::Tree, row: Option<usize>) -> Self {
        Self {
            id: tree.id.clone(),
            token: tree.token.clone(),
            row,
        }
    }

    fn resolve<'a>(
        &self,
        tree: &'a host::Tree,
    ) -> Option<(&'a host::TreeActions, Option<&'a str>)> {
        if self.id != tree.id || self.token.is_empty() || self.token != tree.token {
            return None;
        }
        let item = match self.row {
            Some(row) => Some(tree.rows.get(row)?),
            None => None,
        };
        let actions = tree.actions.get(item.map_or(0, |row| row.menu))?;
        Some((actions, item.map(|row| row.handle.as_str())))
    }
}

impl Workbench {
    pub(in crate::workbench) fn tree_menu(&self, target: &TreeTarget) -> NativeMenu {
        self.tree_menu_after(NativeMenu::new(), target)
    }

    /// The same below what the menu has already.
    pub(in crate::workbench) fn tree_menu_after(
        &self,
        menu: NativeMenu,
        target: &TreeTarget,
    ) -> NativeMenu {
        let Some((actions, _)) = self
            .visible_tree(&target.id)
            .and_then(|tree| target.resolve(tree))
        else {
            return menu;
        };
        Contributions::add_to_menu(menu, &actions.context, 1, &|item, id| {
            (
                item.title.clone(),
                Box::new(TreeCommand {
                    target: target.clone(),
                    id: id.to_owned(),
                }),
            )
        })
    }

    pub(in crate::workbench) fn run_tree_menu(
        &mut self,
        action: &TreeCommand,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.may_use_extensions(cx) {
            return;
        }
        let Some(tree) = self.visible_tree(&action.target.id) else {
            return;
        };
        if let Some((_, handle)) = action.target.resolve(tree) {
            self.send(json!({
                "type":"treeAction", "action":"menu", "id":tree.id,
                "token":tree.token, "handle":handle, "command":action.id
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_rows_use_their_shared_context_table() {
        let tree: host::Tree = serde_json::from_value(json!({
            "id":"sample", "token":"snapshot", "version":3, "title":"Tree",
            "dragTypes":[], "dropTypes":[], "selection":["b","a"],
            "actions":[{"primary":[],"context":[]},{"primary":[],"context":[]},{"primary":[],"context":[]}],
            "rows":(["a","b","c"].map(|handle| json!({
                "menu":if handle == "c" { 1 } else { 2 }, "handle":handle,
                "label":handle,"depth":0,"branch":false,"expanded":false,"resource":false
            })))
        })).unwrap();
        for (index, item) in tree.rows.iter().enumerate() {
            let selected = tree.selection.contains(&item.handle);
            assert_eq!(selected, index < 2);
            let target = TreeTarget::new(&tree, Some(index));
            let (actions, handle) = target.resolve(&tree).unwrap();
            assert!(std::ptr::eq(
                actions,
                &tree.actions[if selected { 2 } else { 1 }]
            ));
            assert_eq!(handle, Some(item.handle.as_str()));
        }
    }

    #[test]
    fn snapshot_resolves_clicked_row_and_rejects_reused_handles() {
        let mut tree: host::Tree = serde_json::from_value(json!({
            "id":"sample", "token":"first", "version":2, "title":"Tree",
            "dragTypes":[], "dropTypes":[],
            "actions":[{"primary":[],"context":[]},{"primary":[],"context":[]}],
            "rows":[{"menu":1,"handle":"42","label":"Item","depth":0,"branch":false,"expanded":false,"resource":false}]
        })).unwrap();
        let title = TreeTarget::new(&tree, None);
        let row = TreeTarget::new(&tree, Some(0));
        assert_eq!(title.resolve(&tree).unwrap().1, None);
        assert_eq!(row.resolve(&tree).unwrap().1, Some("42"));
        assert!(TreeTarget::new(&tree, Some(1)).resolve(&tree).is_none());
        tree.token = "second".to_owned();
        assert!(row.resolve(&tree).is_none());
        assert!(title.resolve(&tree).is_none());
    }
}
