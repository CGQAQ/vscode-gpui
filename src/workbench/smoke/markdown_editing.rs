//! Writing Markdown as someone does it, with addresses and pictures that are
//! pasted, a file that moves, and links that get a definition with a name.
use super::*;
use gpui::{AsyncApp, ClipboardEntry, ClipboardItem, ExternalPaths};

const TEXT: &str = "# Notes\n\nRead this page.\n\nPicture: \n\n[Old](old.md) and [again](old.md)\n";

pub(super) fn prepare(root: &Path) {
    // The usual patterns skip folders with a dot, such as this temporary one.
    fs::create_dir_all(root.join(".vscode")).unwrap();
    fs::write(
        root.join(".vscode/settings.json"),
        r#"{"files.eol":"\n","markdown.updateLinksOnFileMove.enabled":"prompt",
        "markdown.updateLinksOnFileMove.include":["!**/*.txt"],"markdown.validate.enabled":true,
        "markdown.copyFiles.destination":{"*.md":"images/${documentBaseName}/"}}"#,
    )
    .unwrap();
    fs::write(root.join("a.md"), TEXT).unwrap();
    fs::write(root.join("old.md"), "# Old\n\n[Notes](a.md)\n").unwrap();
    fs::write(root.join("other.md"), "[Other](./old.md#old)\n").unwrap();
    let outside = root.with_file_name("Other program");
    fs::create_dir_all(&outside).unwrap();
    fs::write(
        outside.join("my photo.png"),
        crate::registry::details::TEST_PNG,
    )
    .unwrap();
}

fn text(app: &Workbench) -> &str {
    let doc = app.tabs.get(app.active).and_then(Tab::doc);
    doc.map_or("", |doc| &doc.text)
}

