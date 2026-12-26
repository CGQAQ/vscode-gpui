//! Links in Markdown cells and in outputs that lead to headings, named places,
//! files, parts of files and commands.
use super::*;
use gpui::{AnyWindowHandle, AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent};
use gpui::{PlatformInput, px};

const FIRST: &str = "# Start\n\nGo to [the end](#the-end) or [the mark](#mark), or to [the other plan](#Plan-1).\n\nOpen [the notes](notes.md#L3,3-L3,8), [a line](notes.md:5), [more](more%20notes.md) or [the folder](data/).\n\nNo [heading](#none), no [command](command:workbench.action.quit), but [settings](command:workbench.action.openSettings?%22editor.tabSize%22).";

fn example() -> Value {
    let lines = |name: &str, count: usize| -> String {
        (0..count)
            .map(|line| format!("{name}{line} = {line}\n"))
            .collect()
    };
    let markup = |id: &str, text: &str| json!({"cell_type": "markdown", "id": id, "metadata": {}, "source": text});
    let code = |id: &str, text: &str, outputs: Value| {
        json!({"cell_type": "code", "execution_count": null, "id": id, "metadata": {},
            "outputs": outputs, "source": text})
    };
    let shows = |mime: &str, text: &str| json!([{"output_type": "display_data", "metadata": {}, "data": {mime: text}}]);
    let long: String = (0..40)
        .map(|line| format!("Paragraph {line}\n\n"))
        .collect();
    json!({
        "cells": [
            markup("first", FIRST),
            code("a", &lines("a", 40), json!([])),
            markup("plans", "# Plan\n\nThe first one.\n\n## Plan\n\nThe second one."),
            code("b", &lines("b", 40), json!([])),
            markup("long", &format!("{long}<a id=\"mark\"></a>The marked place\n\n{long}")),
            code("shown", "show()", shows("text/markdown", "Back to [the start](#start), or [line two](notes.md#L2).")),
            code("page", "page()", shows("text/html", "<p>See <a id=go href='notes.md#L4'>line four</a></p>")),
            markup("end", "## The end\n\nNothing more."),
            code("c", &lines("c", 60), json!([])),
        ],
        "metadata": {"language_info": {"name": "python"}},
        "nbformat": 4, "nbformat_minor": 5
    })
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("cell-links");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("links.ipynb"), example().to_string()).unwrap();
    let notes = (1..=9).map(|line| format!("- line {line}\n"));
    fs::write(base.join("notes.md"), notes.collect::<String>()).unwrap();
    fs::write(base.join("more notes.md"), "More\n").unwrap();
    fs::create_dir_all(base.join("data")).unwrap();
    fs::write(base.join("data/birds.csv"), "owl,1\n").unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![],
    }
}

