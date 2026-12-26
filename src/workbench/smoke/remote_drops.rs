//! Files of "another computer" that are dragged from lists into editors, texts
//! and views, and what is pasted there.
use super::*;
use crate::{registry::details::TEST_PNG, remote, workbench::distant::Reach};
use gpui::{
    AnyWindowHandle, AsyncApp, ClipboardItem, ExternalPaths, FileDropEvent, Modifiers,
    ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, UniformListScrollHandle, point,
};

const ROW: f32 = 22.;
const TREE: &str = "workbench.view.extension.crates";

/// The folder as the window knows it, and where it really is.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let real = there.join("files");
    let path = real.to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), real)
}

pub(super) fn launch(root: &Path, cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Trust Workspace");
    let (folder, there) = folder();
    fs::create_dir_all(there.join("deep")).unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt", "deep/inside.txt"] {
        fs::write(there.join(name), format!("{name}\n")).unwrap();
    }
    fs::write(there.join("notes.md"), "Read this page.\n\n\n\n").unwrap();
    fs::write(there.join("sky.png"), TEST_PNG).unwrap();
    let outside = root.with_file_name("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("sun.png"), TEST_PNG).unwrap();
    // A server of VS Code brings an extension with this name along.
    let host = Path::new(env!("CARGO_MANIFEST_DIR")).join("host");
    let markdown = there.with_file_name("server");
    let markdown = markdown.join("builtin/markdown-language-features");
    fs::create_dir_all(markdown.join("media")).unwrap();
    let from = host.join("dist/markdown");
    for name in ["package.json", "package.nls.json"] {
        fs::copy(from.join(name), markdown.join(name)).unwrap();
    }
    for file in fs::read_dir(from.join("media")).unwrap() {
        let file = file.unwrap();
        fs::copy(file.path(), markdown.join("media").join(file.file_name())).unwrap();
    }
    let code = fs::read_to_string(from.join("extension.cjs")).unwrap();
    let service = "builtin/markdown/service.mjs";
    let near = format!("__dirname, \"../../{service}\"");
    assert!(code.contains(&near));
    let code = code.replace(&near, &json!(host.join(service)).to_string());
    fs::write(markdown.join("extension.cjs"), code).unwrap();
    let extension = root.with_file_name("drops-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"crates","publisher":"fixture","version":"1.0.0","extensionKind":["ui"],
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
          "viewsContainers":{"activitybar":[{"id":"crates","title":"Crates","icon":"$(package)"}]},
          "views":{"crates":[{"id":"crates.list","name":"Crates"}]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { window, workspace, TreeItem, Uri } = require('vscode');
exports.activate = context => {
  const { uri } = workspace.workspaceFolders[0];
  context.subscriptions.push(window.createTreeView('crates.list', {
    treeDataProvider: {
      getChildren: name => name ? [] : ['c.txt', 'd.txt'],
      getTreeItem: name => Object.assign(new TreeItem(Uri.joinPath(uri, name)), { id: name }),
    },
    dragAndDropController: {
      dragMimeTypes: ['text/uri-list'], dropMimeTypes: ['text/uri-list'],
      async handleDrop(target, transfer) {
        const list = await transfer.get('text/uri-list').asString();
        const file = Uri.parse(list), text = await workspace.fs.readFile(file);
        window.showInformationMessage(`${target} takes ${file.scheme} ${workspace.asRelativePath(file)}: ${text}`);
      },
    },
  }));
};
",
    )
    .unwrap();
    let remote = host.join("test/remote-fixture");
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![remote, extension],
        disable_extensions: false,
    }
}

/// The editors of each group. A star marks the active one of a group, and two
/// of them the one that is used.
fn editors(app: &Workbench) -> String {
    let groups = (0..app.groups.len()).map(|group| {
        let names = app.groups.indices(group).iter().map(|&ix| {
            let star = match app.groups.selected(group) == Some(ix) {
                true if ix == app.active => "**",
                true => "*",
                false => "",
            };
            format!("{}{star}", app.tab_name(ix).trim_end_matches(".txt"))
        });
        names.collect::<Vec<_>>().join(" ")
    });
    groups.collect::<Vec<_>>().join(" | ")
}

