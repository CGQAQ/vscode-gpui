//! Discussions of an extension in all editors that somebody can see, with
//! pictures, and its icons in Source Control.
use super::*;
use gpui::AsyncApp;
use host::{TreeIcon, review_comments::Thread};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("faces");
    fs::create_dir(&base).unwrap();
    for name in ["a.txt", "b.txt"] {
        fs::write(base.join(name), "one\ntwo\nthree\nfour\n").unwrap();
    }
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("a.txt").into()],
        extensions: vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/faces-fixture")],
    }
}

fn editor(app: &Workbench, name: &str) -> Entity<EditorState> {
    let is_it = |tab: &&Tab| tab.path().is_some_and(|path| path.ends_with(name));
    let tab = app.tabs.iter().find(is_it).unwrap();
    tab.editor().unwrap().clone()
}

fn thread<'a>(app: &'a Workbench, name: &str) -> &'a Thread {
    let mut threads = app.comments.data.threads.iter();
    threads
        .find(|t| !t.draft && t.text().ends_with(name))
        .unwrap()
}

/// Whether the discussion of a file is between the lines of an editor.
fn is_open(app: &Workbench, editor: &Entity<EditorState>, cx: &App) -> bool {
    app.comment_blocks(editor, cx)
        .iter()
        .any(|(line, _)| *line == 1)
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = view.read_with(cx, |app, _| app.workspace.root.join(name));
        view.downgrade()
            .update_in(cx, |app, w, cx| assert!(app.open_file(&path, None, w, cx)))
            .unwrap();
        draw(cx, "");
    };
    // The button beside a line.
    let gutter = |cx: &mut AsyncApp, editor: &Entity<EditorState>, line: usize| {
        draw(cx, "");
        let (x, y) = editor.read_with(cx, |state, _| {
            let row = state.row_bounds(line).unwrap();
            let left = state.input_bounds().left() - px(9.);
            (left, row.top() + state.line_height().unwrap() / 2.)
        });
        click(cx, f32::from(x), f32::from(y));
        draw(cx, "");
    };
    command(cx, "workbench.action.newGroupRight");
    open(cx, "b.txt");
    let [a, b] = view.read_with(cx, |app, _| {
        ["a.txt", "b.txt"].map(|name| editor(app, name))
    });

    // Both files have their discussion and the buttons to start another one.
    let rows = |app: &Workbench, editor: &Entity<EditorState>, cx: &App| {
        let (ranges, threads) = app.review_gutter_rows(editor, cx)?;
        Some((ranges.first()?.clone(), threads))
    };
    let whole = Some((0..=4, vec![1]));
    wait_until!(view, cx, |app: &Workbench, cx: &App| {
        app.comments.data.threads.len() == 2
            && rows(app, &a, cx) == whole
            && rows(app, &b, cx) == whole
            && app.comments.pictures.len() == 1
    });
    draw(cx, "");
    draw(cx, "faces-two-editors");
    command(cx, "workbench.action.closePanel");
    view.read_with(cx, |app, cx| {
        assert!(is_open(app, &a, cx) && is_open(app, &b, cx));
        assert_eq!(app.tabs[app.active].editor(), Some(&b));
    });
    let found = screen_reader_probe::read(view, cx, &draw).await;
    found.find("Button", "Agree 2");
    found.find("Button", "Pick Reactions...");

    // A button in the other editor goes there.
    gutter(cx, &a, 1);
    wait_until!(view, cx, |app: &Workbench, cx: &App| {
        !thread(app, "a.txt").expanded && !is_open(app, &a, cx) && is_open(app, &b, cx)
    });
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs[app.active].editor(), Some(&a));
    });
    gutter(cx, &b, 2);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let mut threads = app.comments.data.threads.iter();
        let draft = threads.find(|t| t.draft);
        draft.is_some_and(|t| t.text().ends_with("b.txt") && t.range == Some([2, 0, 2, 5]))
    });
    draw(cx, "faces-draft");
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs[app.active].editor(), Some(&b));
    });

    // Reactions that nobody chose come with a button.
    let (key, note) = view.read_with(cx, |app, _| {
        let thread = thread(app, "b.txt");
        (thread.key(), thread.comments[0].id)
    });
    let act = |cx: &mut AsyncApp, action: comment_threads::Action| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let revision = app.comments.thread(key).unwrap().revision;
                app.review_action(key, revision, Some(note), action, w, cx);
            })
            .unwrap();
    };
    act(cx, comment_threads::Action::Reactions);
    draw(cx, "faces-reactions");
    let found = screen_reader_probe::read(view, cx, &draw).await;
    found.find("Button", "Laugh");
    act(cx, comment_threads::Action::Reaction(1));
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let laugh = &app.comments.thread(key).unwrap().comments[0].reactions[1];
        laugh.active && laugh.count == 1 && app.comments.picking.is_none()
    });

    // A file in two editors has its discussion in the last one of them. The
    // button in the other one brings it there.
    command(cx, "split");
    let ours = |app: &Workbench| {
        let tabs = app
            .tabs
            .iter()
            .filter(|tab| tab.path().is_some_and(|path| path.ends_with("b.txt")));
        tabs.filter_map(Tab::editor).cloned().collect::<Vec<_>>()
    };
    let last = |app: &Workbench, cx: &App| -> Vec<bool> {
        let active = app.tabs[app.active].editor();
        let is_right =
            |editor: &Entity<EditorState>| (active == Some(editor)) == is_open(app, editor, cx);
        ours(app).iter().map(is_right).collect()
    };
    draw(cx, "faces-split");
    let first = view.read_with(cx, |app, cx| {
        assert_eq!(last(app, cx), [true, true]);
        app.groups.focused()
    });
    let other = view.read_with(cx, |app, _| {
        let active = app.tabs[app.active].editor();
        ours(app)
            .into_iter()
            .find(|editor| active != Some(editor))
            .unwrap()
    });
    gutter(cx, &other, 1);
    view.read_with(cx, |app, cx| {
        assert_ne!(app.groups.focused(), first);
        assert_eq!(last(app, cx), [true, true]);
        assert!(thread(app, "b.txt").expanded);
    });

    // Windows over the text, with a sign for a missing face.
    view.update(cx, |app, cx| {
        let style = json!("floating");
        app.write_preference(false, "comments.thread.experimental.style", style, cx)
            .unwrap();
    });
    command(cx, "workbench.action.joinTwoGroups");
    command(cx, "workbench.action.joinTwoGroups");
    draw(cx, "");
    draw(cx, "faces-windows");

    // Icons of an extension at the end of its rows, for the kind of theme.
    view.update(cx, |app, cx| {
        let id = *app.scm.entries.keys().next().unwrap();
        app.select_provider(Some(id), cx);
    });
    command(cx, "scm");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.changes.rows.len()
        >= 5);
    view.read_with(cx, |app, _| {
        let entry = &app.scm.entries[&app.scm.active.unwrap()];
        let rows = entry.model.groups[0].resources.iter();
        let looks: Vec<_> = rows
            .map(|row| {
                row.icons.as_ref().map(|icons| {
                    icons.each_ref().map(|icon| match icon {
                        Some(TreeIcon::Glyph { id, .. }) => id.clone(),
                        Some(TreeIcon::Picture([path, _])) => name(path),
                        _ => String::new(),
                    })
                })
            })
            .collect();
        let both = |light: &str, dark: &str| Some([light, dark].map(str::to_owned));
        let expected = [
            both("pass", "pass"),
            both("dot.svg", "warning"),
            both("dot.svg", "dot.svg"),
            None,
            both("", ""),
        ];
        assert_eq!(looks, expected);
    });
    // The pictures have to be loaded.
    let loaded = async |cx: &mut AsyncApp| {
        for _ in 0..8 {
            draw(cx, "");
            let pause = Duration::from_millis(40);
            cx.background_executor().timer(pause).await;
        }
    };
    loaded(cx).await;
    draw(cx, "faces-icons-dark");
    view.update(cx, |app, cx| {
        app.write_preference(
            false,
            "workbench.colorTheme",
            json!("Default Light Modern"),
            cx,
        )
        .unwrap();
    });
    loaded(cx).await;
    draw(cx, "faces-icons-light");
    println!(
        "Verified discussions in every editor in sight, the faces of their authors, pictures of reactions, and icons of rows in Source Control."
    );
}
