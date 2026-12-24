//! Editors above the others: which open there, the size and the place of the
//! box, how it closes, and where the keyboard goes.
use super::*;
use crate::workbench::{
    modal::{self, EXTENSIONS, Frame, Room, SETTING},
    parts::Part,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("above");
    fs::create_dir_all(&base).unwrap();
    for (name, text) in [("one.txt", "first\n"), ("two.txt", "second\n")] {
        fs::write(base.join(name), text).unwrap();
    }
    fs::create_dir(base.join("pictures")).unwrap();
    for (name, color) in [("1.png", [200, 40, 40]), ("2.png", [40, 160, 60])] {
        let [r, g, b] = color;
        let picture = image::RgbaImage::from_pixel(90, 60, image::Rgba([r, g, b, 255]));
        picture.save(base.join("pictures").join(name)).unwrap();
    }
    let clip = include_str!("clip.txt").replace('\n', "");
    fs::write(base.join("clip.webm"), STANDARD.decode(clip).unwrap()).unwrap();
    let extension = root.with_file_name("above-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"above","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
            "commands":[
                {"command":"above.groups","title":"Groups","icon":"$(book)"},
                {"command":"above.behind","title":"Open Behind"}],
            "menus":{"modalEditor/editorTitle":[
                {"command":"above.groups","group":"navigation","when":"editorPartModal || editorPartModalVisible"}]}
        }}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window, Uri } = require('vscode');
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('above.groups', () => window.showInformationMessage(JSON.stringify(
    window.tabGroups.all.map(group => [group.viewColumn, group.isActive, group.tabs.map(tab => tab.label)])))),
  commands.registerCommand('above.behind', () => window.showTextDocument(
    Uri.file(require('path').join(process.env.ABOVE ?? __dirname, '..', 'above', 'two.txt')), { preserveFocus: true })));
",
    )
    .unwrap();
    let mut other = root.with_file_name("other-extension");
    fs::create_dir(&other).unwrap();
    fs::write(
        other.join("package.json"),
        r#"{"name":"other","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"}}"#,
    )
    .unwrap();
    other = workspace::canonicalize(&other).unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("one.txt").into()],
        extensions: vec![extension, other],
    }
}

/// The names of the tabs above the others.
fn above(app: &Workbench) -> Vec<String> {
    let group = app.groups.above();
    let tabs = group.map(|group| app.groups.indices(group)).unwrap_or(&[]);
    tabs.iter().map(|&ix| app.tab_name(ix)).collect()
}

fn active(app: &Workbench) -> String {
    app.tab_name(app.active)
}