fn text(app: &Workbench) -> Option<&str> {
    let doc = app.tabs.get(app.active)?.text()?;
    Some(&doc.text)
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let (folder, there) = &folder();
    let outside = root.with_file_name("outside");
    let left = MouseButton::Left;
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    macro_rules! shows {
        ($editors:expr) => {
            wait_for!(|app: &Workbench, _: &App| editors(app) == $editors);
            draw(cx, "");
        };
    }
    macro_rules! reads {
        ($text:expr) => {
            wait_for!(|app: &Workbench, _: &App| { text(app) == Some($text) });
        };
    }
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(event, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let to = |cx: &mut AsyncApp, position: Point<Pixels>, modifiers: Modifiers| {
        let event = MouseMoveEvent {
            position,
            pressed_button: Some(left),
            modifiers,
        };
        send(cx, PlatformInput::MouseMove(event));
    };
    let press = |cx: &mut AsyncApp, position: Point<Pixels>, modifiers: Modifiers| {
        let event = MouseMoveEvent {
            position,
            modifiers,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseMove(event));
        let event = MouseDownEvent {
            position,
            modifiers,
            button: left,
            click_count: 1,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseDown(event));
    };
    let release = |cx: &mut AsyncApp, position: Point<Pixels>, modifiers: Modifiers| {
        let event = MouseUpEvent {
            position,
            button: left,
            modifiers,
            click_count: 1,
        };
        send(cx, PlatformInput::MouseUp(event));
    };
    // Take something, hold it over another place and let go.
    let drag = |cx: &mut AsyncApp,
                (from, end): (Point<Pixels>, Point<Pixels>),
                modifiers: Modifiers,
                name: &str| {
        press(cx, from, Modifiers::default());
        to(cx, from + point(px(6.), px(2.)), modifiers);
        to(cx, end - point(px(3.), px(2.)), modifiers);
        to(cx, end, modifiers);
        assert!(cx.update(|cx| cx.has_active_drag()));
        draw(cx, name);
        release(cx, end, modifiers);
        assert!(!cx.update(|cx| cx.has_active_drag()));
    };
    let none = Modifiers::default();
    // Where a row of a list is.
    let row = |cx: &mut AsyncApp, list: UniformListScrollHandle, ix: usize| {
        draw(cx, "");
        cx.update(|_| {
            let base = &list.0.borrow().base_handle;
            let top = base.bounds().origin + base.offset();
            top + point(px(70.), px(ROW * (ix as f32 + 0.5)))
        })
    };
    let file = |cx: &mut AsyncApp, path: &str| {
        let (list, ix) = view.read_with(cx, |app, _| {
            let ix = app.workspace.position(&folder.join(path)).unwrap();
            (app.tree_scroll.clone(), ix)
        });
        row(cx, list, ix)
    };
    // The empty end of a tab bar, and a place in the whole editor area.
    let space = |cx: &mut AsyncApp, group: usize| {
        view.read_with(cx, |app, _| {
            let area = app.groups.scroll(group).bounds();
            point(area.right() - px(12.), area.center().y)
        })
    };
    let tab = |cx: &mut AsyncApp, group: usize, slot: usize, part: f32| {
        view.read_with(cx, |app, _| {
            let area = app.groups.scroll(group).bounds_for_item(slot).unwrap();
            point(area.left() + area.size.width * part, area.center().y)
        })
    };
    let editor = |cx: &mut AsyncApp, x: f32, y: f32| {
        let layout = handle.update(cx, |_, w, cx| view.read(cx).panel_layout(w));
        let layout = layout.unwrap();
        let ([left, top], [width, height]) = (layout.origin, layout.editor);
        point(px(left + width * x), px(top + 35. + (height - 35.) * y))
    };
    // A place in the text of the active editor.
    let letter = |cx: &mut AsyncApp, at: usize| {
        draw(cx, "");
        view.read_with(cx, |app, cx| {
            let doc = app.tabs[app.active].text().unwrap();
            let bounds = doc.editor.read(cx).range_to_bounds(&(at..at)).unwrap();
            bounds.origin + point(px(1.), bounds.size.height / 2.)
        })
    };
    let select = |cx: &mut AsyncApp, line: usize, from: usize, to: usize| {
        view.update(cx, |app, cx| {
            let [from, to] = [from, to].map(|character| Pos { line, character });
            app.set_selection(app.active, from, to, cx);
        });
        draw(cx, "");
    };

    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Here);
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !app.trust.prompting);
    wait_for!(|app: &Workbench, _: &App| app.is_settled()
        && app.workspace.position(&folder.join("sky.png")).is_some());

    // Files open where they are dropped, as soon as they are here.
    let places = (file(cx, "a.txt"), editor(cx, 0.5, 0.5));
    drag(cx, places, none, "remote-drops-start");
    shows!("a**");
    reads!("a.txt\n");
    let places = (file(cx, "b.txt"), space(cx, 0));
    drag(cx, places, none, "");
    shows!("a b**");
    // Several keep their order, and the first one shows.
    let more = match cfg!(target_os = "macos") {
        true => Modifiers::command(),
        false => Modifiers::control(),
    };
    for name in ["c.txt", "d.txt", "b.txt"] {
        let place = file(cx, name);
        press(cx, place, more);
        release(cx, place, more);
    }
    view.read_with(cx, |app, _| {
        let chosen = |name: &str| app.explorer.selection.contains(&folder.join(name));
        assert_eq!(["b.txt", "c.txt", "d.txt"].map(chosen), [false, true, true]);
    });
    let places = (file(cx, "c.txt"), tab(cx, 0, 1, 0.2));
    drag(cx, places, none, "remote-drops-tabs");
    shows!("a c** d b");
    // An edge makes a new group.
    let places = (file(cx, "notes.md"), editor(cx, 0.97, 0.5));
    drag(cx, places, none, "remote-drops-edge");
    shows!("a c* d b | notes.md**");

    // With Shift, the path goes into the text, and other ways are offered.
    let shift = Modifiers::shift();
    let markdown = "Read this page.\n\n\n\n";
    reads!(markdown);
    let places = (file(cx, "deep"), letter(cx, 0));
    drag(cx, places, shift, "");
    reads!("[text](deep)Read this page.\n\n\n\n");
    key(cx, "escape");
    key(cx, "cmd-z");
    reads!(markdown);
    let places = (file(cx, "a.txt"), letter(cx, 17));
    drag(cx, places, shift, "remote-drops-shift");
    reads!("Read this page.\n\n[text](a.txt)\n\n");
    key(cx, "escape");
    draw(cx, "remote-drops-link");
    // A picture shows, and one of this computer is copied over there.
    let end = "Read this page.\n\n[text](a.txt)\n".len();
    let places = (file(cx, "sky.png"), letter(cx, end));
    drag(cx, places, shift, "");
    let shown = "Read this page.\n\n[text](a.txt)\n![alt text](sky.png)\n";
    reads!(shown);
    key(cx, "escape");
    let position = letter(cx, shown.len());
    let held = |cx: &mut AsyncApp, modifiers: Modifiers| {
        let event = ModifiersChangedEvent {
            modifiers,
            ..Default::default()
        };
        send(cx, PlatformInput::ModifiersChanged(event));
    };
    held(cx, shift);
    let paths = ExternalPaths([outside.join("sun.png")].into_iter().collect());
    let drop = FileDropEvent::Entered { position, paths };
    send(cx, PlatformInput::FileDrop(drop));
    for _ in 0..2 {
        let drop = FileDropEvent::Pending { position };
        send(cx, PlatformInput::FileDrop(drop));
    }
    let drop = FileDropEvent::Submit { position };
    send(cx, PlatformInput::FileDrop(drop));
    held(cx, none);
    let shown = format!("{shown}![alt text](sun.png)");
    reads!(shown.as_str());
    let has = |name: &str| fs::read(there.join(name)).is_ok_and(|bytes| bytes == TEST_PNG);
    wait_for!(|_: &Workbench, _: &App| has("sun.png"));
    key(cx, "escape");
    draw(cx, "remote-drops-picture");

    // What is pasted becomes a link or a picture as well.
    wait_for!(|app: &Workbench, _: &App| app.extension_paste.support.builtin.files);
    let put = |cx: &mut AsyncApp, item: ClipboardItem| cx.update(|cx| clipboard::put(item, cx));
    put(
        cx,
        ClipboardItem::new_string("https://example.com/page".into()),
    );
    select(cx, 0, 5, 9);
    key(cx, "cmd-v");
    let shown = shown.replace("this", "[this](https://example.com/page)");
    reads!(shown.as_str());
    key(cx, "escape");
    let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, TEST_PNG.to_vec());
    put(cx, ClipboardItem::new_image(&image));
    select(cx, 1, 0, 0);
    key(cx, "cmd-v");
    let shown = shown.replacen("\n\n", "\n![alt text](image.png)\n", 1);
    reads!(shown.as_str());
    wait_for!(|_: &Workbench, _: &App| has("image.png"));
    key(cx, "escape");
    draw(cx, "remote-drops-pasted");
    // So does a file that was copied in the Explorer.
    let copied = folder.join("deep").join("inside.txt");
    cx.update(|cx| clipboard::files::put_files(&[copied], cx));
    select(cx, 0, 0, 0);
    key(cx, "cmd-v");
    let shown = format!("[text](deep/inside.txt){shown}");
    reads!(shown.as_str());
    key(cx, "escape");

    // A view of an extension takes files, and gives those of its rows.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.show_stack(TREE, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.trees.iter().any(|(tree, _)| tree.rows.len() == 2));
    let list = view.read_with(cx, |app, _| app.trees[0].1.clone());
    let places = (tab(cx, 0, 0, 0.5), row(cx, list.clone(), 1));
    drag(cx, places, none, "remote-drops-tree");
    wait_for!(|app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|line| line.contains("d.txt takes vscode-remote a.txt: a.txt")));
    let places = (row(cx, list, 0), space(cx, 1));
    drag(cx, places, none, "remote-drops-row");
    shows!("a* c d b | notes.md c**");

    println!(
        "Verified files of another computer that are dropped into editors, texts and views, and links and pictures that are pasted there."
    );
}
