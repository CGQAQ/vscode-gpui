//! Colors of the window by their names in VS Code. Each scene gives its
//! names one color each, and every color has to be in the picture.
use super::*;
use crate::workbench::{
    diff::many::{Entry, Opening},
    notices,
    view_locations::Side,
};
use gpui::{
    AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, point,
};
use std::collections::HashSet;

pub(super) fn launch(root: &Path) -> Launch {
    let long = (1..60).map(|i| format!("    let line_{i} = {i};\n"));
    let long = format!("fn main() {{\n{}}}\n", long.collect::<String>());
    for (name, text) in [
        ("main.rs", &*long),
        ("new.txt", "one\nother words here\nthree\nfour\n"),
        ("notes.txt", "Notes\n"),
        ("old.txt", "zero\none\nsome words here\nthree\n"),
    ] {
        fs::write(root.join(name), text).unwrap();
    }
    Launch {
        project: workspace::Project::open(vec![root.to_owned()]).unwrap(),
        disable_extensions: true,
        files: vec![
            root.join("notes.txt").into(),
            root.join("new.txt").into(),
            root.join("main.rs").into(),
        ],
        extensions: vec![],
    }
}

/// Colors that no theme has and that are far from each other.
fn unusual(ix: usize) -> u32 {
    let part = |step: usize, from: usize| (from + ix * step % 199) as u32;
    part(37, 0x31) << 16 | part(83, 0x2b) << 8 | part(131, 0x27)
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let mut missing: Vec<String> = vec![];
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            let value = Some(value);
            app.write_setting(false, &[name], value, cx).unwrap();
        });
        draw(cx, "");
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, |w, cx| {
                    w.dispatch_event(event, cx);
                })
            })
            .unwrap();
        draw(cx, "");
    };
    let to = |cx: &mut AsyncApp, x: f32, y: f32, pressed: bool| {
        send(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(x), px(y)),
                pressed_button: pressed.then_some(MouseButton::Left),
                ..Default::default()
            }),
        )
    };
    let down = |cx: &mut AsyncApp, x: f32, y: f32| {
        send(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                position: point(px(x), px(y)),
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
        )
    };
    let up = |cx: &mut AsyncApp, x: f32, y: f32| {
        send(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                position: point(px(x), px(y)),
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
        )
    };
    // Thin icons, words and stripes may have no pixel of just their color.
    let mut scene = |cx: &mut AsyncApp, scene: &str, names: &[&str]| {
        let colors = names.iter().enumerate().map(|(ix, name)| {
            let color = json!(format!("#{:06x}", unusual(ix)));
            ((*name).to_owned(), color)
        });
        let colors = Value::Object(colors.collect());
        set(cx, "workbench.colorCustomizations", colors);
        draw(cx, &format!("colors-{scene}"));
        let image = view
            .downgrade()
            .update_in(cx, |_, w, _| w.render_to_image().unwrap())
            .unwrap();
        let seen: HashSet<_> = image.pixels().map(|pixel| pixel.0).collect();
        for (ix, name) in names.iter().enumerate() {
            let color = (unusual(ix) << 8 | 0xff).to_be_bytes();
            // Thin letters don't reach their color completely.
            let near = |pixel: &[u8; 4]| (0..4).all(|at| pixel[at].abs_diff(color[at]) < 4);
            if !seen.iter().any(near) {
                missing.push(format!("{scene}: {name}"));
            }
        }
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs.len() == 3
        && app.host.is_none());
    let front = view
        .downgrade()
        .update_in(cx, |_, w, _| w.is_window_active())
        .unwrap();
    let (title, center, part) = match front {
        true => (
            ["titleBar.activeBackground", "titleBar.activeForeground"],
            ["commandCenter.foreground", "commandCenter.border"],
            "statusBar.background",
        ),
        false => (
            ["titleBar.inactiveBackground", "titleBar.inactiveForeground"],
            [
                "commandCenter.inactiveForeground",
                "commandCenter.inactiveBorder",
            ],
            "statusBar.inactiveBackground",
        ),
    };

    // The window with two groups, and the keyboard in Explorer.
    set(cx, "workbench.editor.highlightModifiedTabs", json!(true));
    run(cx, "group.pin");
    run(cx, "workbench.action.splitEditorRight");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&root.join("notes.txt"), None, w, cx);
        })
        .unwrap();
    draw(cx, "");
    run(cx, "explorer");
    run(cx, "workbench.files.action.focusFilesExplorer");
    scene(
        cx,
        "window",
        &[
            title[0],
            title[1],
            "titleBar.border",
            center[0],
            center[1],
            "commandCenter.background",
            "activityBar.background",
            "activityBar.foreground",
            "activityBar.inactiveForeground",
            "activityBar.border",
            "activityBar.activeBorder",
            "sideBar.background",
            "sideBar.foreground",
            "sideBar.border",
            "sideBarTitle.background",
            "sideBarTitle.foreground",
            "sideBarTitle.border",
            "sideBarSectionHeader.background",
            "sideBarSectionHeader.foreground",
            "sideBarSectionHeader.border",
            "list.activeSelectionBackground",
            "list.activeSelectionForeground",
            "icon.foreground",
            part,
            "statusBar.border",
            "statusBar.foreground",
            "statusBarItem.remoteBackground",
        ],
    );
    scene(
        cx,
        "groups",
        &[
            "editorGroup.border",
            "editorGroupHeader.tabsBackground",
            "editorGroupHeader.tabsBorder",
            "editorGroupHeader.border",
            "tab.border",
            "tab.activeBackground",
            "tab.activeForeground",
            "tab.activeBorder",
            "tab.activeBorderTop",
            "tab.inactiveBackground",
            "tab.inactiveForeground",
            "tab.unfocusedActiveBackground",
            "tab.unfocusedActiveForeground",
            "tab.unfocusedActiveBorder",
            "tab.unfocusedActiveBorderTop",
            "tab.unfocusedInactiveBackground",
            "tab.unfocusedInactiveForeground",
            "tab.lastPinnedBorder",
            "breadcrumb.background",
            "breadcrumb.foreground",
        ],
    );
    to(cx, 150., 146., false);
    scene(cx, "row", &["list.hoverBackground", "list.hoverForeground"]);
    to(cx, 154., 52., false);
    scene(cx, "tool", &["toolbar.hoverBackground"]);
    let bar = view
        .downgrade()
        .update_in(cx, |_, w, _| f32::from(w.viewport_size().height) - 11.)
        .unwrap();
    to(cx, 70., bar, false);
    scene(cx, "status", &["statusBarItem.hoverBackground"]);
    down(cx, 70., bar);
    scene(cx, "pressed", &["statusBarItem.activeBackground"]);
    to(cx, 600., 300., false);
    up(cx, 600., 300.);

    // A file on its way to another folder or group.
    down(cx, 150., 146.);
    to(cx, 160., 150., true);
    to(cx, 700., 400., true);
    scene(cx, "drop", &["editorGroup.dropBackground"]);
    to(cx, 150., 102., true);
    scene(cx, "drag", &["list.dropBackground"]);
    key(cx, "escape");
    up(cx, 600., 300.);

    // The menu bar, on systems where the window draws it.
    if !cfg!(target_os = "macos") {
        down(cx, 59., 17.);
        up(cx, 59., 17.);
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .menu_bar
            .path()
            .starts_with("File"));
        to(cx, 90., 75., false);
        scene(
            cx,
            "menu",
            &[
                "menubar.selectionBackground",
                "menu.background",
                "menu.foreground",
                "menu.border",
                "menu.separatorBackground",
                "menu.selectionBackground",
                "menu.selectionForeground",
            ],
        );
        key(cx, "escape");
        key(cx, "escape");
        to(cx, 600., 300., false);
    }

    // The name of a new file that exists already.
    run(cx, "workbench.files.action.focusFilesExplorer");
    run(cx, "explorer.file");
    for letter in ["n", "e", "w", ".", "t", "x", "t"] {
        key(cx, letter);
    }
    scene(
        cx,
        "naming",
        &[
            "inputValidation.errorBackground",
            "inputValidation.errorForeground",
            "inputValidation.errorBorder",
        ],
    );
    key(cx, "escape");

    // The path above an editor, and lines that stay on top of it.
    let editor = view.update(cx, |app, _| app.tabs[app.active].editor().unwrap().clone());
    run(cx, "breadcrumbs.focusAndSelect");
    scene(cx, "path", &["breadcrumbPicker.background"]);
    key(cx, "escape");
    let scroll = |cx: &mut AsyncApp, row: f32| {
        editor.update(cx, |state, cx| {
            let height = f32::from(state.line_height().unwrap());
            state.set_scroll_y_f64(-f64::from(row * height), cx);
        });
        draw(cx, "");
    };
    scroll(cx, 30.);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let panes = &app.sticky.panes;
        panes
            .iter()
            .any(|pane| !pane.frame.borrow().rows.is_empty())
    });
    scene(
        cx,
        "sticky",
        &[
            "editorStickyScroll.background",
            "editorStickyScrollGutter.background",
            "editorStickyScroll.border",
        ],
    );
    scroll(cx, 0.);

    // Lists of the picker.
    run(cx, "quick");
    key(cx, "o");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.choices.iter().filter(|c| c.group.is_some()).count() > 1
    });
    draw(cx, "");
    scene(
        cx,
        "picker",
        &[
            "quickInput.background",
            "quickInput.foreground",
            "widget.border",
            "pickerGroup.border",
            "pickerGroup.foreground",
            "quickInputList.focusBackground",
            "quickInputList.focusForeground",
            "input.background",
        ],
    );
    scene(
        cx,
        "found",
        &[
            "list.highlightForeground",
            "quickInputList.focusHighlightForeground",
        ],
    );
    key(cx, "escape");

    // Messages.
    for level in ["error", "warn", "info"] {
        let text = format!("Something to read: {level}");
        view.update(cx, |app, cx| app.message(level, text, cx));
        let mark = match level {
            "error" => "notificationsErrorIcon.foreground",
            "warn" => "notificationsWarningIcon.foreground",
            _ => "notificationsInfoIcon.foreground",
        };
        scene(
            cx,
            level,
            &[
                mark,
                "notifications.background",
                "notifications.foreground",
                "notificationToast.border",
            ],
        );
    }

    run(cx, notices::SHOW);
    scene(
        cx,
        "list",
        &[
            "notificationCenterHeader.background",
            "notificationCenterHeader.foreground",
            "notificationCenter.border",
            "notifications.border",
        ],
    );
    run(cx, notices::CLEAR_ALL);

    // The fields and options of Search.
    run(cx, "search");
    run(cx, "toggleSearchCaseSensitive");
    scene(
        cx,
        "options",
        &[
            "inputOption.activeBackground",
            "inputOption.activeForeground",
            "inputOption.activeBorder",
        ],
    );

    // Matches, and the text that would replace them.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let term = app.search.query.clone();
            term.update(cx, |term, cx| term.set_value("words", w, cx));
            let new = app.search.replacement.clone();
            new.update(cx, |new, cx| new.set_value("things", w, cx));
            app.search.replacing = true;
            app.run_search(cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.search.searching
        && app.search.matches.len() == 2);
    view.update(cx, |app, _| app.search.replacing = false);
    let match_color = "editor.findMatchHighlightBackground";
    scene(cx, "matches", &[match_color]);
    view.update(cx, |app, _| app.search.replacing = true);
    scene(
        cx,
        "replaced",
        &[
            "diffEditor.removedTextBackground",
            "diffEditor.insertedTextBackground",
        ],
    );
    view.update(cx, |app, _| app.search.replacing = false);

    // What tests and programs do.
    run(cx, "workbench.view.testing");
    view.update(cx, |app, cx| {
        let states = ["passed", "failed", "errored", "queued", "skipped", "unset"];
        let rows = states.map(|state| {
            json!({
                "id": state, "label": state, "depth": 0, "expandable": false, "expanded": false,
                "runnable": true, "error": "", "line": 0, "column": 0, "state": state,
            })
        });
        app.testing.items = serde_json::from_value(json!(rows)).unwrap();
        cx.notify();
    });
    draw(cx, "");
    scene(
        cx,
        "tests",
        &[
            "testing.runAction",
            "testing.iconPassed",
            "testing.iconFailed",
            "testing.iconErrored",
        ],
    );
    view.update(cx, |app, _| app.testing.items.clear());

    // Problems in the text, and the panel.
    view.update(cx, |app, cx| {
        let path = workspace::canonicalize(root.join("main.rs")).unwrap();
        let rows = ["error", "warn", "info"].into_iter().enumerate();
        app.problems = rows
            .map(|(ix, severity)| {
                let row = json!({
                    "path": path, "line": ix + 1, "character": 4, "endLine": ix + 1,
                    "endCharacter": 18, "severity": severity, "message": "Look here",
                });
                serde_json::from_value(row).unwrap()
            })
            .collect();
        app.refresh_problems();
        app.sync_diagnostics(cx);
    });
    scene(
        cx,
        "problems",
        &[
            "editorError.foreground",
            "editorWarning.foreground",
            "editorInfo.foreground",
        ],
    );
    run(cx, "problems");
    scene(
        cx,
        "panel",
        &[
            "panel.background",
            "panel.border",
            "panelTitle.activeBorder",
            "panelTitle.activeForeground",
            "panelTitle.inactiveForeground",
            "problemsErrorIcon.foreground",
            "problemsWarningIcon.foreground",
            "problemsInfoIcon.foreground",
        ],
    );

    // Headers of views in the panel.
    let explorer = "workbench.view.explorer";
    let place = |cx: &mut AsyncApp, side| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.move_container(explorer, side, w, cx))
            .unwrap();
        draw(cx, "");
    };
    place(cx, Side::Panel);
    scene(
        cx,
        "headers",
        &[
            "panelSectionHeader.background",
            "panelSectionHeader.foreground",
            "panelSectionHeader.border",
        ],
    );
    place(cx, Side::Primary);
    run(cx, "workbench.action.closePanel");

    // Breakpoints, and the lines where a program waits.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let path = workspace::canonicalize(root.join("main.rs")).unwrap();
            app.open_file(&path, None, w, cx);
            app.debug.points = serde_json::from_value(json!([
                {"id": "on", "path": path, "line": 2, "enabled": true},
                {"id": "off", "path": path, "line": 3, "enabled": false},
                {"id": "lost", "path": path, "line": 4, "enabled": true, "verified": false},
            ]))
            .unwrap();
            app.debug.frames = serde_json::from_value(json!([
                {"path": path, "line": 6, "column": 1, "id": 1, "name": "inner"},
                {"path": path, "line": 8, "column": 1, "id": 2, "name": "outer"},
            ]))
            .unwrap();
        })
        .unwrap();
    run(cx, "debug.view");
    scroll(cx, 0.);
    let frames = [
        (
            1,
            "waits",
            "editor.stackFrameHighlightBackground",
            "debugIcon.breakpointCurrentStackframeForeground",
        ),
        (
            2,
            "called",
            "editor.focusedStackFrameHighlightBackground",
            "debugIcon.breakpointStackframeForeground",
        ),
    ];
    for (frame, name, back, icon) in frames {
        view.update(cx, |app, cx| {
            app.debug.selected = Some(frame);
            app.sync_debug_markers(cx);
        });
        scene(
            cx,
            name,
            &[
                back,
                icon,
                "debugIcon.breakpointForeground",
                "debugIcon.breakpointDisabledForeground",
                "debugIcon.breakpointUnverifiedForeground",
                "sideBarSectionHeader.background",
                "sideBarSectionHeader.border",
            ],
        );
    }
    view.update(cx, |app, cx| {
        let sessions = [("Server", "breakpoint"), ("Client", "exception")];
        let sessions = sessions.map(|(name, reason)| {
            json!({"id": name, "name": name, "status": "paused", "reason": reason})
        });
        app.debug.sessions = serde_json::from_value(json!(sessions)).unwrap();
        cx.notify();
    });
    draw(cx, "");
    scene(
        cx,
        "stops",
        &[
            "debugView.stateLabelBackground",
            "debugView.stateLabelForeground",
            "debugView.exceptionLabelBackground",
            "debugView.exceptionLabelForeground",
        ],
    );
    view.update(cx, |app, cx| {
        app.debug.sessions.clear();
        app.debug.points.clear();
        app.debug.frames.clear();
        app.debug.selected = None;
        app.sync_debug_markers(cx);
    });

    // Settings that have been changed have a line.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.show_settings(Some("@modified"), w, cx))
        .unwrap();
    draw(cx, "");
    scene(
        cx,
        "settings",
        &[
            "settings.headerForeground",
            "settings.modifiedItemIndicator",
            "settings.focusedRowBackground",
            "settings.dropdownBackground",
            "settings.dropdownForeground",
            "settings.dropdownBorder",
        ],
    );
    run(cx, menus::shortcuts::OPEN);
    scene(
        cx,
        "shortcuts",
        &[
            "keybindingTable.headerBackground",
            "keybindingTable.rowsBackground",
            "keybindingLabel.background",
            "keybindingLabel.foreground",
            "keybindingLabel.border",
        ],
    );

    // Two files side by side, which needs a wide editor.
    run(cx, "group.join");
    run(cx, "sidebar");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let [old, new] = ["old.txt", "new.txt"].map(|name| root.join(name));
            app.compare_files(old, new, w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active),
        Some(Tab::Diff(..))
    ));
    draw(cx, "");
    scene(
        cx,
        "changes",
        &[
            "diffEditor.removedLineBackground",
            "diffEditor.removedTextBackground",
            "diffEditor.removedTextBorder",
            "diffEditorGutter.removedLineBackground",
            "diffEditor.insertedLineBackground",
            "diffEditor.insertedTextBackground",
            "diffEditor.insertedTextBorder",
            "diffEditorGutter.insertedLineBackground",
            "diffEditor.border",
        ],
    );

    // The changes of several files.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let uri = |name: &str| {
                let path = workspace::canonicalize(root.join(name)).unwrap();
                String::from(url::Url::from_file_path(path).unwrap())
            };
            let entry = |old: Option<&str>, new: Option<&str>| Entry {
                original: old.map(uri),
                modified: new.map(uri),
                open: None,
            };
            let opening = Opening {
                label: "Changes".into(),
                address: Some("test:changes".into()),
                files: vec![
                    entry(None, Some("notes.txt")),
                    entry(Some("notes.txt"), None),
                    entry(Some("old.txt"), Some("new.txt")),
                ],
                reveal: None,
                git: None,
            };
            app.show_multi_diff(opening, Default::default(), w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.active_multi_diff().is_some_and(|page| !page.busy())
    });
    draw(cx, "");
    let name = "multiDiffEditor.experimental.variant";
    for (value, back) in [
        ("cards", "sideBarSectionHeader.background"),
        ("noCards", "panel.border"),
    ] {
        set(cx, name, json!(value));
        scene(
            cx,
            value,
            &[
                back,
                "multiDiffEditor.background",
                "gitDecoration.addedResourceForeground",
                "gitDecoration.deletedResourceForeground",
                "gitDecoration.modifiedResourceForeground",
                "diffEditor.insertedLineBackground",
            ],
        );
    }
    assert!(missing.is_empty(), "not in the picture: {missing:#?}");
    set(cx, "workbench.colorCustomizations", json!({}));
    println!("Verified colors of the window by their names.");
}
