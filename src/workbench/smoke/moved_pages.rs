//! Pictures and editors of extensions go along when their file gets another
//! name or goes to another disk. Then a box that checks all rows of a list.
use super::*;
use gpui::{
    AsyncApp, InputEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, point,
};
use serde_json::json;

const FRUIT: &str = r"
const { commands, window } = require('vscode');
exports.activate = context => context.subscriptions.push(commands.registerCommand('fruit.ask', async () => {
  const rows = ['Apple', 'Apricot', 'Banana', 'Cherry'].map(label => ({ label, picked: label === 'Cherry' }));
  const chosen = await window.showQuickPick(rows, { canPickMany: true, placeHolder: 'What do you like?' });
  window.showInformationMessage('chose ' + chosen?.map(row => row.label).join(', '));
}));
";
const DRAWING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80"><circle cx="60" cy="40" r="30" fill="#2060ff"/></svg>"##;

/// What a page of the extension shows.
const SHOWN: &str = "document.querySelector('p')?.textContent";

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("moved-pages")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    for name in ["art", "another disk", ".vscode"] {
        fs::create_dir_all(base.join(name)).unwrap();
    }
    let write = |name: &str, contents: &[u8]| fs::write(base.join(name), contents).unwrap();
    write("art/drawing.svg", DRAWING.as_bytes());
    write("art/a.sheet", b"one");
    write("art/b.grid", &[0, 1, 2]);
    write("art/left.txt", b"left\n");
    write("art/right.txt", b"right\n");
    let settings = json!({
        "explorer.confirmDragAndDrop": false,
        "explorer.confirmUndo": "light",
        "files.enableTrash": false,
    });
    write(".vscode/settings.json", settings.to_string().as_bytes());
    let extension = root.with_file_name("fruit-extension");
    fs::create_dir(&extension).unwrap();
    let manifest = json!({
        "name": "fruit", "publisher": "fixture", "version": "1.0.0", "engines": { "vscode": "*" },
        "main": "./extension.cjs", "activationEvents": ["*"],
    });
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    fs::write(extension.join("extension.cjs"), FRUIT).unwrap();
    let mut launch = Launch::from_args([base.into_os_string()]).unwrap();
    let sheets = "host/test/sheets-fixture";
    launch.extensions = vec![
        extension,
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(sheets),
    ];
    launch
}

