//! Editors of extensions for files of "another computer". The extension runs
//! over there, on VS Code's own server, and its pages show here.
use super::*;
use crate::{remote, workbench::distant::Reach};
use gpui::AsyncApp;

/// The folder as the window knows it, and the other side.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let path = there.join("files").to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), there)
}

/// A long text as Windows wrote it in Russia: "Это простой текст. " again and
/// again, in Windows 1251.
fn russian() -> Vec<u8> {
    let text = "Это простой текст на русском языке. Он достаточно длинный. ".repeat(6);
    let letter = |c: char| match c as u32 {
        code @ 0..0x80 => code as u8,
        code => (code - 0x0410 + 0xc0) as u8,
    };
    text.chars().map(letter).collect()
}

pub(super) fn launch(cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Trust Workspace");
    let (folder, there) = folder();
    let files = there.join("files");
    fs::create_dir_all(files.join(".vscode")).unwrap();
    for (name, bytes) in [
        ("tasks.checklist", b"- [ ] first\n- [x] second\n".as_slice()),
        ("other.checklist", b"- [x] first\n- [x] second\n"),
        ("data.bytegrid", &[1, 2, 3]),
        ("old.txt", &russian()),
        (
            ".vscode/settings.json",
            br#"{"files.autoGuessEncoding": true, "files.simpleDialog.enable": true}"#,
        ),
    ] {
        fs::write(files.join(name), bytes).unwrap();
    }
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let example = here.join("examples/custom-editors");
    let installed = there.join("server/extensions/code-gpui.custom-editors-1.0.0");
    fs::create_dir_all(&installed).unwrap();
    for file in fs::read_dir(example).unwrap() {
        let file = file.unwrap();
        fs::copy(file.path(), installed.join(file.file_name())).unwrap();
    }
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![here.join("host/test/remote-fixture")],
        disable_extensions: false,
    }
}

