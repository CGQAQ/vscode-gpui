//! Keep provider objects and DataTransfer payloads in the extension host.
use super::*;
use std::cell::Cell;
use view_locations::Side;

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

// Match Code - OSS getMediaOrTextMime and its binary fallback. The host
// checks actual file types on drop. Hover must never stat paths on the UI thread.
fn file_mime(path: &Path) -> &'static str {
    const BINARY: &str = "application/octet-stream";
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return BINARY;
    };
    // mime_guess recognizes many more extensions than the transfer provider.
    const STANDARD: &[&str] = &[
        "avi", "avif", "bmp", "css", "csv", "flv", "gif", "htm", "html", "ico", "ics", "js",
        "json", "m1v", "m2a", "m2v", "m3a", "mk3d", "mks", "mkv", "mov", "movie", "mp2", "mp2a",
        "mp3", "mp4", "mp4a", "mp4v", "mpe", "mpeg", "mpg", "mpg4", "mpga", "oga", "ogg", "ogv",
        "pdf", "png", "qt", "spx", "svg", "tga", "tif", "tiff", "ttf", "txt", "wasm", "webm",
        "webp", "wma", "wmv", "woff", "woff2", "xml",
    ];
    match ext.to_ascii_lowercase().as_str() {
        "aac" => "audio/x-aac",
        "jpe" | "jpeg" | "jpg" => "image/jpg",
        "map" => "application/json",
        "mid" | "midi" => "audio/midi",
        "mjs" => "text/javascript",
        "opus" => "audio/opus",
        "otf" => "font/otf",
        "psd" => "image/vnd.adobe.photoshop",
        "wav" => "audio/x-wav",
        ext if STANDARD.contains(&ext) => mime_guess::from_ext(ext).first_raw().unwrap_or(BINARY),
        _ => BINARY,
    }
}

fn accepts_files(types: &[String], paths: &[PathBuf]) -> bool {
    // Tree controller declarations are lowercased by treeDragOptions.
    !types.is_empty()
        && file_drop::valid_paths(paths)
        && (types
            .iter()
            .any(|mime| matches!(mime.as_str(), "files" | "text/uri-list"))
            || paths.iter().any(|path| {
                let offered = file_mime(path);
                types.iter().any(|mime| mime == offered)
            }))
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
    let file_id = id.clone();
    let file_handle = handle.clone();
    let colors = theme::palette(cx);
    let background = if item.is_some() {
        colors.selected
    } else {
        colors.hover
    };
    let element = if item.is_none() {
        element.on_drag_move(file_drop::external_move)
    } else {
        element
    };
    element
        .can_drop(move |drag, _, _| {
            drag.downcast_ref::<TreeDrag>()
                .is_some_and(|drag| drag.accepted(owner, &types))
                || drag
                    .downcast_ref::<gpui::ExternalPaths>()
                    .is_some_and(|drag| accepts_files(&types, drag.paths()))
        })
        .drag_over::<TreeDrag>(move |s, _, _, _| s.bg(rgb(background)))
        .drag_over::<gpui::ExternalPaths>(move |s, _, _, _| s.bg(rgb(background)))
        .on_drop(cx.listener(move |app, drag: &gpui::ExternalPaths, _, cx| {
            if app
                .visible_tree(&file_id)
                .is_none_or(|tree| tree.version != version)
                || !app.require_trust(cx)
            {
                return;
            }
            let mut event = json!({
                "type":"treeAction", "action":"dropFiles", "id":file_id,
                "version":version, "paths":drag.paths(),
            });
            if let Some(handle) = &file_handle {
                event["handle"] = json!(handle);
            }
            app.send(event);
        }))
        .on_drop(cx.listener(move |app, drag: &TreeDrag, _, _| {
            app.send(json!({
                "type":"treeAction", "action":"drop", "operation":drag.operation.get().to_string(),
                "id":id, "version":version, "handle":handle,
            }));
        }))
}

impl Workbench {
    /// Whether a view behind an icon of the activity bar takes a drag.
    fn takes(&self, stack: &str, accepts: impl Fn(&[String]) -> bool) -> bool {
        let shown = match Builtin::named(stack) {
            Some(kind) => self.side_visible(kind.sidebar()),
            None => {
                let shown = self.shown_stack(Side::Primary);
                self.sidebar_visible && shown.is_some_and(|shown| shown.id == stack)
            }
        };
        if shown {
            return false;
        }
        (self.trees.iter().map(|(tree, _)| tree))
            .filter(|tree| self.view_locations.place(&tree.id) == stack)
            .any(|tree| accepts(&tree.drop_types))
    }
}

// Trees of other containers are not visible. Hover the Activity Bar icon
// during a compatible drag to reveal them without ending the drag.
pub(super) fn rail(icon: Stateful<Div>, id: String, cx: &Context<Workbench>) -> Stateful<Div> {
    let other = id.clone();
    icon.on_drag_move::<gpui::ExternalPaths>(cx.listener(
        move |app, event: &gpui::DragMoveEvent<gpui::ExternalPaths>, window, cx| {
            if event.bounds.contains(&event.event.position)
                && app.takes(&other, |types| accepts_files(types, event.drag(cx).paths()))
            {
                file_drop::external_move(event, window, cx);
                app.show_stack(&other, window, cx);
            }
        },
    ))
    .on_drag_move::<TreeDrag>(cx.listener(
        move |app, event: &gpui::DragMoveEvent<TreeDrag>, window, cx| {
            let owner = cx.entity_id();
            if event.bounds.contains(&event.event.position)
                && app.takes(&id, |types| event.drag(cx).accepted(owner, types))
            {
                app.show_stack(&id, window, cx);
            }
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_targets_use_the_extension_host_transfer_types() {
        let dir = std::env::temp_dir();
        let paths = [dir.join("δ.TXT"), dir.join("graph.PNG")];
        for mime in ["files", "text/uri-list", "text/plain", "image/png"] {
            assert!(accepts_files(&[mime.into()], &paths), "{mime}");
        }
        assert!(!accepts_files(&[], &paths));
        for mime in [
            "application/vnd.code.tree.test",
            "image/gif",
            "application/octet-stream",
        ] {
            assert!(!accepts_files(&[mime.into()], &paths), "{mime}");
        }
        assert_eq!(file_mime(Path::new("script.MJS")), "text/javascript");
        assert_eq!(file_mime(Path::new("photo.jpeg")), "image/jpg");
        assert_eq!(file_mime(Path::new("source.map")), "application/json");
        assert_eq!(file_mime(Path::new("main.rs")), "application/octet-stream");
        assert_eq!(file_mime(Path::new("LICENSE")), "application/octet-stream");
    }

    #[test]
    fn invalid_external_paths_reject_the_entire_gesture() {
        let types = ["files".into()];
        let path = std::env::temp_dir().join("file.txt");
        assert!(!accepts_files(&types, &[]));
        assert!(accepts_files(&types, &vec![path.clone(); 64]));
        assert!(!accepts_files(&types, &vec![path.clone(); 65]));
        assert!(!accepts_files(&types, &[path.clone(), "relative".into()]));
        assert!(!accepts_files(&types, &[path.join("a\0b")]));
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let invalid = std::ffi::OsString::from_vec(vec![0xff]);
            assert!(!accepts_files(&types, &[path.join(invalid)]));
        }
    }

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