/// The tabs with their editors. A star marks unsaved changes.
fn open(app: &Workbench, base: &Path) -> Vec<String> {
    let tabs = app.tabs.iter().enumerate();
    let tabs = tabs.filter(|(ix, _)| !app.groups.is_inner(*ix));
    tabs.map(|(_, tab)| {
        let kind = match tab {
            Tab::Doc(_) | Tab::Linked(_) => "text",
            Tab::Image(_) => "picture",
            Tab::Custom(_) => "page",
            Tab::Unopened(_) => "waiting",
            Tab::Diff(..) => "comparison",
            _ => "other",
        };
        let path = tab.path().and_then(|path| path.strip_prefix(base).ok());
        let path = path.map(|path| path.to_string_lossy().replace('\\', "/"));
        let star = if tab.dirty() { " *" } else { "" };
        format!("{kind} {}{star}", path.unwrap_or_default())
    })
    .collect()
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    cx.update(answers::install);
    let base = workspace::canonicalize(folder(root)).unwrap();
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    macro_rules! has {
        ($wanted:expr) => {{
            let wanted = $wanted;
            wait_for!(|app: &Workbench, _: &App| {
                !app.explorer.busy() && open(app, &base) == wanted
            })
        }};
    }
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    let show = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        update(cx, &|app, w, cx| {
            app.open_file(&path, None, w, cx);
        });
    };
    let tell = |cx: &mut AsyncApp, id: &str| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":id,"args":[]}));
        });
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let rename = |cx: &mut AsyncApp, from: &str, to: &str| {
        let from = base.join(from);
        update(cx, &|app, w, cx| {
            app.exercise_rename(from.clone(), to, w, cx);
        });
    };
    let transfer = |cx: &mut AsyncApp, from: &str, to: &str| {
        let [from, to] = [from, to].map(|name| base.join(name));
        update(cx, &|app, w, cx| {
            app.drop_into(std::slice::from_ref(&from), &to, w, cx);
        });
    };
    let in_tree = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        update(cx, &|app, w, cx| {
            w.focus(&app.explorer.focus, cx);
            app.show_in_tree(&path, true);
        });
    };
    let said = |text: &'static str| {
        move |app: &Workbench, _: &App| app.output.iter().any(|line| line.contains(text))
    };
    let read = |name: &str| fs::read(base.join(name)).unwrap();
    // Wait until the page of a file shows this text.
    macro_rules! shows {
        ($name:expr, $wanted:expr) => {{
            show(cx, $name);
            let path = base.join($name);
            let mut found = String::new();
            for _ in 0..375 {
                let (tell, told) = async_channel::bounded(1);
                let asks = view.read_with(cx, |app, _| {
                    let tab = app.tabs.get(app.active);
                    let tab = tab.filter(|tab| tab.path() == Some(&*path));
                    tab.and_then(Tab::pane).is_some_and(|pane| {
                        let tell = move |found| {
                            let _ = tell.try_send(found);
                        };
                        pane.panel.probe(SHOWN, tell).is_ok()
                    })
                });
                if asks {
                    let answer = told.recv().await.unwrap_or_default();
                    found = serde_json::from_str(&answer).unwrap_or_default();
                }
                if found == $wanted {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
                draw(cx, "");
            }
            assert_eq!(found, $wanted);
        }};
    }

    wait_for!(|app: &Workbench, _: &App| {
        ["fixture.fruit", "test.sheets"]
            .iter()
            .all(|id| app.is_loaded(id))
    });
    show(cx, "art/drawing.svg");
    has!(["picture art/drawing.svg"]);
    shows!("art/a.sheet", "file one");
    tell(cx, "sheets.add");
    shows!("art/a.sheet", "file one+");
    shows!("art/b.grid", "file 0,1,2");
    tell(cx, "sheets.add");
    shows!("art/b.grid", "file 0,1,2,4");
    let sides = ["art/left.txt", "art/right.txt"].map(|name| base.join(name));
    update(cx, &|app, w, cx| {
        let [old, new] = sides.clone();
        app.compare_files(old, new, w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| {
        app.compared().is_some() && app.tabs.iter().filter_map(Tab::binary).all(|p| p.backed_up)
    });
    draw(cx, "moved-pages-before");

    // The folder of all of them gets another name. The comparison closes, and
    // nothing is saved.
    rename(cx, "art", "pictures");
    has!([
        "picture pictures/drawing.svg",
        "page pictures/a.sheet *",
        "page pictures/b.grid *",
    ]);
    assert!(!base.join("art").exists());
    shows!("pictures/a.sheet", "file one+");
    shows!("pictures/b.grid", "file 0,1,2,4");
    draw(cx, "moved-pages-renamed");
    assert_eq!(read("pictures/b.grid"), [0, 1, 2]);
    // The changes of the page would be lost on another disk.
    transfer(cx, "pictures", "another disk");
    wait_for!(said("Save b.grid before moving it to another disk."));
    run(cx, "save");
    has!([
        "picture pictures/drawing.svg",
        "page pictures/a.sheet *",
        "page pictures/b.grid",
    ]);
    assert_eq!(read("pictures/b.grid"), [0, 1, 2, 4]);

    // Another ending can mean another editor.
    show(cx, "pictures/drawing.svg");
    rename(cx, "pictures/drawing.svg", "drawing.txt");
    has!([
        "text pictures/drawing.txt",
        "page pictures/a.sheet *",
        "page pictures/b.grid",
    ]);
    draw(cx, "moved-pages-text");
    rename(cx, "pictures/drawing.txt", "drawing.svg");
    has!([
        "picture pictures/drawing.svg",
        "page pictures/a.sheet *",
        "page pictures/b.grid",
    ]);
    rename(cx, "pictures/a.sheet", "a.txt");
    has!([
        "picture pictures/drawing.svg",
        "text pictures/a.txt *",
        "page pictures/b.grid",
    ]);
    show(cx, "pictures/a.txt");
    run(cx, "save");
    has!([
        "picture pictures/drawing.svg",
        "text pictures/a.txt",
        "page pictures/b.grid",
    ]);
    assert_eq!(read("pictures/a.txt"), b"one+");
    rename(cx, "pictures/a.txt", "a.sheet");
    has!([
        "picture pictures/drawing.svg",
        "page pictures/a.sheet",
        "page pictures/b.grid",
    ]);

    // To another disk, with an unsaved text.
    show(cx, "pictures/left.txt");
    update(cx, &|app, w, cx| {
        let editor = app.tabs[app.active].doc().unwrap().editor.clone();
        editor.update(cx, |editor, cx| editor.insert("new ", w, cx));
    });
    let near = |star: &str| {
        [
            "picture pictures/drawing.svg".to_owned(),
            "page pictures/a.sheet".to_owned(),
            "page pictures/b.grid".to_owned(),
            format!("text pictures/left.txt{star}"),
        ]
    };
    let far = |star: &str| near(star).map(|tab| tab.replace("pictures/", "another disk/pictures/"));
    let steps = |app: &Workbench| app.explorer.steps().map(|steps| steps.len());
    let before = view.read_with(cx, |app, _| steps(app));
    let hold = |held| explorer::HELD.store(held, std::sync::atomic::Ordering::Relaxed);
    let is_moving = |app: &Workbench, _: &App| {
        let row = app.explorer.copying().map(|[row, ..]| row);
        row == Some("Moving files…")
    };
    hold(true);
    transfer(cx, "pictures", "another disk");
    wait_for!(is_moving);
    draw(cx, "moved-pages-moving");
    key(cx, "escape");
    wait_for!(said("File operation canceled."));
    has!(near(" *"));
    assert_eq!(read("pictures/a.sheet"), b"one+");
    assert_eq!(fs::read_dir(base.join("another disk")).unwrap().count(), 0);
    assert_eq!(view.read_with(cx, |app, _| steps(app)), before);

    // All files arrive, also what is not saved. Nothing stays behind.
    hold(false);
    let names = |folder: &str| {
        let entries = fs::read_dir(base.join(folder)).unwrap();
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = names.collect();
        names.sort();
        names
    };
    transfer(cx, "pictures", "another disk");
    has!(far(" *"));
    wait_for!(|_: &Workbench, _: &App| names("") == [".vscode", "another disk"]);
    assert_eq!(names("another disk"), ["pictures"]);
    shows!("another disk/pictures/b.grid", "file 0,1,2,4");
    draw(cx, "moved-pages-far");
    show(cx, "another disk/pictures/left.txt");
    run(cx, "save");
    has!(far(""));
    assert_eq!(read("another disk/pictures/left.txt"), b"new left\n");

    // Undo brings them back. A canceled Redo stays in the list.
    in_tree(cx, "another disk/pictures");
    key(cx, "cmd-z");
    has!(near(""));
    wait_for!(|_: &Workbench, _: &App| names("another disk").is_empty());
    assert_eq!(read("pictures/left.txt"), b"new left\n");
    assert_eq!(names("pictures").len(), 5);
    in_tree(cx, "pictures");
    let before = view.read_with(cx, |app, _| steps(app));
    hold(true);
    key(cx, "cmd-y");
    wait_for!(is_moving);
    key(cx, "escape");
    has!(near(""));
    assert_eq!(view.read_with(cx, |app, _| steps(app)), before);
    assert_eq!(names("another disk").len(), 0);

    // One box for all rows of a list. The filter limits it.
    tell(cx, "fruit.ask");
    wait_for!(|app: &Workbench, _: &App| app.choices.len() == 4);
    let checked = |app: &Workbench| {
        let checked = app.picker.as_ref().and_then(Picker::checked);
        checked.map(|checked| checked.iter().copied().collect::<Vec<_>>())
    };
    view.read_with(cx, |app, _| assert_eq!(checked(app), Some(vec![3])));
    draw(cx, "check-all-before");
    let click = |cx: &mut AsyncApp| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let position = point(w.viewport_size().width / 2. - px(278.), px(31.));
                let (button, click_count) = (MouseButton::Left, 1);
                let moved = MouseMoveEvent {
                    position,
                    ..Default::default()
                };
                let down = MouseDownEvent {
                    button,
                    position,
                    click_count,
                    ..Default::default()
                };
                let up = MouseUpEvent {
                    button,
                    position,
                    click_count,
                    ..Default::default()
                };
                w.dispatch_event(moved.to_platform_input(), cx);
                w.dispatch_event(down.to_platform_input(), cx);
                w.dispatch_event(up.to_platform_input(), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    click(cx);
    view.read_with(cx, |app, _| {
        assert_eq!(checked(app), Some(vec![0, 1, 2, 3]))
    });
    draw(cx, "check-all");
    let found = screen_reader_probe::read(view, cx, &draw).await;
    let all = found.find("CheckBox", "Toggle all checkboxes");
    assert_eq!(all["toggled"], "True");
    for letter in ["a", "p"] {
        key(cx, letter);
    }
    wait_for!(|app: &Workbench, _: &App| app.choices.len() == 2);
    click(cx);
    view.read_with(cx, |app, _| assert_eq!(checked(app), Some(vec![2, 3])));
    draw(cx, "check-all-filtered");
    key(cx, "enter");
    wait_for!(said("chose Banana, Cherry"));

    println!(
        "Verified that pictures and editors of extensions follow their files: other names, folders, other editors for a new name, unsaved changes, another disk with Cancel and Undo, and a box that checks all rows of a list."
    );
}