/// What a page says about its file: the line under its title and the first
/// field.
const SHOWN: &str = "(() => { const input = document.querySelector('input'); \
    return document.querySelector('p')?.textContent + '|' \
        + (input?.type === 'checkbox' ? input.checked : input?.value); })()";

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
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
    // Wait until a page shows this.
    macro_rules! shows {
        ($find:expr, $wanted:expr) => {{
            let find = $find;
            let mut found = String::new();
            for _ in 0..375 {
                let (tell, told) = async_channel::bounded(1);
                let asks = view.read_with(cx, |app, _| {
                    let tab = find(app).and_then(|ix| app.tabs.get(ix));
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
    let (folder, there) = &folder();
    let files = &there.join("files");
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = folder.join(name);
        update(cx, &|app, w, cx| {
            app.open_file(&path, None, w, cx);
        });
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let active = |app: &Workbench| Some(app.active);
    // The page of a file is in front.
    let front = |name: &'static str| {
        let path = folder.join(name);
        move |app: &Workbench, _: &App| {
            app.tabs
                .get(app.active)
                .is_some_and(|tab| matches!(tab, Tab::Custom(_)) && tab.path() == Some(&*path))
        }
    };
    let binary = |dirty: bool| {
        move |app: &Workbench, _: &App| {
            let page = app.tabs.get(app.active).and_then(Tab::binary);
            page.is_some_and(|page| page.dirty == dirty && page.backed_up == dirty)
        }
    };
    let read = |name: &str| fs::read(files.join(name)).unwrap();
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Here);
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !app.trust.prompting);
    wait_for!(|app: &Workbench, _: &App| app.is_settled()
        && app.is_loaded("code-gpui.custom-editors")
        && app.workspace.position(&folder.join("old.txt")).is_some());

    // A page that shows a text. Its changes are those of the text.
    open(cx, "tasks.checklist");
    wait_for!(front("tasks.checklist"));
    shows!(active, "1 of 2 complete|false");
    view.read_with(cx, |app, _| app.execute("sample.editFirst"));
    shows!(active, "2 of 2 complete · Unsaved|true");
    draw(cx, "remote-editors-text");
    #[cfg(windows)]
    {
        let (tell, told) = async_channel::bounded(1);
        view.read_with(cx, |app, _| {
            let pane = app.tabs[app.active].pane().unwrap();
            let done = move || {
                let _ = tell.try_send(());
            };
            let path = Path::new("target/smoke/remote-editors-text-page.png");
            pane.panel.picture(path, done).unwrap();
        });
        told.recv().await.unwrap();
    }
    assert_eq!(read("tasks.checklist"), b"- [ ] first\n- [x] second\n");
    run(cx, "save");
    shows!(active, "2 of 2 complete|true");
    assert_eq!(read("tasks.checklist"), b"- [x] first\n- [x] second\n");

    // A page that keeps bytes of its own.
    open(cx, "data.bytegrid");
    wait_for!(front("data.bytegrid"));
    let hex = "3 bytes · Edit a byte and press Enter";
    shows!(active, format!("{hex}|01"));
    view.read_with(cx, |app, _| app.execute("sample.editFirst"));
    shows!(active, format!("{hex}|02"));
    wait_for!(binary(true));
    assert_eq!(read("data.bytegrid"), [1, 2, 3]);

    // The unsaved bytes come back with the next start of the extensions.
    let first = view.read_with(cx, |app, _| {
        app.tabs[app.active].binary().unwrap().pane.id.clone()
    });
    update(cx, &|app, w, cx| assert!(app.start_host(w, cx)));
    wait_for!(|app: &Workbench, _: &App| {
        let page = app.tabs.get(app.active).and_then(Tab::binary);
        page.is_some_and(|page| page.pane.id != first && page.dirty && page.backed_up)
    });
    shows!(active, format!("{hex}|02"));
    assert_eq!(read("data.bytegrid"), [1, 2, 3]);
    run(cx, "save");
    wait_for!(binary(false));
    assert_eq!(read("data.bytegrid"), [2, 2, 3]);

    // The file gets another name while its page has changes.
    view.read_with(cx, |app, _| app.execute("sample.editFirst"));
    wait_for!(binary(true));
    update(cx, &|app, w, cx| {
        let path = folder.join("data.bytegrid");
        app.exercise_rename(path, "new.bytegrid", w, cx);
    });
    wait_for!(front("new.bytegrid"));
    wait_for!(binary(true));
    shows!(active, format!("{hex}|03"));
    assert_eq!(read("new.bytegrid"), [2, 2, 3]);
    assert!(!files.join("data.bytegrid").exists());

    // Save As shows the folders over there.
    let ready = |app: &Workbench, _: &App| match &app.picker {
        Some(Picker::Path(dialog)) => dialog.busy.is_none() && !dialog.rows.is_empty(),
        _ => false,
    };
    let write = |cx: &mut AsyncApp, name: &str| {
        let text = remote::label(folder) + "/" + name;
        update(cx, &|app, w, cx| {
            let query = app.query.clone();
            query.update(cx, |query, cx| query.replace_all(text.clone(), w, cx));
        });
    };
    run(cx, "saveAs");
    wait_for!(ready);
    draw(cx, "remote-editors-save");
    write(cx, "copy.bytegrid");
    key(cx, "enter");
    wait_for!(front("copy.bytegrid"));
    wait_for!(binary(false));
    assert_eq!(read("copy.bytegrid"), [3, 2, 3]);
    assert_eq!(read("new.bytegrid"), [2, 2, 3]);

    // Another program changes the file. Then saving would lose that.
    fs::write(files.join("copy.bytegrid"), [0x40, 0x41, 0x42, 0x43]).unwrap();
    view.read_with(cx, |app, _| app.execute("sample.editFirst"));
    wait_for!(binary(true));
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| {
        let mut all = app.notices.list.items().iter();
        all.any(|notice| (notice.text.raw).starts_with("File changed on disk."))
    });
    assert_eq!(read("copy.bytegrid"), [0x40, 0x41, 0x42, 0x43]);
    view.read_with(cx, |app, _| app.binary_action(app.active, "discard", false));
    wait_for!(binary(false));
    shows!(active, "4 bytes · Edit a byte and press Enter|40");

    // The new start has put the text of the first page into the text editor.
    let choose = |cx: &mut AsyncApp, title: &str| {
        let rows = view.read_with(cx, |app, _| {
            let rows = app.choices.iter().map(|row| row.title.clone());
            rows.collect::<Vec<_>>()
        });
        let row = rows.iter().position(|own| own == title);
        let row = row.unwrap_or_else(|| panic!("{title} is not in {rows:?}"));
        update(cx, &|app, w, cx| app.choose(row, w, cx));
    };
    open(cx, "tasks.checklist");
    let text = |name: &'static str| {
        let path = folder.join(name);
        move |app: &Workbench, _: &App| {
            let tab = app.tabs.get(app.active);
            tab.is_some_and(|tab| matches!(tab, Tab::Doc(_)) && tab.path() == Some(&*path))
        }
    };
    wait_for!(text("tasks.checklist"));
    let offers = |title: &'static str| {
        move |app: &Workbench, _: &App| {
            app.picker.is_some() && app.choices.iter().any(|row| row.title == title)
        }
    };
    run(cx, "openWith");
    wait_for!(offers("Checklist"));
    draw(cx, "remote-editors-with");
    choose(cx, "Checklist");
    wait_for!(front("tasks.checklist"));
    shows!(active, "2 of 2 complete|true");
    run(cx, "openWith");
    wait_for!(offers("Text Editor"));
    choose(cx, "Text Editor");
    wait_for!(text("tasks.checklist"));
    run(cx, "openWith");
    wait_for!(offers("Checklist"));
    choose(cx, "Checklist");
    wait_for!(front("tasks.checklist"));

    // Two files beside each other in this editor.
    fs::write(files.join("tasks.checklist"), "- [ ] first\n- [x] second\n").unwrap();
    shows!(active, "1 of 2 complete|false");
    let sides = ["other.checklist", "tasks.checklist"].map(|name| folder.join(name));
    update(cx, &|app, w, cx| {
        let rules = json!({"*.checklist": "sample.checklist"});
        (app.write_preference(false, "workbench.diffEditorAssociations", rules, cx)).unwrap();
        app.apply_settings(cx);
        let [old, new] = sides.clone();
        app.compare_files(old, new, w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| {
        matches!(app.front_tab(), Some(Tab::Images(pair)) if pair.pages.is_some())
    });
    let side = |at: usize| {
        move |app: &Workbench| match app.front_tab() {
            Some(Tab::Images(_)) => app.pages_in(app.front_index())[at],
            _ => None,
        }
    };
    shows!(side(0), "2 of 2 complete|true");
    shows!(side(1), "1 of 2 complete|false");
    draw(cx, "remote-editors-compared");
    run(cx, "close");

    // The letters of a file tell its encoding.
    open(cx, "old.txt");
    wait_for!(text("old.txt"));
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs[app.active].doc().unwrap();
        doc.text.starts_with("Это простой текст") && !doc.dirty()
    });

    // A new text goes to the other computer too, also when its tab closes.
    let start = |cx: &mut AsyncApp, text: &'static str| {
        run(cx, "new");
        update(cx, &|app, w, cx| {
            let editor = app.tabs[app.active].editor().unwrap().clone();
            editor.update(cx, |state, cx| state.replace_all(text, w, cx));
        });
    };
    start(cx, "- [ ] mine\n");
    run(cx, "saveAs");
    wait_for!(ready);
    write(cx, "mine.checklist");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.picker.is_none() && files.join("mine.checklist").exists()
    });
    // Its lines end as usual on the other computer, which is this one here.
    let end = if cfg!(windows) { "\r\n" } else { "\n" };
    let text = |text: &str| format!("{text}{end}").into_bytes();
    assert_eq!(read("mine.checklist"), text("- [ ] mine"));
    start(cx, "last words\n");
    let tabs = view.read_with(cx, |app, _| app.tabs.len());
    let question = "Do you want to save the changes you made to last words?";
    cx.update(|cx| answers::expect(cx, question, "Save"));
    run(cx, "close");
    wait_for!(ready);
    write(cx, "last.txt");
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| {
        app.picker.is_none() && answers::done(cx) && app.tabs.len() == tabs - 1
    });
    assert_eq!(read("last.txt"), text("last words"));

    // Explorer opens a file beside the others, or with a chosen editor.
    let groups = view.read_with(cx, |app, _| app.groups.len());
    let in_explorer = |cx: &mut AsyncApp, id: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let path = folder.join("old.txt");
                app.file_command(id, Some(path), w, cx);
            })
            .unwrap();
    };
    in_explorer(cx, file_commands::OPEN_WITH);
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.dismiss(w, cx))
        .unwrap();
    in_explorer(cx, file_commands::TO_SIDE);
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        app.groups.len() == groups + 1 && doc.is_some_and(|doc| doc.title == "old.txt")
    });
    println!(
        "Verified editors of extensions for files of another computer: texts and bytes, unsaved changes after a restart, new names, Save As, comparisons and guessed encodings."
    );
}
