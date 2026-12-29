//! Several windows, without the native dialogs. The registry is dropped and
//! read again from disk to stand for a new process.
mod profiles;
mod terminals;

use super::*;
use crate::workbench::smoke::answers::{self, done as asked};
use crate::workbench::view_locations::Side;
use futures_util::FutureExt as _;
use gpui::AsyncApp;
use std::fs;

mod arrivals;
pub(in crate::workbench) mod command_line;
mod commands;
mod computer_code;
mod computer_files;
mod computer_folders;
mod computer_shells;
mod computer_workspace;
mod computers;
mod copied;
mod development;
mod everywhere;
mod extension_sets;
mod files;
mod layouts;
mod links;
mod missing_extensions;
mod mixed_folders;
mod notebooks;
mod options;
mod profile_files;
mod scenarios;
mod starting;
mod transfer;
mod virtual_files;
mod virtual_folders;
mod virtual_history;
mod virtual_search;
mod virtual_tools;

const EXIT: &str = "Are you sure you want to exit?";
const LEAVE: &str = "Leave this window's editors and discard unsaved changes?";
const KEEP: &str = "Keep unsaved changes for the next session?";

type Item = (AnyWindowHandle, Entity<Workbench>);

/// The window used last comes last.
fn items(cx: &App) -> Vec<Item> {
    cx.global::<Windows>()
        .open
        .iter()
        .filter_map(|open| Some((open.handle, open.view.upgrade()?)))
        .collect()
}

async fn settled(cx: &mut AsyncApp, what: &str, ready: impl Fn(&App) -> bool) {
    for _ in 0..400 {
        if cx.update(|cx| ready(cx)) {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
    }
    let found = cx.update(|cx| {
        items(cx)
            .iter()
            .map(|item| {
                let app = item.1.read(cx);
                let toast = app.toast.clone();
                (app.window_name(), texts(app), app.session.is_some(), toast)
            })
            .collect::<Vec<_>>()
    });
    panic!("Timed out: {what}. Windows: {found:?}");
}

async fn count(cx: &mut AsyncApp, expected: usize, what: &str) -> Vec<Item> {
    settled(cx, what, |cx| items(cx).len() == expected).await;
    for item in cx.update(|cx| items(cx)) {
        draw(cx, &item, "");
    }
    cx.update(|cx| items(cx))
}

fn draw(cx: &mut AsyncApp, item: &Item, name: &str) {
    item.0
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            if !name.is_empty() {
                w.render_to_image()
                    .unwrap()
                    .save(format!("target/smoke/{name}.png"))
                    .unwrap();
            }
        })
        .unwrap();
}

fn with<R>(
    cx: &mut AsyncApp,
    item: &Item,
    change: impl FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>) -> R,
) -> R {
    item.0
        .update(cx, |_, w, cx| {
            item.1.update(cx, |app, cx| change(app, w, cx))
        })
        .unwrap()
}

fn command(cx: &mut AsyncApp, item: &Item, id: &'static str) {
    with(cx, item, |app, w, cx| app.command(&Cmd(id), w, cx));
}

fn expect(cx: &mut AsyncApp, list: &[(&str, &str)]) {
    cx.update(|cx| {
        assert!(answers::done(cx));
        for (question, button) in list {
            answers::expect(cx, question, button);
        }
    });
}

fn write_text(cx: &mut AsyncApp, item: &Item, text: &'static str) {
    with(cx, item, |app, w, cx| {
        let editor = app.tabs[app.active].editor().unwrap().clone();
        editor.update(cx, |editor, cx| editor.replace_all(text, w, cx));
        app.changed(app.active, w, cx);
        assert!(app.tabs[app.active].dirty());
    });
}

fn texts(app: &Workbench) -> Vec<String> {
    app.tabs
        .iter()
        .filter_map(Tab::doc)
        .map(|doc| doc.text.to_string())
        .collect()
}