fn book(app: &Workbench) -> &notebook::Notebook {
    let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
        panic!("No notebook is in front");
    };
    book
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let base = workspace::canonicalize(root.with_file_name("cell-links")).unwrap();
    let path = base.join("links.ipynb");
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    // Where words of a formatted cell are below the top of the page.
    let place = |cx: &mut AsyncApp, cell: usize, words: &str| {
        for _ in 0..8 {
            draw(cx, "");
        }
        view.update(cx, |app, cx| {
            let top = book(app).page_bounds().top();
            let words = book(app).words_at(cell, words, cx)?;
            Some((f32::from(words.top() - top), words))
        })
    };
    macro_rules! follow {
        ($cell:expr, $words:expr) => {{
            let (_, at) = place(cx, $cell, $words).expect($words);
            let at = at.center();
            click(cx, at.x.into(), at.y.into(), 1, Modifiers::none());
            draw(cx, "");
        }};
    }
    // The words at the top of the page after a jump.
    macro_rules! arrives {
        ($cell:expr, $words:expr) => {{
            let mut found = None;
            for _ in 0..50 {
                found = place(cx, $cell, $words).map(|(top, _)| top);
                if found.is_some_and(|top| (-1. ..40.).contains(&top)) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(20))
                    .await;
            }
            assert!(
                found.is_some_and(|top| (-1. ..40.).contains(&top)),
                "{found:?}"
            );
        }};
    }
    let file = |app: &Workbench, name: &str| {
        app.tabs[app.active]
            .path()
            .is_some_and(|path| path.ends_with(name))
    };
    let selection = |app: &Workbench, cx: &App| {
        let editor = app.tabs[app.active].source_editor().unwrap();
        let (from, to) = document::selections(editor.read(cx)).0;
        ((from.line, from.character), (to.line, to.character))
    };
    let line = |app: &Workbench, cx: &App| {
        app.tabs[app.active]
            .source_editor()
            .unwrap()
            .read(cx)
            .cursor_position()
            .line
    };
    let start = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&path, None, w, cx));
            })
            .unwrap();
    };

    start(cx);
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active),
        Some(Tab::Notebook(_))
    ));
    place(cx, 0, "the end");
    draw(cx, "cell-links");

    // Headings and named places, also in a cell that is far below, and in the
    // middle of a long one. The second heading with a name has a number.
    follow!(0, "the end");
    arrives!(7, "The end");
    draw(cx, "cell-links-end");
    run(cx, "notebook.focusTop");
    follow!(0, "the mark");
    arrives!(4, "The marked place");
    draw(cx, "cell-links-mark");
    run(cx, "notebook.focusTop");
    follow!(0, "the other plan");
    arrives!(2, "## Plan");
    // What is not there is said, and the page stays.
    run(cx, "notebook.focusTop");
    follow!(0, "heading");
    wait_for!(|app: &Workbench, _: &App| {
        let mut notes = app.notices.list.items().iter();
        notes.any(|note| note.text.raw == "There is no heading #none in this notebook.")
    });
    // A command that texts may not start is no link.
    follow!(0, "command");
    assert!(view.read_with(cx, |app, _| book(app).path.is_some()));

    // Files, with a part, with a line and with a blank in their names.
    follow!(0, "the notes");
    wait_for!(
        |app: &Workbench, cx: &App| file(app, "notes.md") && selection(app, cx) == ((2, 2), (2, 7))
    );
    draw(cx, "cell-links-file");
    start(cx);
    draw(cx, "");
    follow!(0, "a line");
    wait_for!(|app: &Workbench, cx: &App| file(app, "notes.md") && line(app, cx) == 4);
    start(cx);
    draw(cx, "");
    follow!(0, "more");
    wait_for!(|app: &Workbench, _: &App| file(app, "more notes.md"));
    start(cx);
    draw(cx, "");
    follow!(0, "the folder");
    wait_for!(|app: &Workbench, _: &App| {
        let chosen = app.explorer.selection.cursor.as_deref();
        chosen.is_some_and(|path| path.ends_with("data"))
    });
    assert!(view.read_with(cx, |app, _| book(app).path.is_some()));
    follow!(0, "settings");
    wait_for!(|app: &Workbench, _: &App| matches!(app.tabs[app.active], Tab::Settings(_)));

    // Markdown that a cell printed.
    let select = |cx: &mut AsyncApp, index: usize| {
        run(cx, "notebook.focusTop");
        for _ in 0..index {
            run(cx, "notebook.focusNextEditor");
        }
        draw(cx, "");
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, name: &str| {
        select(cx, 6);
        draw(cx, "cell-links-output");
        draw(cx, "");
        let at = view.read_with(cx, |app, _| book(app).link_of(name, 5));
        let at = at.unwrap_or_else(|| panic!("{name} is not shown")).center();
        // Links in printed text need a frame between the two events.
        let send = |cx: &mut AsyncApp, event| {
            let sent = handle.update(cx, |_, w, cx| w.dispatch_event(event, cx));
            sent.unwrap();
            draw(cx, "");
        };
        let position = gpui::point(at.x, at.y + px(1.));
        let down = MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseDown(down));
        send(cx, PlatformInput::MouseUp(up));
    };
    start(cx);
    draw(cx, "");
    press(cx, "link 1");
    wait_for!(|app: &Workbench, cx: &App| file(app, "notes.md") && line(app, cx) == 1);
    start(cx);
    draw(cx, "");
    press(cx, "link 0");
    arrives!(0, "Start");

    // The page of an output, after a click gave it the keyboard.
    select(cx, 6);
    wait_for!(|app: &Workbench, _: &App| {
        book(app).parts_of(6, app)[0].starts_with("page text/html shown")
    });
    let script = "document.querySelector('#go')?.click()";
    let (tell, _told) = std::sync::mpsc::channel();
    view.read_with(cx, |app, _| book(app).ask_page(6, script, tell));
    draw(cx, "cell-links-page");
    assert!(view.read_with(cx, |app, _| !file(app, "notes.md")));
    let mut opened = false;
    for _ in 0..200 {
        run(cx, "notebook.cell.focusInOutput");
        let (tell, _told) = std::sync::mpsc::channel();
        view.read_with(cx, |app, _| book(app).ask_page(6, script, tell));
        cx.background_executor()
            .timer(Duration::from_millis(60))
            .await;
        draw(cx, "");
        opened = view.read_with(cx, |app, _| file(app, "notes.md"));
        if opened {
            break;
        }
    }
    assert!(opened, "The page did not open the file");
    wait_for!(|app: &Workbench, cx: &App| line(app, cx) == 3);
    println!(
        "Verified links in cells: headings, a named place, files with parts, a command, and what is not there, also in Markdown and pages of outputs."
    );
}
