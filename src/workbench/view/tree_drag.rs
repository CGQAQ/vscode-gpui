//! Keep provider objects and DataTransfer payloads in the extension host.
use super::*;
use std::cell::Cell;

struct TreeDrag {
    owner: gpui::EntityId,
    operation: Cell<u64>,
    types: Vec<String>,
}

impl TreeDrag {
    fn accepted(&self, owner: gpui::EntityId, types: &[String]) -> bool {
        self.owner == owner && self.types.iter().any(|mime| types.contains(mime))
    }
}

struct Preview(String);

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        div()
            .max_w(px(240.))
            .truncate()
            .text_size(px(13.))
            .px(px(10.))
            .py(px(4.))
            .rounded(px(3.))
            .shadow_md()
            .bg(rgb(colors.selected))
            .text_color(rgb(colors.sidebar_text))
            .child(self.0.clone())
    }
}

pub(super) fn source(
    row: Stateful<Div>,
    tree: &host::Tree,
    item: &host::TreeRow,
    selected_resource: bool,
    cx: &Context<Workbench>,
) -> Stateful<Div> {
    if tree.drag_types.is_empty() {
        return row;
    }
    let mut types = tree.drag_types.clone();
    let multiple = tree.selection.len() > 1 && tree.selection.contains(&item.handle);
    if item.resource || (multiple && selected_resource) {
        types.push("text/uri-list".into());
    }
    let drag = TreeDrag {
        owner: cx.entity_id(),
        operation: Cell::new(0),
        types,
    };
    let app = cx.weak_entity();
    let label = if multiple {
        format!("{} items", tree.selection.len())
    } else {
        item.label.clone()
    };
    let id = tree.id.clone();
    let version = tree.version;
    let handle = item.handle.clone();
    row.on_drag(drag, move |drag, _, _, cx| {
        let app = app.clone();
        cx.new(|cx| {
            let operation = cx.entity_id().as_u64();
            drag.operation.set(operation);
            let operation = operation.to_string();
            if let Some(view) = app.upgrade() {
                view.read(cx).send(json!({
                    "type":"treeAction", "action":"drag", "operation":operation,
                    "id":id, "version":version, "handle":handle,
                }));
            }
            // The preview also gets released for a cancelled drag, or when
            // the pointer is released outside every compatible tree.
            cx.on_release(move |_, cx| {
                if let Some(view) = app.upgrade() {
                    view.read(cx).send(json!({
                        "type":"treeAction", "action":"dragEnd", "operation":operation,
                    }));
                }
            })
            .detach();
            Preview(label.clone())
        })
    })
}

pub(super) fn target<T: InteractiveElement>(
    element: T,
    tree: &host::Tree,
    item: Option<&host::TreeRow>,
    cx: &Context<Workbench>,
) -> T {
    if tree.drop_types.is_empty() {
        return element;
    }
    let types = tree.drop_types.clone();
    let owner = cx.entity_id();
    let id = tree.id.clone();
    let version = tree.version;
    let handle = item.map(|row| row.handle.clone());
    let colors = theme::palette(cx);
    let background = if item.is_some() {
        colors.selected
    } else {
        colors.hover
    };
    element
        .can_drop(move |drag, _, _| {
            drag.downcast_ref::<TreeDrag>()
                .is_some_and(|drag| drag.accepted(owner, &types))
        })
        .drag_over::<TreeDrag>(move |s, _, _, _| s.bg(rgb(background)))
        .on_drop(cx.listener(move |app, drag: &TreeDrag, _, _| {
            app.send(json!({
                "type":"treeAction", "action":"drop", "operation":drag.operation.get().to_string(),
                "id":id, "version":version, "handle":handle,
            }));
        }))
}

// Only one extension tree is visible at a time. Hover its Activity Bar icon
// during a compatible drag to reveal the other tree without ending the drag.
pub(super) fn rail(icon: Stateful<Div>, side: Sidebar, cx: &Context<Workbench>) -> Stateful<Div> {
    let Sidebar::Tree(ix) = side else {
        return icon;
    };
    icon.on_drag_move::<TreeDrag>(cx.listener(
        move |app, event: &gpui::DragMoveEvent<TreeDrag>, window, cx| {
            if app.sidebar != side
                && event.bounds.contains(&event.event.position)
                && let Some((tree, _)) = app.trees.get(ix)
                && event.drag(cx).accepted(cx.entity_id(), &tree.drop_types)
            {
                app.show_side(side, window, cx);
            }
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_compatible_tree_targets_in_the_source_window_accept_drags() {
        let drag = TreeDrag {
            owner: 1_u64.into(),
            operation: Cell::new(42),
            types: vec![
                "application/vnd.code.tree.source".into(),
                "text/plain".into(),
            ],
        };
        let supported = ["text/plain".into()];
        assert!(drag.accepted(drag.owner, &supported));
        assert!(!drag.accepted(2_u64.into(), &supported));
        assert!(!drag.accepted(drag.owner, &["text/uri-list".into()]));
        assert!(!drag.accepted(drag.owner, &[]));
    }
}