#[allow(clippy::too_many_lines)]
pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize),
    drag: impl Fn(&mut AsyncApp, [f32; 2], [f32; 2]),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = workspace::canonicalize(root.with_file_name("above")).unwrap();
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].editor().unwrap().clone();
                editor.update(cx, |state, cx| state.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let part = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.focused_part(w, cx))
            .unwrap()
    };
    let inside = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.modal.focus.contains_focused(w, cx))
            .unwrap()
    };
    let room = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |_, w, _| {
                let size = w.viewport_size();
                Room {
                    size: [size.width.into(), size.height.into()],
                    top: 35.,
                }
            })
            .unwrap()
    };
    let frame = |cx: &mut AsyncApp| -> Frame {
        let room = room(cx);
        view.read_with(cx, |app, _| app.modal_frame(room))
    };
    let names = |cx: &mut AsyncApp| view.read_with(cx, |app, _| above(app));
    let toast = |cx: &mut AsyncApp| {
        view.update(cx, |app, _| app.toast.take())
            .map(|(_, text)| text)
    };
    let none: [&str; 0] = [];

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.above"));
    open(cx, "one.txt");
    // Workflows leave these pages beside the others unless they ask.
    set(cx, SETTING, json!("off"));
    run(cx, "settings");
    assert_eq!(names(cx), none);
    run(cx, "close");

    set(cx, SETTING, json!("some"));
    draw(cx, "modal-editor-before");
    run(cx, "settings");
    draw(cx, "modal-editor-settings");
    assert_eq!(names(cx), ["Settings"]);
    assert!(inside(cx));
    view.read_with(cx, |app, _| {
        assert_eq!((app.groups.grid_len(), app.groups.len()), (1, 2));
        assert_eq!(
            app.groups.selected(0).map(|ix| app.tab_name(ix)).as_deref(),
            Some("one.txt")
        );
    });

    // Extensions see one more group.
    view.update(cx, |app, _| app.execute("above.groups"));
    wait_for!(|app: &Workbench, _: &App| app.toast.is_some());
    assert_eq!(
        toast(cx).as_deref(),
        Some(r#"[[1,false,["one.txt"]],[2,true,["Settings"]]]"#)
    );

    // Tab goes around in the box. Shortcuts for the window behind do nothing.
    for name in ["tab", "tab", "tab", "tab", "shift-tab", "tab", "tab", "tab"] {
        press(cx, name);
        assert!(inside(cx), "{name}");
    }
    let bar = view.read_with(cx, |app, _| app.sidebar_visible);
    let command = if cfg!(target_os = "macos") {
        "cmd-b"
    } else {
        "ctrl-b"
    };
    press(cx, command);
    assert_eq!(view.read_with(cx, |app, _| app.sidebar_visible), bar);

    // Escape clears the search first.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let Some(Tab::Settings(page)) = app.tabs.get(app.active) else {
                panic!("no settings");
            };
            let filter = page.filter.clone();
            filter.update(cx, |input, cx| input.set_value("tab", w, cx));
            w.focus(&filter.focus_handle(cx), cx);
        })
        .unwrap();
    draw(cx, "");
    press(cx, "escape");
    if !names(cx).is_empty() {
        press(cx, "escape");
    }
    assert_eq!(names(cx), none);
    assert_eq!(view.read_with(cx, |app, _| active(app)), "one.txt");
    assert_eq!(part(cx), Some(Part::Editor));

    // The keyboard goes back to where it was.
    run(cx, "workbench.files.action.focusFilesExplorer");
    assert_eq!(part(cx), Some(Part::Primary));
    run(cx, crate::workbench::menus::shortcuts::OPEN);
    assert_eq!(names(cx), ["Keyboard Shortcuts"]);
    draw(cx, "modal-editor-shortcuts");
    // A click beside the box closes it.
    click(cx, 20., 300., 1);
    draw(cx, "");
    assert_eq!(names(cx), none);
    assert_eq!(part(cx), Some(Part::Primary));

    // The mouse moves and sizes the box.
    run(cx, "notifications.clearAll");
    run(cx, "settings");
    let usual = frame(cx);
    let header = [usual.at[0] + 200., usual.at[1] + 12.];
    drag(cx, header, [header[0] + 70., header[1] + 40.]);
    draw(cx, "");
    let moved = frame(cx);
    assert_eq!(moved.at, [usual.at[0] + 70., usual.at[1] + 40.]);
    assert_eq!(moved.size, usual.size);
    let corner = [moved.at[0] + moved.size[0], moved.at[1] + moved.size[1]];
    drag(cx, corner, [corner[0] - 120., corner[1] - 90.]);
    draw(cx, "modal-editor-moved");
    let small = frame(cx);
    assert_eq!(small.at, moved.at);
    assert_eq!(small.size, [moved.size[0] - 120., moved.size[1] - 90.]);
    // Another window of the profile has the same place.
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            let other = cx.new(|cx| Workbench::new(Launch::empty(true), w, cx));
            let size = w.viewport_size();
            let room = Room {
                size: [size.width.into(), size.height.into()],
                top: 35.,
            };
            other.update(cx, |app, _| {
                assert_eq!(app.modal_frame(room), small);
                app.session.take();
            });
        })
        .unwrap();
    let header = [small.at[0] + 200., small.at[1] + 12.];
    click(cx, header[0], header[1], 2);
    draw(cx, "");
    assert_eq!(frame(cx), usual);
    let header = [usual.at[0] + 200., usual.at[1] + 12.];
    click(cx, header[0], header[1], 2);
    draw(cx, "modal-editor-maximized");
    let all = frame(cx);
    assert!(all.size[0] > usual.size[0] && all.at[0] == 8.);
    run(cx, modal::MAXIMIZE);
    assert_eq!(frame(cx), usual);
    assert!(inside(cx));

    // A second page shares the box, and its changes are not lost.
    run(cx, "settings.user");
    assert_eq!(names(cx), ["Settings", "settings.json"]);
    draw(cx, "modal-editor-two");
    write(cx, "{ \"editor.tabSize\": 3 }\n");
    let question = "Do you want to save the changes you made to settings.json?";
    cx.update(|cx| answers::expect(cx, question, "Cancel"));
    press(cx, "escape");
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    draw(cx, "");
    assert_eq!(names(cx), ["Settings", "settings.json"]);
    cx.update(|cx| answers::expect(cx, question, "Don't Save"));
    press(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.groups.above().is_none());
    assert_eq!(view.read_with(cx, |app, _| active(app)), "one.txt");

    // Another file opens behind, and the box goes away.
    run(cx, "settings");
    open(cx, "two.txt");
    wait_for!(|app: &Workbench, _: &App| app.groups.above().is_none());
    assert_eq!(view.read_with(cx, |app, _| active(app)), "two.txt");
    // With the focus kept, the box stays.
    run(cx, "settings");
    view.update(cx, |app, _| app.execute("above.behind"));
    cx.background_executor()
        .timer(Duration::from_millis(400))
        .await;
    draw(cx, "");
    assert_eq!(names(cx), ["Settings"]);
    assert!(inside(cx));

    // Groups beside each other stay as they are.
    run(cx, "splitRight");
    run(cx, "workbench.action.focusLeftGroup");
    assert_eq!(view.read_with(cx, |app, _| app.groups.grid_len()), 1);
    assert!(inside(cx));
    run(cx, modal::TO_MAIN);
    view.read_with(cx, |app, _| {
        assert!(app.groups.above().is_none());
        assert_eq!((active(app).as_str(), app.groups.len()), ("Settings", 1));
        assert!(app.groups.indices(0).contains(&app.active));
    });
    run(cx, "close");

    // Other pages, over a panel that hides the editors.
    run(cx, "panel");
    run(cx, "workbench.action.toggleMaximizedPanel");
    let large = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.panel_maximized());
    assert!(large(cx));
    for (id, name) in [
        (
            "workbench.action.showRuntimeExtensions",
            "Running Extensions",
        ),
        ("workbench.profiles.actions.manageProfiles", "Profiles"),
    ] {
        run(cx, id);
        assert_eq!(names(cx), [name]);
        assert_eq!((large(cx), inside(cx)), (true, true), "{name}");
        run(cx, modal::CLOSE);
        assert!(large(cx) && names(cx).is_empty(), "{name}");
    }
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.browse_images(vec![base.join("pictures")], w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| above(app).len() == 1);
    draw(cx, "");
    cx.background_executor()
        .timer(Duration::from_millis(600))
        .await;
    draw(cx, "modal-editor-pictures");
    press(cx, "right");
    press(cx, "escape");
    assert!(large(cx) && names(cx).is_empty());
    run(cx, "panel");

    // The list goes on without the list.
    set(cx, EXTENSIONS, json!(true));
    run(cx, "extensions");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.preview_local("fixture.above", w, cx))
        .unwrap();
    draw(cx, "modal-editor-extension");
    let trail = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.modal_trail());
    let shown = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| match app.tabs.get(app.active) {
            Some(Tab::Extension(page)) => page.listing.id.clone(),
            _ => panic!("no extension"),
        })
    };
    let (at, count) = trail(cx).expect("a list");
    assert!(count > 1);
    let first = shown(cx);
    let (there, back) = if at == count {
        ("alt-up", "alt-down")
    } else {
        ("alt-down", "alt-up")
    };
    press(cx, there);
    assert_eq!(
        trail(cx),
        Some((if at == count { at - 1 } else { at + 1 }, count))
    );
    assert_ne!(shown(cx), first);
    press(cx, back);
    assert_eq!((trail(cx), shown(cx)), (Some((at, count)), first));
    press(cx, "escape");
    assert_eq!(names(cx), none);

    // All editors above. They have a tab bar and stay when others are chosen.
    set(cx, SETTING, json!("all"));
    run(cx, crate::workbench::closing::ALL);
    open(cx, "one.txt");
    open(cx, "two.txt");
    assert_eq!(names(cx), ["one.txt", "two.txt"]);
    let button = |app: &Workbench, cx: &App| {
        let actions = app.editor_title_actions(700., 0, cx);
        actions
            .iter()
            .any(|action| action.tooltip.starts_with("Groups"))
    };
    wait_for!(button);
    draw(cx, "modal-editor-all");
    write(cx, "changed\n");
    view.read_with(cx, |app, _| {
        assert!(app.tabs[app.active].dirty() && app.groups.len() == 2);
    });
    // A restart brings back what is not saved, beside the others.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.finish_session(false).unwrap();
            app.session.take();
            let launch = || Launch::from_args([base.as_os_str().to_owned()]).unwrap();
            let next = cx.new(|cx| Workbench::new(launch(), w, cx));
            next.update(cx, |app, _| {
                assert!(app.groups.above().is_none());
                let names: Vec<_> = (0..app.tabs.len()).map(|ix| app.tab_name(ix)).collect();
                assert_eq!(names, ["two.txt"]);
                assert!(app.tabs[0].dirty());
                app.session.take();
            });
        })
        .unwrap();
    cx.update(|cx| {
        answers::expect(
            cx,
            "Do you want to save the changes you made to two.txt?",
            "Don't Save",
        )
    });
    run(cx, modal::CLOSE);
    wait_for!(|app: &Workbench, _: &App| app.tabs.is_empty());

    #[cfg(windows)]
    {
        set(cx, SETTING, json!("some"));
        open(cx, "clip.webm");
        wait_for!(|app: &Workbench, _: &App| matches!(
            app.tabs.get(app.active),
            Some(Tab::Image(_))
        ));
        assert_eq!(names(cx), none);
        // A hidden window doesn't always get the whole screen. Then the page
        // only hears that it has it.
        const GROW: &str = r#"(async () => {
            const media = document.querySelector("video");
            if (!media || media.readyState < 1) return false;
            try {
                await media.requestFullscreen();
            } catch {
                const own = value => Object.defineProperty(document, "fullscreenElement",
                    { value, configurable: true });
                own(media);
                document.exitFullscreen = async () => own(null);
                document.dispatchEvent(new Event("fullscreenchange"));
            }
            return true;
        })()"#;
        const LEAVE: &str = r#"(() => {
            dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", cancelable: true }));
            return true;
        })()"#;
        let ask = async |cx: &mut AsyncApp, js: &str| -> Value {
            let (tell, told) = async_channel::bounded(1);
            view.read_with(cx, |app, cx| {
                let player = app.tabs[app.active].player(cx).unwrap().read(cx);
                if let Some(panel) = player.panel() {
                    let tell = move |found| {
                        let _ = tell.try_send(found);
                    };
                    panel.probe(js, tell).unwrap();
                }
            });
            serde_json::from_str(&told.recv().await.unwrap_or_default()).unwrap_or_default()
        };
        let mut asked = false;
        for _ in 0..200 {
            let run = json!({
                "expression": GROW, "userGesture": true, "awaitPromise": true,
            });
            let reply = view.read_with(cx, |app, cx| {
                let player = app.tabs[app.active].player(cx).unwrap().read(cx);
                let panel = player.panel()?;
                Some(panel.devtools("Runtime.evaluate", &run).unwrap())
            });
            if let Some(reply) = reply {
                let reply = reply.recv().await.unwrap_or_default();
                asked = reply.contains("\"value\":true");
            }
            if asked {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
            draw(cx, "");
        }
        assert!(asked, "the video did not load");
        wait_for!(|app: &Workbench, _: &App| app.modal_video().is_some());
        draw(cx, "modal-editor-video");
        assert_eq!(ask(cx, "document.fullscreenElement === null").await, true);
        view.read_with(cx, |app, _| {
            assert_eq!((app.tabs.len(), app.groups.len()), (1, 1));
        });
        // The page hears that it is large now, and then Escape leaves it.
        for _ in 0..100 {
            ask(cx, LEAVE).await;
            draw(cx, "");
            if view.read_with(cx, |app, _| app.modal_video().is_none()) {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
        view.read_with(cx, |app, _| {
            assert!(app.modal_video().is_none());
            assert_eq!(app.tabs.len(), 1);
        });
        draw(cx, "modal-editor-video-back");
    }
    println!(
        "Verified editors above the others: settings, shortcuts, extensions and all files, their size and place, keys, unsaved changes, a restart and a large video."
    );
}
