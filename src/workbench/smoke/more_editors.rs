//! Extensions draw and move in every text on the screen: in the output, in the
//! file of a peek, in both sides of comparisons with Git and in a list of
//! files, and in the results of a Search Editor.
use super::*;
use gpui::{AsyncApp, Modifiers, MouseMoveEvent, Pixels, PlatformInput, Point, point};
use gpui_kit::component::input::RopeExt;
use hovers_probe::says;
use source_control::git_fixture::run as git;

const WORD: &str = "alpha";

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("seen")
}

/// Some lines have the word.
fn text(count: usize, with: &[usize]) -> String {
    let line = |at: usize| match with.contains(&at) {
        true => format!("{WORD} {at}\n"),
        false => format!("line {at}\n"),
    };
    (0..count).map(line).collect()
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir(&base).unwrap();
    let write = |name: &str, text: String| fs::write(base.join(name), text).unwrap();
    write("notes.txt", text(12, &[2, 5]));
    write("other.txt", text(60, &[1, 30, 50]));
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["add", "."]);
    git(&base, &["commit", "-m", "base"]);
    write("notes.txt", text(13, &[2, 6, 7]));
    git(&base, &["add", "."]);
    write("one.old", text(6, &[1]));
    write("one.new", text(6, &[1, 3]));
    write("two.old", text(80, &[4, 70]));
    write("two.new", text(80, &[4, 12, 20, 28, 36, 44, 52, 60, 70]));
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        files: vec![base.join("notes.txt").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![here.join("host/test/seen-editors-fixture")],
    }
}

