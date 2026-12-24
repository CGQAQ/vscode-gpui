//! Language features in texts that are not files: a new file and one of a
//! file system that an extension provides.
use super::*;
use gpui::AsyncApp;

const NEW: &str = "untitled:Untitled-1";
const ONE: &str = "memo:/one.notes";
const TWO: &str = "memo:/two.notes";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("desk");
    fs::create_dir_all(&base).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/texts-fixture")],
    }
}

fn doc(app: &Workbench) -> &Document {
    app.tabs[app.active].text().unwrap()
}

fn text(app: &Workbench) -> &str {
    &doc(app).text
}

fn is_at(app: &Workbench, cx: &App, key: &str, at: (usize, usize)) -> bool {
    let pos = doc(app).current_selection(cx).1;
    app.active_key() == Some(Path::new(key)) && (pos.line, pos.character) == at
}

/// The number of names in the breadcrumbs.
fn crumbs(app: &Workbench) -> usize {
    let pane = app.crumbs.pane(app.groups.focused());
    pane.map_or(0, |pane| pane.parts.len())
}

fn hints(app: &Workbench) -> usize {
    let hints = app.layers.shown_inlays.get(&doc(app).editor.entity_id());
    hints.map_or(0, Vec::len)
}

fn hover(app: &Workbench) -> String {
    hovers_probe::says(app).concat()
}

