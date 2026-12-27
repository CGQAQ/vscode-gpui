//! Notebooks are files like others: in the title of the window, the names of
//! tabs, commands about the active file, variables, new terminals, menus of
//! extensions and Git. Extensions add buttons above pictures too.
use super::*;
use gpui::AsyncApp;
use source_control::git_fixture::run as git;

const TITLE: &str = "${activeEditorMedium}|${activeFolderShort}|${folderName}|${activeEditorLong}";

fn base(root: &Path) -> PathBuf {
    root.with_file_name("notebook-paths")
}

/// Two folders. The second one is a repository with a notebook that changed
/// after the last commit, and one that did not.
pub(super) fn launch(root: &Path) -> Launch {
    let folders = ["first", "second"].map(|name| base(root).join(name));
    let [_, second] = &folders;
    for name in ["notes", "later"] {
        fs::create_dir_all(second.join(name)).unwrap();
        fs::write(second.join(name).join("plan.cards"), "one\ntwo\n").unwrap();
    }
    fs::create_dir_all(&folders[0]).unwrap();
    fs::write(folders[0].join("a.txt"), "text\n").unwrap();
    let picture = image::RgbaImage::from_pixel(32, 32, image::Rgba([0x2a, 0xa1, 0x98, 0xff]));
    picture.save(folders[0].join("photo.png")).unwrap();
    git(second, &["init", "--template=", "-b", "main"]);
    git(second, &["add", "--all"]);
    git(second, &["commit", "-m", "base"]);
    fs::write(second.join("notes/plan.cards"), "one\nchanged\n").unwrap();
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(folders.to_vec()).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("host/test/notebook-paths-fixture")],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..250 {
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
    let base = workspace::canonicalize(base(root)).unwrap();
    let second = base.join("second");
    let [changed, other] = ["notes", "later"].map(|name| second.join(name).join("plan.cards"));
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
        };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        update(cx, &|app, _, cx| {
            app.write_preference(false, name, value.clone(), cx)
                .unwrap();
            app.apply_settings(cx);
        });
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let open = |cx: &mut AsyncApp, path: &Path| {
        update(cx, &|app, w, cx| _ = app.open_file(path, None, w, cx));
    };
    let notebooks = |app: &Workbench| {
        let tabs = app.tabs.iter();
        tabs.filter(|tab| matches!(tab, Tab::Notebook(_))).count()
    };
    let told = |app: &Workbench, what: &str| {
        let mut shown = app.notices.list.items().iter();
        shown.any(|notice| notice.text.shown.contains(what))
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("test.notebook-paths"));
    for path in [&other, &changed] {
        open(cx, path);
    }
    wait_for!(|app: &Workbench, _: &App| notebooks(app) == 2);

    // The title and the tabs name the folder.
    set(cx, "window.title", json!(TITLE));
    set(cx, "workbench.editor.labelFormat", json!("short"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let path = |parts: &[&str]| parts.join(std::path::MAIN_SEPARATOR_STR);
            let near = path(&["second", "notes", "plan.cards"]);
            let full = workspace::full_label(&changed);
            let title = app.window_title(app.active, w, cx);
            let title = title.replace(" • ", std::path::MAIN_SEPARATOR_STR);
            assert_eq!(title, format!("{near}|notes|second|{full}"));
        })
        .unwrap();
    draw(cx, "notebook-paths");
    let pattern = json!({"**/later/*.cards": "${dirname}: ${filename}"});
    set(cx, "workbench.editor.customLabels.patterns", pattern);
    view.read_with(cx, |app, _| {
        let names = app.groups.indices(0).iter().map(|ix| app.tab_name(*ix));
        assert_eq!(names.collect::<Vec<_>>(), ["later: plan", "plan.cards"]);
    });

    // Commands about the file of the active editor.
    let file = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.file_command(id, None, w, cx));
    };
    file(cx, file_commands::COPY_ACTIVE);
    assert_eq!(
        cx.update(|cx| clipboard::get(cx).and_then(|item| item.text())),
        Some(workspace::full_label(&changed))
    );
    file(cx, file_commands::REVEAL_ACTIVE);
    wait_for!(|app: &Workbench, _: &App| app.explorer.shown.last().is_some());
    view.read_with(cx, |app, _| {
        assert_eq!(app.explorer.shown.last(), Some(&changed));
        assert!((0..2).all(|ix| app.can_compare(app.groups.indices(0)[ix])));
    });

    // New terminals start in its folder, and variables mean it.
    set(cx, "terminal.integrated.cwd", json!("${fileDirname}"));
    view.read_with(cx, |app, cx| {
        let starts = app.shell_starts(cx);
        assert_eq!(starts[0], (1, changed.parent().unwrap().to_owned()));
        assert_eq!(app.text_place(cx).file.as_ref(), Some(&changed));
    });

    // Extensions have a button and an entry in the menu of its title.
    wait_for!(|app: &Workbench, cx: &App| app.editor_title_actions(700., 0, cx).len() == 1);
    draw(cx, "notebook-paths-button");
    update(cx, &|app, w, cx| {
        let button = app.editor_title_actions(700., 0, cx).into_iter().next();
        let button = button.unwrap();
        assert_eq!((&*button.title, button.enabled), ("Show Cards", true));
        let command = button.command.pick(Default::default()).cloned();
        app.run_editor_title(&command.unwrap(), w, cx);
    });
    let shown = r#"["show","plan.cards",{"groupId":1}]"#;
    wait_for!(|app: &Workbench, _: &App| told(app, shown));

    // A picture has buttons as well, and they are gone with it.
    let photo = base.join("first/photo.png");
    update(cx, &|app, w, cx| {
        assert!(app.open_file(&photo, None, w, cx))
    });
    wait_for!(|app: &Workbench, cx: &App| {
        let buttons = app.editor_title_actions(700., 0, cx);
        buttons.len() == 1 && &*buttons[0].title == "About This Picture"
    });
    draw(cx, "notebook-paths-picture");
    update(cx, &|app, w, cx| {
        let button = app.editor_title_actions(700., 0, cx).into_iter().next();
        let command = button.unwrap().command.pick(Default::default()).cloned();
        app.run_editor_title(&command.unwrap(), w, cx);
    });
    let shown = r#"["picture","photo.png",{"groupId":1}]"#;
    wait_for!(|app: &Workbench, _: &App| told(app, shown));
    run(cx, "close");
    wait_for!(|app: &Workbench, cx: &App| {
        let buttons = app.editor_title_actions(700., 0, cx);
        buttons.len() == 1 && &*buttons[0].title == "Show Cards"
    });

    // Only the notebook without changes in Git closes.
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 1);
    run(cx, "git.closeAllUnmodifiedEditors");
    wait_for!(|app: &Workbench, _: &App| notebooks(app) == 1);
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs[app.active].file(), Some(changed.as_path()));
    });
    println!(
        "Verified notebooks as files: in titles and names of tabs, commands for the active file, new terminals and variables, entries of extensions, and tabs that Git closes."
    );
}
