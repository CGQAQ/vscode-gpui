//! Keep provider objects and DataTransfer payloads in the extension host.
use super::file_drop::FileDrag;
use super::rest::Held;
use super::tab_drag::TabDrag;
use super::*;
use gpui::{App, DragMoveEvent};
use std::cell::Cell;

/// What files and tabs of the app are for a tree.
const URIS: &str = "text/uri-list";

pub(super) struct TreeDrag {
    owner: gpui::EntityId,
    operation: Cell<u64>,
    types: Vec<String>,
}

impl TreeDrag {
    fn accepted(&self, owner: gpui::EntityId, types: &[String]) -> bool {
        self.owner == owner && self.types.iter().any(|mime| types.contains(mime))
    }

    fn dropped(&self, place: &Place) -> Value {
        json!({
            "type":"treeAction", "action":"drop", "operation":self.operation.get().to_string(),
            "id":place.id, "version":place.version, "handle":place.handle,
        })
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

pub(super) struct Preview(pub String);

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
            .raised(colors)
            .chosen(colors)
            .text_color(rgb(colors.row_text(true, colors.sidebar_text)))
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
    if item.resource.is_some() || (multiple && selected_resource) {
        types.push(URIS.into());
    }
    let is_file = types.iter().any(|kind| kind == URIS);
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
    let begin = move |drag: &TreeDrag, offset, w: &mut Window, cx: &mut App| {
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
            carry::Ghost::new(cx.new(|_| Preview(label.clone())), offset, w)
        })
    };
    if !is_file {
        return row.on_drag(drag, begin);
    }
    // An editor or a list of tabs can show the files.
    let [id, handle] = [&tree.id, &item.handle].map(String::to_owned);
    file_drop::with_tree(row, drag, cx, begin, move |app| {
        let tree = app.trees.iter().map(|(tree, _)| tree);
        let Some(tree) = tree.into_iter().find(|tree| tree.id == id) else {
            return vec![];
        };
        let many = tree.selection.contains(&handle);
        let goes = |row: &&host::TreeRow| match many {
            true => tree.selection.contains(&row.handle),
            false => row.handle == handle,
        };
        let files = tree.rows.iter().filter(goes);
        files
            .filter_map(|row| file(row.resource.as_deref()?))
            .collect()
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
    let place = Place {
        id: tree.id.clone(),
        version: tree.version,
        handle: item.map(|row| row.handle.clone()),
    };
    let [own, outside, file, tab] = [(); 4].map(|_| place.clone());
    let background = theme::line(cx, "list.dropBackground");
    let element = match item {
        None => element.on_drag_move(file_drop::external_move),
        Some(row) if row.branch && !row.expanded => opens_late(element, tree, row, cx),
        Some(_) => element,
    };
    element
        .can_drop(move |drag, _, _| {
            if let Some(drag) = drag.downcast_ref::<TreeDrag>() {
                drag.accepted(owner, &types)
            } else if let Some(drag) = drag.downcast_ref::<FileDrag>() {
                takes(drag, owner, &types)
            } else if let Some(drag) = drag.downcast_ref::<gpui::ExternalPaths>() {
                accepts_files(&types, drag.paths())
            } else {
                drag.is::<TabDrag>() && types.iter().any(|kind| kind == URIS)
            }
        })
        .drag_over::<TreeDrag>(move |s, _, _, _| s.bg(background))
        .drag_over::<gpui::ExternalPaths>(move |s, _, _, _| s.bg(background))
        .drag_over::<FileDrag>(move |s, _, _, _| s.bg(background))
        .drag_over::<TabDrag>(move |s, _, _, _| s.bg(background))
        .on_drop(cx.listener(move |app, drag: &gpui::ExternalPaths, _, cx| {
            app.drop_on_tree(&outside, drag.paths(), false, cx);
        }))
        .on_drop(
            cx.listener(move |app, drag: &FileDrag, _, cx| match &drag.tree {
                Some(drag) => app.send(drag.dropped(&file)),
                None => app.drop_on_tree(&file, drag.paths(), true, cx),
            }),
        )
        .on_drop(cx.listener(move |app, drag: &TabDrag, _, cx| {
            let ix = drag.index(app, owner);
            let path = ix.and_then(|ix| app.tabs[ix].file()).map(Path::to_owned);
            app.drop_on_tree(&tab, path.as_slice(), true, cx);
        }))
        .on_drop(cx.listener(move |app, drag: &TreeDrag, _, _| {
            app.send(drag.dropped(&own));
        }))
}

/// What a row stands for, if that is a file. Another computer's has an address.
fn file(resource: &Path) -> Option<PathBuf> {
    match resource.is_absolute() {
        true => Some(resource.to_owned()),
        false => crate::remote::parse(resource.to_str()?),
    }
}

/// Whether a tree takes rows of a tree, or files of a list.
fn takes(drag: &FileDrag, owner: gpui::EntityId, types: &[String]) -> bool {
    match &drag.tree {
        Some(drag) => drag.accepted(owner, types),
        None => types.iter().any(|kind| kind == URIS) && file_drop::valid_paths(drag.paths()),
    }
}

/// A row of a tree, or the room below the rows.
#[derive(Clone)]
struct Place {
    id: String,
    version: u64,
    handle: Option<String>,
}

impl Workbench {
    /// `inside` tells that the files are from a part of this app. The tree gets
    /// only their addresses then.
    fn drop_on_tree(
        &mut self,
        place: &Place,
        paths: &[PathBuf],
        inside: bool,
        cx: &mut Context<Self>,
    ) {
        let Place {
            id,
            version,
            handle,
        } = place;
        let tree = self.visible_tree(id);
        if tree.is_none_or(|tree| tree.version != *version)
            || !file_drop::valid_paths(paths)
            || !self.may_use_extensions(cx)
        {
            return;
        }
        let mut event = json!({
            "type":"treeAction", "action":"dropFiles", "id":id,
            "version":version, "paths":paths, "inside":inside,
        });
        if let Some(handle) = handle {
            event["handle"] = json!(handle);
        }
        self.send(event);
    }
}

/// A closed row opens for what the tree takes, if that waits there.
fn opens_late<T: InteractiveElement>(
    row: T,
    tree: &host::Tree,
    item: &host::TreeRow,
    cx: &Context<Workbench>,
) -> T {
    let held = [(); 4].map(|_| Held::Row(tree.id.clone(), item.handle.clone()));
    let [own, other, file, tab] = held;
    let [types, kinds, takes_files] = [(); 3].map(|_| tree.drop_types.clone());
    let takes_tabs = types.iter().any(|kind| kind == URIS);
    row.on_drag_move(
        cx.listener(move |app, event: &DragMoveEvent<TreeDrag>, w, cx| {
            let here = event.bounds.contains(&event.event.position)
                && event.drag(cx).accepted(cx.entity_id(), &types);
            app.rest_on(&own, here, w, cx);
        }),
    )
    .on_drag_move(cx.listener(
        move |app, event: &DragMoveEvent<gpui::ExternalPaths>, w, cx| {
            let here = event.bounds.contains(&event.event.position)
                && accepts_files(&kinds, event.drag(cx).paths());
            app.rest_on(&other, here, w, cx);
        },
    ))
    .on_drag_move(
        cx.listener(move |app, event: &DragMoveEvent<FileDrag>, w, cx| {
            let here = event.bounds.contains(&event.event.position)
                && takes(event.drag(cx), cx.entity_id(), &takes_files);
            app.rest_on(&file, here, w, cx);
        }),
    )
    .on_drag_move(
        cx.listener(move |app, event: &DragMoveEvent<TabDrag>, w, cx| {
            let here = takes_tabs && event.bounds.contains(&event.event.position);
            app.rest_on(&tab, here, w, cx);
        }),
    )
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