fn results_of(app: &Workbench) -> Option<&Entity<EditorState>> {
    match app.tabs.get(app.active)? {
        Tab::Search(page) => Some(&page.doc.editor),
        _ => None,
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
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
    macro_rules! with {
        (|$app:ident, $w:ident, $c:ident| $what:expr) => {{
            let result = view
                .downgrade()
                .update_in(cx, |$app: &mut Workbench, $w, $c| $what)
                .unwrap();
            draw(cx, "");
            result
        }};
    }
    // What the extension does, and what it says about that.
    macro_rules! ask {
        ($what:expr) => {{
            let what: Value = $what;
            with!(|app, w, c| {
                app.command(&Cmd("notifications.clearAll"), w, c);
                app.send(json!({"type":"command", "id":"seen.run", "args":what}));
            });
            wait_for!(|app: &Workbench, _: &App| !app.notices.list.items().is_empty());
            view.read_with(cx, |app, _| {
                let notice = app.notices.list.items().first();
                notice.unwrap().text.shown.to_string()
            })
        }};
    }
    // How many words are marked in the editors with such a name.
    let marks = |app: &Workbench, name: &str, cx: &App| {
        let editors = app.more_marks(cx).into_iter();
        let editors = editors.filter(|(id, _)| id.contains(name));
        let count = |words: Vec<String>| words.iter().filter(|word| *word == WORD).count();
        editors.map(|(_, words)| count(words)).collect::<Vec<_>>()
    };
    let picture = async |cx: &mut AsyncApp, name: &str| {
        // Texts between the letters come a bit later.
        for _ in 0..10 {
            let pause = Duration::from_millis(40);
            cx.background_executor().timer(pause).await;
            draw(cx, "");
        }
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("notifications.clearAll"), w, cx);
                app.toast = None;
            })
            .unwrap();
        draw(cx, "");
        draw(cx, &format!("more-editors-{name}"));
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("test.seen"));
    let mouse = |cx: &mut AsyncApp, position: Point<Pixels>| {
        let move_to = |_: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>| {
            let event = MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers: Modifiers::default(),
            };
            w.defer(cx, move |w, cx| {
                w.dispatch_event(PlatformInput::MouseMove(event), cx);
            });
        };
        view.downgrade().update_in(cx, move_to).unwrap();
        draw(cx, "");
    };
    // Rests over a letter of an editor until it says this, and leaves it.
    macro_rules! hover {
        ($id:expr, $at:expr, $said:expr, $name:expr) => {{
            let find = |app: &Workbench, cx: &App| {
                let editor = match $id {
                    "search" => results_of(app)?,
                    id => app.more_editor(id)?,
                };
                let state = editor.read(cx);
                let offset = $at.byte(state.text());
                let (place, height) = match app.surface_of(editor) {
                    Some(surface) => (surface.place(state.text(), offset)?, surface.line_height()),
                    None => {
                        let bounds = state.range_to_bounds(&(offset..offset))?;
                        (bounds.origin, state.line_height()?)
                    }
                };
                Some(place + point(px(2.), height / 2.))
            };
            wait_for!(|app: &Workbench, cx: &App| find(app, cx).is_some());
            let place = view.read_with(cx, |app, cx| find(app, cx).unwrap());
            mouse(cx, place);
            wait_for!(|app: &Workbench, _: &App| says(app) == $said);
            picture(cx, $name).await;
            assert_eq!(view.read_with(cx, |app, _| says(app)), $said, $name);
            mouse(cx, point(px(2.), px(2.)));
            wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_none());
        }};
    }

    // A text that grows in the output.
    ask!(json!(["mark", WORD, "seen"]));
    ask!(json!(["hovers"]));
    ask!(json!(["write", format!("{WORD} one\nbeta\n{WORD} two\n")]));
    ask!(json!(["show"]));
    wait_for!(|app: &Workbench, cx: &App| marks(app, "output", cx) == [2]);
    ask!(json!(["write", format!("and {WORD} three\n")]));
    wait_for!(|app: &Workbench, cx: &App| marks(app, "output", cx) == [3]);
    picture(cx, "output").await;
    let name = view.read_with(cx, |app, _| {
        let id = app.channels.selected.as_deref().unwrap();
        format!("output:{}", id.rsplit('/').next().unwrap())
    });
    let line = |line| Pos { line, character: 1 };
    let said = format!("{name} {WORD}");
    let said = ["**Log**", &said, "seen 1"];
    hover!("output", line(0), said, "output-hover");
    // The same with the keyboard, which goes into the hover and back.
    let output = view.read_with(cx, |app, _| app.channels.editor.clone().unwrap());
    ask!(json!(["select", name, [0, 0, 0, 1]]));
    wait_for!(|_: &Workbench, cx: &App| output.read(cx).selected_range() == (0..1));
    with!(|_app, w, c| output.focus_handle(c).focus(w, c));
    wait_for!(|app: &Workbench, cx: &App| app.front_elsewhere(cx).is_some());
    let show = Cmd("editor.action.showHover");
    with!(|app, w, c| app.command(&show, w, c));
    wait_for!(|app: &Workbench, _: &App| says(app) == said);
    with!(|app, w, c| app.command(&show, w, c));
    assert!(!with!(|_app, w, c| output.focus_handle(c).is_focused(w)));
    with!(|app, _w, c| app.hide_hover(c));
    assert!(with!(|_app, w, c| output.focus_handle(c).is_focused(w)));
    with!(|app, w, c| app.focus_editor(w, c));
    ask!(json!(["write", text(100, &[90])]));
    wait_for!(|app: &Workbench, cx: &App| marks(app, "output", cx) == [4]);
    ask!(json!(["select", name, [0, 0, 0, 5]]));
    wait_for!(|_: &Workbench, cx: &App| output.read(cx).selected_range() == (0..5));
    ask!(json!(["reveal", name, 0, 3]));
    wait_for!(|_: &Workbench, cx: &App| {
        output
            .read(cx)
            .visible_row_range()
            .is_some_and(|rows| rows.start == 0)
    });
    assert!(ask!(json!(["ranges", name])).starts_with("[[0,0,"));
    assert_eq!(ask!(json!(["selections", name])), "[[0,0,0,5]]");
    assert!(ask!(json!(["insert", name, "x"])).contains("false"));
    with!(|app, w, c| app.command(&Cmd("panel"), w, c));
    wait_for!(|app: &Workbench, cx: &App| marks(app, "output", cx).is_empty());

    // Another file in a peek.
    with!(|app, w, c| app.focus_editor(w, c));
    let other = base.join("other.txt");
    ask!(json!(["peek", other, 30, 0, 5]));
    wait_for!(|app: &Workbench, cx: &App| marks(app, "peek", cx) == [3]);
    picture(cx, "peek").await;
    let said = ["**plaintext**", "other.txt alpha", "seen 31"];
    hover!("peek", line(30), said, "peek-hover");
    ask!(json!(["reveal", "other.txt", 50, 3]));
    wait_for!(|app: &Workbench, cx: &App| {
        let preview = app.peek.as_ref().unwrap().preview.as_ref().unwrap();
        let rows = preview.editor.read(cx).visible_row_range();
        rows.is_some_and(|rows| rows.contains(&50) && !rows.contains(&30))
    });
    with!(|app, w, c| app.close_peek(w, c));

    // What is staged and what was committed.
    view.update(cx, |app, cx| app.refresh_git(cx));
    let notes = base.join("notes.txt");
    let staged = |app: &Workbench| {
        let mut changes = app.git.changes.iter();
        changes.find(|change| change.path == notes).cloned()
    };
    wait_for!(|app: &Workbench, _: &App| staged(app).is_some());
    with!(|app, w, c| {
        let change = staged(app).unwrap();
        app.compare_change(change, false, w, c);
    });
    wait_for!(|app: &Workbench, cx: &App| {
        let [old, new] = [" old", " new"].map(|side| marks(app, side, cx));
        (old, new) == (vec![2], vec![3])
    });
    picture(cx, "sides").await;
    let list = ask!(json!(["list"]));
    assert!(list.contains(r#"["git:notes.txt@"#), "{list}");

    // Two files in a list. The second one is longer than the window.
    let file = |name: &str| base.join(name);
    let pairs = ["one", "two"].map(|name| ["old", "new"].map(|end| file(&format!("{name}.{end}"))));
    ask!(json!(["changes", "Two Files", pairs[0], pairs[1]]));
    wait_for!(|app: &Workbench, cx: &App| {
        marks(app, " old ", cx) == [1, 2] && marks(app, " new ", cx) == [2, 9]
    });
    picture(cx, "files").await;
    // A file in the list has no editors before the mouse is there.
    mouse(cx, point(px(600.), px(200.)));
    let said = ["**plaintext**", "one.new alpha", "seen 2"];
    hover!(" new ", line(1), said, "files-hover");
    ask!(json!(["select", "two.old", [4, 0, 4, 5]]));
    assert_eq!(ask!(json!(["selections", "two.old"])), "[[4,0,4,5]]");
    ask!(json!(["reveal", "two.new", 60, 1]));
    wait_for!(|app: &Workbench, cx: &App| marks(app, "/one.new", cx).is_empty());
    picture(cx, "files-end").await;
    let ranges = ask!(json!(["ranges", "two.new"]));
    let ranges: Vec<[usize; 4]> = serde_json::from_str(&ranges).unwrap();
    assert!(ranges[0][0] > 4 && ranges[0][2] > 60, "{ranges:?}");

    // What an extension types there shows in the list, with its marks.
    let typed = ask!(json!(["insert", "two.new", format!("{WORD} new\n")]));
    assert_eq!(typed, "true");
    wait_for!(|app: &Workbench, cx: &App| marks(app, "/two.new", cx).contains(&10));
    picture(cx, "files-typed").await;

    // The results of a search are a text in a tab.
    with!(|app, w, c| {
        let query = workspace::search::Query {
            term: WORD.into(),
            ..Default::default()
        };
        app.open_search_editor(query, 1, w, c);
    });
    wait_for!(|app: &Workbench, _: &App| {
        results_of(app).is_some_and(|editor| app.decorations.all_ranges(editor).len() > 10)
    });
    picture(cx, "results").await;
    let first = Pos {
        line: 4,
        character: 6,
    };
    let said = ["**search-result**", "search-editor: alpha", "seen 5"];
    hover!("search", first, said, "results-hover");
    let active = ask!(json!(["active"]));
    let results = active.trim_matches('"').to_owned();
    assert!(results.starts_with("search-editor:"), "{results}");
    let shown = ask!(json!(["text", results]));
    assert!(shown.contains("results - "), "{shown}");
    ask!(json!(["select", results, [4, 5, 4, 5]]));
    wait_for!(|app: &Workbench, cx: &App| {
        let editor = results_of(app).unwrap().read(cx);
        Pos::at(editor.text(), editor.cursor())
            == Pos {
                line: 4,
                character: 5,
            }
    });
    assert_eq!(ask!(json!(["selections", results])), "[[4,5,4,5]]");
    let last = view.read_with(cx, |app, cx| {
        let editor = results_of(app).unwrap().read(cx);
        editor.text().lines_len() - 1
    });
    ask!(json!(["reveal", results, last - 1, 0]));
    wait_for!(|app: &Workbench, cx: &App| {
        let rows = results_of(app).unwrap().read(cx).visible_row_range();
        rows.is_some_and(|rows| rows.contains(&(last - 1)))
    });
    picture(cx, "results-end").await;

    // Both halves of a split editor. The one with the keyboard has the column.
    with!(|app, w, c| app.open_file(&other, None, w, c));
    with!(|app, w, c| app.command(&Cmd(halves::SPLIT), w, c));
    wait_for!(|app: &Workbench, cx: &App| marks(app, "half", cx) == [3]);
    let own = |app: &Workbench| {
        let editor = app.tabs[app.active].editor().unwrap();
        app.decorations.all_ranges(editor).len()
    };
    wait_for!(|app: &Workbench, _: &App| own(app) == 3);
    let list = ask!(json!(["list"]));
    let both = r#"["other.txt","plaintext",null],["other.txt","plaintext",1]"#;
    assert!(list.contains(both), "{list}");
    ask!(json!(["select", "other.txt", [50, 0, 50, 5]]));
    ask!(json!(["reveal", "other.txt", 50, 3]));
    let half = view.read_with(cx, |app, _| app.more_editor("half").unwrap().clone());
    wait_for!(|_: &Workbench, cx: &App| {
        let half = half.read(cx);
        let rows = half.visible_row_range();
        half.selected_text() == WORD && rows.is_some_and(|rows| rows.contains(&50))
    });
    assert_eq!(ask!(json!(["selections", "other.txt"])), "[[50,0,50,5]]");
    picture(cx, "half").await;
    // Both have what is typed, and the marks move with the text.
    let typed = ask!(json!(["insert", "other.txt", format!("{WORD} first\n")]));
    assert_eq!(typed, "true");
    wait_for!(|app: &Workbench, cx: &App| marks(app, "half", cx) == [4] && own(app) == 4);
    let said = ["**plaintext**", "other.txt alpha", "seen 52"];
    hover!("half", line(51), said, "half-hover");
    // The cursors change places with the halves.
    with!(|app, w, c| app.command(&Cmd(halves::OTHER), w, c));
    wait_for!(|app: &Workbench, cx: &App| {
        let editor = app.tabs[app.active].editor().unwrap();
        editor.read(cx).selected_text() == WORD
    });
    assert_ne!(ask!(json!(["selections", "other.txt"])), "[[51,0,51,5]]");
    with!(|app, w, c| app.command(&Cmd(halves::JOIN), w, c));
    wait_for!(|app: &Workbench, cx: &App| marks(app, "half", cx).is_empty());
    let list = ask!(json!(["list"]));
    assert!(!list.contains(both), "{list}");
    println!(
        "Verified marks of extensions in every editor on the screen: the output while it grows, a peek, the staged and the committed text in a comparison, both sides in a list of files, both halves of a split editor, and the results in a Search Editor, with what is selected and in sight there, and hovers over the marks."
    );
}