fn problems(app: &Workbench, key: &str) -> usize {
    let own = |problem: &&host::Problem| problem.path == Path::new(key);
    app.problems.iter().filter(own).count()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..200 {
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
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                let editor = doc(app).editor.clone();
                editor.update(cx, |state, cx| state.replace_all(text.to_owned(), w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let place = |cx: &mut AsyncApp, line: usize, character: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                let at = Pos { line, character };
                app.set_selection(app.active, at, at, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let speak = |cx: &mut AsyncApp, language: &str| {
        view.update(cx, |app, cx| {
            app.set_mode(app.active, language.to_owned(), true, cx)
        });
        draw(cx, "");
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.texts"));

    // A new file has no features until it has a language.
    run(cx, "new");
    write(cx, "let one\nuse one\nbad  word\nsee memo:/two.notes\n");
    speak(cx, "notes");
    wait_for!(|app: &Workbench, _: &App| {
        app.lenses.has_title("2 in untitled") && hints(app) == 1 && problems(app, NEW) == 1
    });
    run(cx, outline::FOCUS);
    wait_for!(|app: &Workbench, _: &App| crumbs(app) == 0 && !app.outline.rows.is_empty());
    view.update(cx, |app, cx| {
        let key = "breadcrumbs.showInUntitledFiles";
        app.write_preference(false, key, json!(true), cx).unwrap();
        app.apply_settings(cx);
    });
    wait_for!(|app: &Workbench, _: &App| crumbs(app) == 2);
    place(cx, 1, 5);
    run(cx, "editor.action.showHover");
    wait_for!(|app: &Workbench, _: &App| hover(app).contains("**one** in untitled"));
    draw(cx, "texts-new");
    key(cx, "escape");
    run(cx, "split");
    wait_for!(|app: &Workbench, _: &App| app.groups.len() == 2 && app.active_key().is_some());
    place(cx, 1, 5);
    run(cx, "editor.action.showHover");
    wait_for!(|app: &Workbench, _: &App| hover(app).contains("**one** in untitled"));
    key(cx, "escape");
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| app.groups.len() == 1 && hints(app) == 1);
    run(cx, "definition");
    wait_for!(|app: &Workbench, cx: &App| is_at(app, cx, NEW, (0, 4)));
    run(cx, "editor.action.referenceSearch.trigger");
    wait_for!(|app: &Workbench, _: &App| app.peek.is_some());
    draw(cx, "texts-new-peek");
    key(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.peek.is_none());

    // Suggestions, what they insert, and the parameters.
    place(cx, 4, 0);
    key(cx, "a");
    wait_for!(|app: &Workbench, _: &App| suggested(app) == ["algebra", "alphabet"]);
    draw(cx, "texts-new-suggestions");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| text(app).ends_with("\nalgebra(x) "));
    place(cx, 4, 8);
    run(cx, "signature");
    wait_for!(|app: &Workbench, _: &App| app.signatures.visible.is_some());
    key(cx, "escape");
    key(cx, "escape");

    // Changes that an extension works out.
    place(cx, 1, 5);
    run(cx, "renameSymbol");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.query
                .update(cx, |field, cx| field.set_value("sum", w, cx));
        })
        .unwrap();
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| text(app).starts_with("let sum\nuse sum\n"));
    place(cx, 2, 1);
    run(cx, "format");
    wait_for!(|app: &Workbench, _: &App| text(app).contains("\nbad word\n"));
    wait_for!(|app: &Workbench, _: &App| {
        let version = doc(app).version;
        (app.problems.iter()).any(|problem| problem.model_version_id == Some(version))
            || problems(app, NEW) == 1
    });
    place(cx, 2, 1);
    run(cx, code_actions::FIX);
    wait_for!(|app: &Workbench, _: &App| app.action_list.open.is_some()
        || text(app).contains("\ngood word\n"));
    draw(cx, "texts-new-fix");
    if view.read_with(cx, |app, _| !text(app).contains("\ngood word\n")) {
        key(cx, "enter");
    }
    wait_for!(|app: &Workbench, _: &App| text(app).contains("\ngood word\n"));
    wait_for!(|app: &Workbench, _: &App| problems(app, NEW) == 0);

    // A link leads to a text that only the extension can read.
    place(cx, 3, 8);
    wait_for!(|app: &Workbench, cx: &App| app.link_at_cursor(cx));
    run(cx, "editor.action.openLink");
    wait_for!(|app: &Workbench, _: &App| app.active_key() == Some(Path::new(TWO)));
    wait_for!(|app: &Workbench, _: &App| {
        app.lenses.has_title("1 in memo") && hints(app) == 1 && crumbs(app) == 2
    });

    // The other one has not been opened. A definition opens it at its place.
    place(cx, 1, 5);
    run(cx, "definition");
    wait_for!(|app: &Workbench, cx: &App| is_at(app, cx, ONE, (0, 4)));
    wait_for!(|app: &Workbench, _: &App| problems(app, ONE) == 1 && hints(app) == 1);
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command", "id":"texts.run", "args":["mark"]}));
    });
    wait_for!(|app: &Workbench, cx: &App| !(app.decorations)
        .marks(&doc(app).editor, cx)
        .is_empty());
    place(cx, 1, 5);
    run(cx, "editor.action.referenceSearch.trigger");
    wait_for!(|app: &Workbench, _: &App| app.peek.is_some());
    draw(cx, "texts-provider-peek");
    view.read_with(cx, |app, _| {
        let peek = app.peek.as_ref().unwrap();
        assert_eq!(peek.places.files().len(), 2);
        assert!(peek.preview.is_some());
    });
    key(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.peek.is_none());
    place(cx, 1, 5);
    run(cx, "editor.action.showHover");
    wait_for!(|app: &Workbench, _: &App| hover(app).contains("**two** in memo"));
    draw(cx, "texts-provider");
    key(cx, "escape");
    run(cx, "renameSymbol");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.query
                .update(cx, |field, cx| field.set_value("pair", w, cx));
        })
        .unwrap();
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| text(app).contains("\nuse pair\n"));
    wait_for!(|app: &Workbench, _: &App| {
        let two = app.key_index(Path::new(TWO)).unwrap();
        app.tabs[two].text().unwrap().text.starts_with("let pair\n")
    });
    place(cx, 2, 1);
    run(cx, "format");
    wait_for!(|app: &Workbench, _: &App| text(app).contains("\nbad word\n"));

    // The languages that belong to the editor.
    run(cx, "new");
    let name = view.read_with(cx, |app, _| app.active_key().unwrap().to_owned());
    run(cx, "editor.action.marker.nextInFiles");
    wait_for!(|app: &Workbench, cx: &App| is_at(app, cx, ONE, (2, 3)));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let new = app.key_index(&name).unwrap();
            app.activate(new, w, cx);
        })
        .unwrap();
    speak(cx, "typescript");
    write(cx, "const total: number = 'x';\ntotal.toF");
    wait_for!(|app: &Workbench, _: &App| {
        let key = app.active_key().unwrap();
        app.problems.iter().any(|problem| problem.path == key)
    });
    place(cx, 1, 9);
    run(cx, "complete");
    wait_for!(|app: &Workbench, _: &App| suggested(app).contains(&"toFixed"));
    draw(cx, "texts-typescript");
    key(cx, "escape");
    place(cx, 0, 8);
    run(cx, "editor.action.showHover");
    wait_for!(|app: &Workbench, _: &App| hover(app).contains("total: number"));
    key(cx, "escape");
    speak(cx, "json");
    write(cx, "{\"a\":[1,2]}");
    run(cx, "format");
    wait_for!(|app: &Workbench, _: &App| text(app).contains("\n    \"a\": ["));
    speak(cx, "html");
    write(cx, "<p>one</p>");
    place(cx, 0, 2);
    let linked = |app: &Workbench, _: &App| app.linked_names(&doc(app).editor).len() == 2;
    // The language may still be starting, and the command asks once.
    for _ in 0..50 {
        run(cx, linked_editing::START);
        let pause = Duration::from_millis(100);
        cx.background_executor().timer(pause).await;
        if view.read_with(cx, linked) {
            break;
        }
    }
    wait_for!(linked);
    key(cx, "r");
    wait_for!(|app: &Workbench, _: &App| text(app) == "<pr>one</pr>");
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_key(), Some(name.as_path()))
    });
    println!(
        "Verified language features in new files and in files of a provided file system, with links, places, changes and problems across them."
    );
}