/// End this process, as far as the list can tell, and start another one.
async fn restart(cx: &mut AsyncApp, bare: bool, launch: Launch) {
    settled(cx, "the last window", |cx| {
        cx.global::<Windows>().open.is_empty() && cx.global::<Windows>().store.is_none()
    })
    .await;
    cx.update(|cx| {
        cx.remove_global::<Windows>();
        start(launch, Default::default(), bare, None, cx);
    });
}

fn plain() -> Launch {
    Launch::empty(true)
}

fn configure(cx: &mut AsyncApp, settings: Value) {
    let path = cx.update(|cx| recent::profile(cx).unwrap().join("settings.json"));
    fs::write(path, settings.to_string()).unwrap();
}

pub(in crate::workbench) fn run(project: tempfile::TempDir, cx: &mut App) {
    assert!(
        std::env::var_os("CODE_GPUI_DATA_DIR").is_some(),
        "This check needs a profile of its own"
    );
    cx.set_global(recent::SmokeProfile(settings::profile().unwrap()));
    answers::install(cx);
    // The process must outlive its last window.
    let options = WindowOptions {
        show: false,
        focus: false,
        ..Default::default()
    };
    let keeper = cx.open_window(options, |_, cx| cx.new(|_| Blank));
    cx.spawn(async move |cx| {
        keeper.await.unwrap();
        let run = async {
            if std::env::var_os("CODE_GPUI_PROFILES_PROBE").is_some() {
                profiles::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_PROFILE_EXTENSIONS_PROBE").is_some() {
                extension_sets::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_EXTENSION_EVERYWHERE_PROBE").is_some() {
                everywhere::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_EXTENSION_CLI_PROBE").is_some() {
                command_line::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_START_OPTIONS_PROBE").is_some() {
                starting::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_DEVELOPMENT_WINDOW_PROBE").is_some() {
                development::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_MISSING_EXTENSIONS_PROBE").is_some() {
                missing_extensions::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_APP_LINKS_PROBE").is_some() {
                links::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_SCENARIOS_PROBE").is_some() {
                scenarios::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_PROFILE_TRANSFER_PROBE").is_some() {
                transfer::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_REMOTE_WINDOWS_PROBE").is_some() {
                computers::exercise(cx).await;
            } else if std::env::var_os("CODE_GPUI_REMOTE_FOLDERS_PROBE").is_some() {
                computer_folders::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_REMOTE_WORKSPACE_PROBE").is_some() {
                computer_workspace::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_REMOTE_CODE_PROBE").is_some() {
                computer_code::exercise(cx).await;
            } else if std::env::var_os("CODE_GPUI_REMOTE_CHANGES_PROBE").is_some() {
                computer_files::exercise(cx).await;
            } else if std::env::var_os("CODE_GPUI_VIRTUAL_FOLDERS_PROBE").is_some() {
                virtual_folders::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_MIXED_FOLDERS_PROBE").is_some() {
                mixed_folders::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_VIRTUAL_FILES_PROBE").is_some() {
                virtual_files::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_VIRTUAL_HISTORY_PROBE").is_some() {
                virtual_history::exercise(cx).await;
            } else if std::env::var_os("CODE_GPUI_VIRTUAL_TOOLS_PROBE").is_some() {
                virtual_tools::exercise(cx).await;
            } else if std::env::var_os("CODE_GPUI_VIRTUAL_SEARCH_PROBE").is_some() {
                virtual_search::exercise(cx).await;
            } else if std::env::var_os("CODE_GPUI_REMOTE_SESSIONS_PROBE").is_some() {
                computer_shells::exercise(cx).await;
            } else if std::env::var_os("CODE_GPUI_WINDOW_ON_TOP_PROBE").is_some() {
                options::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_FILES_PROBE").is_some() {
                files::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_ARRIVALS_PROBE").is_some() {
                arrivals::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_SMALL_COMMANDS_PROBE").is_some() {
                commands::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_PROFILE_FILES_PROBE").is_some() {
                profile_files::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_NAMED_LAYOUTS_PROBE").is_some() {
                layouts::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_COPIED_FILES_PROBE").is_some() {
                copied::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_NOTEBOOK_DRAFTS_PROBE").is_some() {
                notebooks::exercise(project.path(), cx).await;
            } else if std::env::var_os("CODE_GPUI_TERMINAL_SESSIONS_PROBE").is_some() {
                terminals::exercise(project.path(), cx).await;
            } else {
                exercise(project.path(), cx).await;
            }
        };
        if std::panic::AssertUnwindSafe(run)
            .catch_unwind()
            .await
            .is_err()
        {
            smoke::FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
            #[cfg(target_os = "macos")]
            std::process::exit(1);
        }
        cx.update(super::end);
        drop(project);
    })
    .detach();
}

