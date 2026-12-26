//! Pasting and dropping into cells: other ways to paste from an extension, a
//! link and a picture in Markdown, and files with Shift, also in a second
//! editor.
use super::*;
use gpui::{
    AnyWindowHandle, AsyncApp, ClipboardItem, ExternalPaths, FileDropEvent, Modifiers,
    ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point,
};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-paste");
    fs::create_dir_all(&base).unwrap();
    let cells = ["one", "last"].map(|text| json!({ "language": "plaintext", "text": text }));
    let book = json!({ "cells": cells });
    fs::write(base.join("words.gpnb"), book.to_string()).unwrap();
    let cell = |source: &str| json!({"cell_type": "markdown", "metadata": {}, "source": [source]});
    let book = json!({ "cells": [cell("Read this"), cell("Look: ")], "metadata": {},
        "nbformat": 4, "nbformat_minor": 2 });
    fs::write(base.join("page.ipynb"), book.to_string()).unwrap();
    fs::write(base.join("list.txt"), "list").unwrap();
    fs::write(base.join("sky.png"), crate::registry::details::TEST_PNG).unwrap();
    let extension = root.with_file_name("cell-pasting");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"pasting","publisher":"local","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { languages, DocumentPasteEdit, DocumentDropOrPasteEditKind } = require('vscode');
const kind = name => DocumentDropOrPasteEditKind.Text.append(name);
exports.activate = ({ subscriptions }) => subscriptions.push(languages.registerDocumentPasteEditProvider('plaintext', {
  prepareDocumentPaste(doc, ranges, data) {
    data.set('text/note', { asString: async () => 'from ' + doc.uri.scheme, asFile: () => undefined, value: 'from ' + doc.uri.scheme });
  },
  async provideDocumentPasteEdits(doc, ranges, data) {
    const [text, note] = await Promise.all(['text/plain', 'text/note'].map(type => data.get(type)?.asString()));
    if (note) return [new DocumentPasteEdit(text + ' ' + note, 'Noted', kind('noted'))];
    return [new DocumentPasteEdit(text.toUpperCase(), 'Loud', kind('loud')), new DocumentPasteEdit(text + '?', 'Asking', kind('asking'))];
  },
}, { providedPasteEditKinds: [kind('loud'), kind('asking'), kind('noted')], copyMimeTypes: ['text/note'], pasteMimeTypes: ['text/plain', 'text/note'] }));
",
    )
    .unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("examples/notebook-extension"), extension],
    }
}

fn book(app: &Workbench, group: usize) -> &notebook::Notebook {
    let ix = app.groups.selected(group).unwrap();
    app.tabs[ix].book().unwrap()
}

fn editor(app: &Workbench, group: usize, index: usize) -> Entity<EditorState> {
    book(app, group).code().nth(index).unwrap().0.clone()
}