fn problems(app: &Workbench, name: &str) -> Vec<String> {
    let found = app.problems.iter().filter(|p| p.path.ends_with(name));
    found.map(|p| p.message.clone()).collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    cx.update(|cx| {
        answers::install(cx);
        // Questions of extensions get their answers there too.
        cx.set_global(MessageProbe::default());
    });
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let has = |part: &'static str| move |app: &Workbench, _: &App| text(app).contains(part);
    let open = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&root.join(name), None, w, cx));
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let select = |cx: &mut AsyncApp, line: usize, from: usize, to: usize| {
        view.update(cx, |app, cx| {
            let [from, to] = [from, to].map(|character| Pos { line, character });
            app.set_selection(app.active, from, to, cx);
        });
        draw(cx, "");
    };
    let end = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| {
            let line = text(app).matches('\n').count();
            let at = Pos { line, character: 0 };
            app.set_selection(app.active, at, at, cx);
        });
        draw(cx, "");
    };
    let copy = |cx: &mut AsyncApp, item: ClipboardItem| {
        view.update(cx, |_, cx| clipboard::put(item, cx));
    };
    let choose = |cx: &mut AsyncApp, command: &'static str, title: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(command), w, cx))
            .unwrap();
        let title = title.to_owned();
        async move |view: &Entity<Workbench>, cx: &mut AsyncApp| {
            wait_until!(view, cx, |app: &Workbench, _: &App| app
                .choices
                .iter()
                .any(|choice| choice.title == title));
            let row = view.read_with(cx, |app, _| {
                app.choices.iter().position(|choice| choice.title == title)
            });
            view.downgrade()
                .update_in(cx, |app, _, _| app.selected = row.unwrap())
                .unwrap();
        }
    };

    // An address over a word makes a link of it.
    open(cx, "a.md");
    wait_for!(|app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|line| line.contains("Extension host started")));
    wait_for!(|app: &Workbench, _: &App| app.extension_paste.support.builtin.files);
    view.read_with(cx, |app, _| assert!(!app.extension_paste.enabled));
    let url = "https://example.com/page";
    copy(cx, ClipboardItem::new_string(url.into()));
    select(cx, 2, 5, 9);
    key(cx, "cmd-v");
    wait_for!(has("Read [this](https://example.com/page) page."));
    // Its words are selected, and the next ones replace them.
    key(cx, "x");
    wait_for!(has("Read [x](https://example.com/page) page."));
    key(cx, "escape");

    // A picture becomes a file in the folder of the setting, which is new.
    let image = gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        crate::registry::details::TEST_PNG.to_vec(),
    );
    copy(cx, ClipboardItem::new_image(&image));
    select(cx, 4, 9, 9);
    key(cx, "cmd-v");
    wait_for!(has("Picture: ![alt text](images/a/image.png)\n"));
    assert_eq!(
        fs::read(root.join("images/a/image.png")).unwrap(),
        crate::registry::details::TEST_PNG
    );
    for ch in ["d", "o", "t"] {
        key(cx, ch);
    }
    wait_for!(has("![dot](images/a/image.png)"));
    key(cx, "escape");

    // A file of another program is copied too.
    let photo = root.with_file_name("Other program").join("my photo.png");
    let paths = ExternalPaths([photo].into_iter().collect());
    copy(
        cx,
        ClipboardItem {
            entries: vec![ClipboardEntry::ExternalPaths(paths)],
        },
    );
    end(cx);
    key(cx, "cmd-v");
    wait_for!(has("![alt text](<images/a/my photo.png>)"));
    assert!(root.join("images/a/my photo.png").is_file());
    key(cx, "escape");
    draw(cx, "markdown-editing-pasted");

    // Both links lead to a definition. Its name is asked for at once.
    select(cx, 6, 8, 8);
    choose(cx, code_actions::REFACTOR, "Extract to link definition")(view, cx).await;
    draw(cx, "markdown-editing-extract");
    key(cx, "enter");
    wait_for!(has("[Old][def] and [again][def]\n"));
    wait_for!(|app: &Workbench, _: &App| app
        .picker
        .as_ref()
        .and_then(Picker::input)
        .is_some_and(|input| !input.options.busy));
    draw(cx, "markdown-editing-name");
    key(cx, "cmd-a");
    for ch in ["o", "l", "d", "enter"] {
        key(cx, ch);
    }
    wait_for!(has("[Old][old] and [again][old]\n"));
    wait_for!(has("\n[old]: old.md"));
    key(cx, "cmd-s");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());

    // Links follow a file that gets another name, after a question.
    let question = "Update Markdown links for 'new.md'?";
    cx.update(|cx| answers::expect(cx, question, "Yes"));
    key(cx, "cmd-shift-e");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            w.focus(&app.explorer.focus, cx);
            app.show_in_tree(&root.join("old.md"), true);
            cx.notify();
        })
        .unwrap();
    draw(cx, "");
    key(cx, "f2");
    for ch in ["n", "e", "w"] {
        key(cx, ch);
    }
    key(cx, "enter");
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    assert!(root.join("new.md").is_file());
    wait_for!(has("\n[old]: new.md"));
    open(cx, "other.md");
    wait_for!(has("[Other](./new.md#old)"));

    // Links that lead nowhere are problems. A setting can leave one out.
    open(cx, "new.md");
    end(cx);
    for ch in ["[", "g", "]", "(", "n", "o", ".", "m", "d"] {
        key(cx, ch);
    }
    wait_for!(|app: &Workbench, _: &App| {
        let found = problems(app, "new.md");
        found.len() == 1 && found[0].contains("no.md")
    });
    key(cx, "escape");
    draw(cx, "markdown-editing-problem");
    choose(
        cx,
        code_actions::FIX,
        "Exclude 'no.md' from link validation.",
    )(view, cx)
    .await;
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| problems(app, "new.md").is_empty());
    let settings = fs::read_to_string(root.join(".vscode/settings.json")).unwrap();
    assert!(settings.contains("\"no.md\""), "{settings}");

    // Everything that links to a file, from its menu.
    view.read_with(cx, |app, _| app.execute("markdown.findAllFileReferences"));
    wait_for!(
        |app: &Workbench, _: &App| app
            .peek
            .as_ref()
            .is_some_and(|peek| peek.places.list.len() == 2)
    );
    draw(cx, "markdown-editing-references");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.close_peek(w, cx))
        .unwrap();

    println!(
        "Verified Markdown links, pictures and files that are pasted, renamed definitions, links that follow a file, link checks and file references."
    );
}