async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let folder = base.join("project");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("a.txt");
    fs::write(&file, "one\n").unwrap();
    let open_folder = |cx: &mut AsyncApp, item: &Item, place: Place| {
        let project = workspace::Project::open(vec![folder.clone()]);
        with(cx, item, |app, w, cx| {
            app.open_project(project, place, w, cx)
        });
    };

    // A first start without arguments shows one window without a folder.
    cx.update(|cx| start(plain(), Default::default(), true, None, cx));
    let mut first = count(cx, 1, "the first window").await.remove(0);
    with(cx, &first, |app, _, _| {
        assert!(app.workspace.project.is_empty() && app.workspace.rows().is_empty());
        assert!(app.trust.trusted && app.toast.is_none());
        assert_eq!(app.window_name(), "Empty Window");
    });
    command(cx, &first, "new");
    write_text(cx, &first, "loose text");
    draw(cx, &first, "windows-empty");

    // Leaving unsaved text behind needs an answer.
    expect(cx, &[(LEAVE, "Cancel")]);
    open_folder(cx, &first, Place::Same);
    settled(cx, "the first question", asked).await;
    first = count(cx, 1, "the window after Cancel").await.remove(0);
    first.1.read_with(cx, |app, _| {
        assert!(app.workspace.project.is_empty());
        assert_eq!(texts(app), ["loose text"]);
    });

    // A new window does not hide the one below it.
    command(cx, &first, NEW);
    let second = count(cx, 2, "a second window")
        .await
        .into_iter()
        .find(|item| item.0 != first.0)
        .unwrap();
    cx.update(|cx| {
        let open = &cx.global::<Windows>().open;
        let frame = |ix: usize| open[ix].saved.placement.clone().unwrap();
        assert!(!frame(0).covers(&frame(1)));
    });

    // Opening a folder replaces the workbench and releases the old one.
    let old = second.1.downgrade();
    let handle = second.0;
    open_folder(cx, &second, Place::Same);
    drop(second);
    settled(cx, "the old workbench", |_| old.upgrade().is_none()).await;
    let find = |cx: &mut AsyncApp| {
        cx.update(|cx| items(cx))
            .into_iter()
            .find(|item| item.0 == handle)
            .unwrap()
    };
    count(cx, 2, "the folder in place").await;
    let second = find(cx);
    with(cx, &second, |app, w, cx| {
        assert_eq!(app.workspace.root, folder);
        // The checks have a real folder here, which asks about trust later.
        app.open_file(&file, None, w, cx);
    });
    settled(cx, "the file", |cx| texts(second.1.read(cx)) == ["one\n"]).await;
    write_text(cx, &second, "one and a half\n");

    // Another request for that folder goes to its window.
    open_folder(cx, &first, Place::Usual);
    open_folder(cx, &first, Place::New);
    settled(cx, "no third window", |cx| cx.windows().len() == 3).await;
    count(cx, 2, "the same two windows").await;

    // A part that moves in one window moves in the other one, too.
    let reset = view_locations::RESET;
    for (window, side) in [(&first, Side::Secondary), (&second, Side::Panel)] {
        with(cx, window, |app, w, cx| match side {
            Side::Panel => app.command(&Cmd(reset), w, cx),
            _ => app.move_container("terminal", side, w, cx),
        });
        settled(cx, "the terminal in both windows", |cx| {
            let mut windows = items(cx).into_iter();
            windows.all(|item| item.1.read(cx).view_locations.container_side("terminal") == side)
        })
        .await;
    }

    // Reload keeps unsaved text without a question.
    let old = second.1.downgrade();
    command(cx, &second, RELOAD);
    drop(second);
    settled(cx, "the reload", |_| old.upgrade().is_none()).await;
    count(cx, 2, "the reloaded window").await;
    let second = find(cx);
    settled(cx, "the unsaved text", |cx| {
        texts(second.1.read(cx)) == ["one and a half\n"]
    })
    .await;
    second.1.read_with(cx, |app, _| {
        assert!(app.tabs[0].dirty() && app.workspace.root == folder);
    });

    // Switch Window lists both and marks this one.
    command(cx, &second, SWITCH);
    with(cx, &second, |app, w, cx| {
        let Some(Picker::Windows(items)) = &app.picker else {
            panic!("The window list did not open")
        };
        assert_eq!(items.len(), 2);
        assert!(items.iter().any(|item| item.current));
        let names: Vec<_> = items
            .iter()
            .map(|item| app.window_choice(item, cx))
            .collect();
        assert!(names.contains(&"a.txt - project".to_owned()), "{names:?}");
        app.dismiss(w, cx);
    });

    // Cancel keeps every window. Exit closes them all and keeps their text.
    second
        .0
        .update(cx, |_, w, _| w.resize(size(px(900.), px(640.))))
        .unwrap();
    settled(cx, "the new size", |cx| {
        cx.global::<Windows>().open.iter().any(|open| {
            open.handle == handle
                && open
                    .saved
                    .placement
                    .as_ref()
                    .is_some_and(|place| (place.frame[2] - 900.).abs() < 40.)
        })
    })
    .await;
    let size_of = |cx: &mut AsyncApp, item: &Item| {
        cx.update(|cx| {
            let windows = cx.global::<Windows>();
            let open = windows.open.iter().find(|open| open.handle == item.0);
            open.unwrap().saved.placement.clone().unwrap().frame[2..].to_vec()
        })
    };
    let resized = size_of(cx, &second);
    configure(cx, json!({"window.confirmBeforeClose": "always"}));
    expect(cx, &[(EXIT, "Cancel")]);
    command(cx, &second, QUIT);
    settled(cx, "the exit question", asked).await;
    count(cx, 2, "the windows after Cancel").await;
    expect(cx, &[(EXIT, "Exit")]);
    command(cx, &second, QUIT);
    drop((first, second));

    // The next start brings both back, with their text and size.
    restart(cx, true, plain()).await;
    configure(cx, json!({}));
    let list = count(cx, 2, "the restored windows").await;
    let at = |cx: &mut AsyncApp, list: &[Item], empty: bool| {
        list.iter()
            .find(|item| {
                item.1
                    .read_with(cx, |app, _| app.workspace.project.is_empty() == empty)
            })
            .unwrap()
            .clone()
    };
    let first = at(cx, &list, true);
    let second = at(cx, &list, false);
    settled(cx, "the restored text", |cx| {
        texts(first.1.read(cx)) == ["loose text"]
            && texts(second.1.read(cx)) == ["one and a half\n"]
    })
    .await;
    assert_eq!(size_of(cx, &second), resized);
    draw(cx, &second, "windows-restored");
    drop(list);

    // Close Folder can keep the text for the next time.
    let handle = second.0;
    expect(cx, &[(KEEP, "Keep and Continue")]);
    command(cx, &second, CLOSE_FOLDER);
    drop(second);
    settled(cx, "the closed folder", |cx| {
        asked(cx)
            && items(cx)
                .iter()
                .all(|item| item.1.read(cx).workspace.project.is_empty())
    })
    .await;
    count(cx, 2, "the window without its folder").await;
    let second = cx
        .update(|cx| items(cx))
        .into_iter()
        .find(|item| item.0 == handle)
        .unwrap();
    assert!(second.1.read_with(cx, |app, _| app.tabs.is_empty()));
    open_folder(cx, &second, Place::Same);
    drop(second);
    settled(cx, "the reopened folder", |cx| {
        items(cx)
            .iter()
            .any(|item| texts(item.1.read(cx)) == ["one and a half\n"])
    })
    .await;

    // Close Other Windows leaves this one, and forgets text on request.
    let second = at(cx, &cx.update(|cx| items(cx)), false);
    expect(cx, &[(KEEP, "Discard Changes")]);
    command(cx, &first, CLOSE_OTHERS);
    drop(second);
    settled(cx, "the other window", |cx| {
        asked(cx) && items(cx).len() == 1
    })
    .await;
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n");

    // A window without a folder closes with its last editor.
    configure(cx, json!({"window.closeWhenEmpty": true}));
    with(cx, &first, |app, w, cx| {
        let editor = app.tabs[0].editor().unwrap().clone();
        editor.update(cx, |editor, cx| editor.replace_all("", w, cx));
        app.changed(0, w, cx);
        app.remove(0, w, cx);
    });
    drop(first);
    configure(cx, json!({"window.restoreWindows": "none"}));

    // A folder on the command line opens alone.
    restart(
        cx,
        false,
        Launch {
            project: workspace::Project::open(vec![folder.clone()]).unwrap(),
            ..plain()
        },
    )
    .await;
    let only = count(cx, 1, "the window for a folder").await.remove(0);
    only.1.read_with(cx, |app, _| {
        assert_eq!(app.workspace.root, folder);
        assert!(app.tabs.iter().all(|tab| !tab.dirty()));
    });
    command(cx, &only, QUIT);
    drop(only);
    restart(cx, true, plain()).await;
    let only = count(cx, 1, "a window without a folder").await.remove(0);
    only.1
        .read_with(cx, |app, _| assert!(app.workspace.project.is_empty()));
    for (id, picture) in [
        ("explorer", "windows-blank"),
        ("search", "windows-search"),
        ("scm", "windows-git"),
    ] {
        command(cx, &only, id);
        draw(cx, &only, picture);
    }
    command(cx, &only, QUIT);
    drop(only);

    // Extensions and terminals work without a folder. An extension opens one
    // in the same window, which starts its extensions again.
    let extension = base.join("extension");
    fs::create_dir_all(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        json!({"name":"loose", "publisher":"local", "version":"1.0.0", "main":"./index.cjs",
            "engines":{"vscode":"^1.90.0"}, "activationEvents":["*"],
            "contributes":{"commands":[{"command":"loose.open", "title":"Open"}]}})
        .to_string(),
    )
    .unwrap();
    fs::write(
        extension.join("index.cjs"),
        "const v = require('vscode');
        exports.activate = () => {
            const folders = v.workspace.workspaceFolders?.map(folder => folder.name) ?? 'none';
            v.window.setStatusBarMessage('Folders: ' + folders);
            v.commands.registerCommand('loose.open', path =>
                v.commands.executeCommand('vscode.openFolder', v.Uri.file(path), { forceReuseWindow: true }));
        };",
    )
    .unwrap();
    restart(
        cx,
        true,
        Launch {
            extensions: vec![extension],
            ..Launch::empty(false)
        },
    )
    .await;
    let only = count(cx, 1, "the window with an extension").await.remove(0);
    let status = |cx: &App, text: &str| {
        items(cx).iter().any(|item| {
            item.1
                .read(cx)
                .status
                .iter()
                .any(|item| item.entry.text == text)
        })
    };
    settled(cx, "the extension", |cx| status(cx, "Folders: none")).await;
    with(cx, &only, |app, w, cx| {
        app.new_shell(w, cx);
        assert!(app.active_terminal().is_some(), "{:?}", app.toast);
    });
    draw(cx, &only, "windows-terminal");
    let old = only.1.downgrade();
    with(cx, &only, |app, _, _| {
        app.send(json!({"type":"command", "id":"loose.open", "args":[folder]}))
    });
    drop(only);
    settled(cx, "the released window", |_| old.upgrade().is_none()).await;
    settled(cx, "the folder of the extension", |cx| {
        status(cx, "Folders: project")
    })
    .await;
    let only = count(cx, 1, "the window with a folder").await.remove(0);
    command(cx, &only, QUIT);
    drop(only);
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    expect(cx, &[]);
    println!(
        "Verified windows without a folder, opening and closing folders in place, reload, exit with a question, and restored windows with their text and size."
    );
}