fn text(app: &Workbench, group: usize, index: usize, cx: &App) -> String {
    editor(app, group, index).read(cx).value().to_string()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = workspace::canonicalize(root.with_file_name("notebook-paste")).unwrap();
    let settle = |cx: &mut AsyncApp| (0..3).for_each(|_| draw(cx, ""));
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.native_command(id, &Value::Null, w, cx))
            .unwrap();
        settle(cx);
    };
    let send = |cx: &mut AsyncApp, input: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(input, cx);
            })
            .unwrap();
        settle(cx);
    };
    let click = |cx: &mut AsyncApp, position: Point<Pixels>| {
        let moved = MouseMoveEvent {
            position,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseMove(moved));
        let (button, click_count) = (MouseButton::Left, 1);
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
        send(cx, PlatformInput::MouseDown(down));
        send(cx, PlatformInput::MouseUp(up));
    };
    let shift = |cx: &mut AsyncApp, shift: bool| {
        let modifiers = Modifiers {
            shift,
            ..Default::default()
        };
        let event = ModifiersChangedEvent {
            modifiers,
            ..Default::default()
        };
        send(cx, PlatformInput::ModifiersChanged(event));
    };
    // Files of another program come to a place in a cell.
    let drop = |cx: &mut AsyncApp, file: &str, position: Point<Pixels>, name: &str| {
        let paths = ExternalPaths([base.join(file)].into_iter().collect());
        let event = FileDropEvent::Entered { position, paths };
        send(cx, PlatformInput::FileDrop(event));
        for _ in 0..2 {
            let event = FileDropEvent::Pending { position };
            send(cx, PlatformInput::FileDrop(event));
        }
        draw(cx, name);
        let event = FileDropEvent::Submit { position };
        send(cx, PlatformInput::FileDrop(event));
    };
    let put = |cx: &mut AsyncApp, item: ClipboardItem| {
        cx.update(|cx| clipboard::put(item, cx));
    };
    // Selects a part of a cell of a group.
    let select = |cx: &mut AsyncApp, group: usize, index: usize, from: usize, to: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let state = editor(app, group, index);
                let state = app.go_into_cell(&state, w, cx).unwrap();
                state.update(cx, |state, cx| {
                    state.set_selections(vec![(from..to, false)], cx);
                });
            })
            .unwrap();
        settle(cx);
    };
    // The place in front of a letter in a cell.
    let place = |cx: &mut AsyncApp, group: usize, index: usize, at: usize| {
        settle(cx);
        view.read_with(cx, |app, cx| {
            let state = editor(app, group, index);
            let bounds = state.read(cx).range_to_bounds(&(at..at)).unwrap();
            bounds.origin + gpui::point(px(1.), bounds.size.height / 2.)
        })
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
            .unwrap();
        settle(cx);
    };
    // Extensions know which cell has the cursor and can paste there.
    let ready = |app: &Workbench, _: &App| {
        let doc = app.tabs[app.active].text();
        let support = &app.extension_paste.support;
        support.all.can_paste
            && doc.is_some_and(|doc| {
                doc.key() == support.path.as_deref()
                    && Some(doc.language()) == support.language_id.as_deref()
            })
    };

    wait_for!(
        |app: &Workbench, _: &App| app.is_loaded("code-gpui.text-notebook")
            && app.is_loaded("local.pasting")
    );
    open(cx, "words.gpnb");
    let words = base.join("words.gpnb");
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&words) == Some(app.active));
    settle(cx);

    // An extension knows several ways to paste. The button is below the text,
    // or behind it in the last line of the cell.
    view.update(cx, |app, _| app.extension_paste.enabled = true);
    put(cx, ClipboardItem::new_string(" two".into()));
    select(cx, 0, 0, 3, 3);
    wait_for!(ready);
    key(cx, "cmd-v");
    wait_for!(|app: &Workbench, cx: &App| {
        text(app, 0, 0, cx) == "one TWO" && app.choices_bounds(cx).is_some()
    });
    draw(cx, "notebook-paste-ways");
    let button = view.read_with(cx, |app, cx| app.choices_bounds(cx).unwrap());
    click(cx, button.center());
    wait_for!(|app: &Workbench, _: &App| {
        app.choices.iter().any(|choice| choice.title == "Asking")
    });
    draw(cx, "notebook-paste-list");
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| text(app, 0, 0, cx) == "one two?");
    key(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.extension_paste.choices.is_none());

    // It adds a note to what is copied from a cell, for the other one.
    select(cx, 0, 0, 0, 3);
    wait_for!(ready);
    key(cx, "cmd-c");
    select(cx, 0, 1, 4, 4);
    wait_for!(ready);
    key(cx, "cmd-v");
    wait_for!(|app: &Workbench, cx: &App| {
        text(app, 0, 1, cx) == "lastone from vscode-notebook-cell"
    });
    // Cutting takes the text away and pasting without extensions brings it back.
    select(cx, 0, 1, 7, 33);
    key(cx, "cmd-x");
    wait_for!(|app: &Workbench, cx: &App| text(app, 0, 1, cx) == "lastone");
    view.update(cx, |app, _| app.extension_paste.enabled = false);
    key(cx, "cmd-v");
    wait_for!(|app: &Workbench, cx: &App| {
        text(app, 0, 1, cx) == "lastone from vscode-notebook-cell"
    });

    // With Shift, the path of a file goes into the cell below the mouse. In the
    // folder of the window, that is the short one.
    let file = base.join("list.txt");
    let name = "list.txt";
    let end = place(cx, 0, 0, 3);
    shift(cx, true);
    drop(cx, "list.txt", end, "notebook-drop-shift");
    shift(cx, false);
    wait_for!(|app: &Workbench, cx: &App| text(app, 0, 0, cx) == format!("one{name} two?"));
    view.read_with(cx, |app, cx| {
        assert_eq!(app.tabs[app.active].text_editor(), Some(&editor(app, 0, 0)));
        assert_eq!(app.tabs.len(), 1);
        let _ = cx;
    });
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| text(app, 0, 0, cx) == "one two?");
    // It also goes into a second editor, which gets the keyboard.
    run(cx, "workbench.action.splitEditor");
    wait_for!(|app: &Workbench, _: &App| app.groups.len() == 2 && app.groups.focused() == 1);
    let end = place(cx, 0, 0, 0);
    shift(cx, true);
    drop(cx, "list.txt", end, "");
    shift(cx, false);
    wait_for!(|app: &Workbench, cx: &App| {
        [0, 1].map(|group| text(app, group, 0, cx)) == [(); 2].map(|_| format!("{name}one two?"))
            && app.groups.focused() == 0
    });
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| text(app, 1, 0, cx) == "one two?");
    // Without Shift, it opens.
    let end = place(cx, 0, 0, 0);
    drop(cx, "list.txt", end, "notebook-drop");
    wait_for!(|app: &Workbench, _: &App| app.tabs[app.active].path() == Some(&*file));
    view.read_with(cx, |app, cx| assert_eq!(text(app, 1, 0, cx), "one two?"));

    // An address on selected text becomes a link in a Markdown cell.
    run(cx, "workbench.action.joinAllGroups");
    open(cx, "page.ipynb");
    let page = base.join("page.ipynb");
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&page) == Some(app.active));
    settle(cx);
    put(
        cx,
        ClipboardItem::new_string("https://example.com/a".into()),
    );
    select(cx, 0, 0, 5, 9);
    // The extension for Markdown starts now.
    wait_for!(|app: &Workbench, cx: &App| {
        ready(app, cx) && app.extension_paste.support.all.plain
    });
    key(cx, "cmd-v");
    wait_for!(|app: &Workbench, cx: &App| {
        text(app, 0, 0, cx) == "Read [this](https://example.com/a)"
    });
    draw(cx, "notebook-paste-link");
    key(cx, "escape");

    // A picture is kept in the notebook.
    let image = gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        crate::registry::details::TEST_PNG.to_vec(),
    );
    put(cx, ClipboardItem::new_image(&image));
    select(cx, 0, 1, 6, 6);
    wait_for!(ready);
    key(cx, "cmd-v");
    let shown = "Look: ![image.png](attachment:image.png)";
    wait_for!(|app: &Workbench, cx: &App| text(app, 0, 1, cx) == shown);
    draw(cx, "notebook-paste-picture");
    key(cx, "escape");
    let end = place(cx, 0, 1, shown.len());
    shift(cx, true);
    drop(cx, "sky.png", end, "");
    shift(cx, false);
    // A dropped one becomes a link first. The button can keep it as well.
    wait_for!(|app: &Workbench, cx: &App| {
        text(app, 0, 1, cx) == format!("{shown}![alt text](sky.png)")
            && app.choices_bounds(cx).is_some()
    });
    let button = view.read_with(cx, |app, cx| app.choices_bounds(cx).unwrap());
    click(cx, button.center());
    let keep = |app: &Workbench| {
        let mut titles = app.choices.iter().map(|choice| choice.title.clone());
        titles.position(|title| title == "Insert Image as Attachment")
    };
    wait_for!(|app: &Workbench, _: &App| keep(app).is_some());
    draw(cx, "notebook-drop-list");
    for _ in 0..view.read_with(cx, |app, _| keep(app).unwrap()) {
        key(cx, "down");
    }
    key(cx, "enter");
    let both = format!("{shown}![sky.png](attachment:sky.png)");
    wait_for!(|app: &Workbench, cx: &App| text(app, 0, 1, cx) == both);
    // Escape ends the choice and the words to fill in, then the text.
    key(cx, "escape");
    key(cx, "right");
    let is_in_text = |app: &Workbench, _: &App| app.tabs[app.active].text().is_some();
    for _ in 0..3 {
        if view.read_with(cx, is_in_text) {
            key(cx, "escape");
            settle(cx);
        }
    }
    assert!(!view.read_with(cx, is_in_text));
    // The cell shows them without being opened again.
    wait_for!(|app: &Workbench, _: &App| book(app, 0).has_pictures(1));
    draw(cx, "notebook-paste-shown");
    key(cx, "cmd-s");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    let saved: Value = serde_json::from_str(&fs::read_to_string(&page).unwrap()).unwrap();
    let kept = saved["cells"][1]["attachments"].as_object().unwrap();
    assert_eq!(kept.keys().collect::<Vec<_>>(), ["image.png", "sky.png"]);
    for picture in kept.values() {
        let png = base64::Engine::decode(
            &base64::prelude::BASE64_STANDARD,
            picture["image/png"].as_str().unwrap(),
        );
        assert_eq!(png.unwrap(), crate::registry::details::TEST_PNG);
    }
    println!(
        "Verified pasting in cells: ways of an extension, notes of copied text, a link, pictures, and files that are dropped with and without Shift, also in a second editor."
    );
}
