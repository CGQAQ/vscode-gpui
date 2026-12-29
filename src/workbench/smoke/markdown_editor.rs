//! The Markdown Editor as someone uses it: it opens by itself, writes to the
//! file, takes steps back, shows a diagram and zooms. Then the stand-in that
//! lets pages of WebKit take text.
use super::{markdown_preview_probe::Page, *};
use gpui::AsyncApp;

const NOTES: &str = "# Plan\n\nFirst words\n\n- [x] done\n- [ ] open\n\n\
    ```mermaid\nflowchart LR\n  a --> b\n```\n\nThe end\n";
const EDITOR: &str = "vscode.markdown.editor";

pub(super) fn prepare(root: &Path) {
    fs::create_dir_all(root.join(".vscode")).unwrap();
    let settings = json!({
        "workbench.editorAssociations": {"*.md": EDITOR},
        "markdown.editor.initialMode": "edit",
    });
    fs::write(root.join(".vscode/settings.json"), settings.to_string()).unwrap();
    fs::write(root.join("notes.md"), NOTES).unwrap();
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let path = root.join("notes.md");
    let run = |cx: &mut AsyncApp, id: &str| view.read_with(cx, |app, _| app.execute(id));
    let id = |app: &Workbench| -> Option<String> {
        let pane = app.tabs.get(app.active)?.pane()?;
        (pane.view_type.as_deref() == Some(EDITOR)).then(|| pane.id.clone())
    };
    #[cfg(drawn_pages)]
    let is_changed = |app: &Workbench, _: &App| app.has_changes(app.active);

    // The editor opens, with a diagram where its text is.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
        .unwrap();
    // The window answers the conditions of the editor when it draws itself.
    draw(cx, "");
    wait_until!(view, cx, |app: &Workbench, _: &App| id(app).is_some());
    let page = Page {
        view,
        id: view.read_with(cx, |app, _| id(app).unwrap()),
    };
    draw(cx, "");
    page.until(
        cx,
        "document.querySelector('.md-editor h1')?.textContent.includes('Plan') === true",
    )
    .await;
    page.until(
        cx,
        "[...document.querySelectorAll('iframe')].some(frame => \
            frame.contentDocument?.querySelector('main svg'))",
    )
    .await;
    draw(cx, "markdown-editor");
    #[cfg(drawn_pages)]
    {
        page.picture(cx, "markdown-editor-page").await;
        // What is typed goes into the file, and a step back takes it away.
        let words = "[...document.querySelectorAll('.md-editor p')].find(p => \
            p.textContent.includes('First'))";
        page.click(cx, words, 1).await;
        page.key(cx, "End", 35, None).await;
        for letter in [" ", "h", "e", "r", "e"] {
            let code = letter.to_uppercase().as_bytes()[0].into();
            page.key(cx, letter, code, Some(letter)).await;
        }
        wait_until!(view, cx, is_changed);
        run(cx, "workbench.action.files.save");
        wait_until!(view, cx, |app: &Workbench, cx: &App| {
            !is_changed(app, cx)
                && fs::read_to_string(&path).unwrap() == NOTES.replace("words", "words here")
        });
        page.key(cx, "z", 90, None).await;
        page.until(
            cx,
            "!document.querySelector('.md-editor').textContent.includes('here')",
        )
        .await;
        wait_until!(view, cx, is_changed);
        run(cx, "workbench.action.files.save");
        wait_until!(view, cx, |app: &Workbench, cx: &App| !is_changed(app, cx));
        assert_eq!(fs::read_to_string(&path).unwrap(), NOTES);
    }
    // Commands reach it from outside.
    let size = "document.querySelector('.md-editor h1').getBoundingClientRect().height";
    let before = page.ask(cx, size).await.as_f64().unwrap();
    run(cx, "markdown.editor.zoomIn");
    page.until(cx, &format!("{size} > {before}")).await;

    #[cfg(drawn_pages)]
    {
        const CONTEXT: &str = include_str!("../../../host/markdown/edit-context.js");
        let start = format!(
            "(() => {{ delete globalThis.EditContext; delete HTMLElement.prototype.editContext;
            {CONTEXT}
            const field = document.createElement('div');
            field.tabIndex = 0; field.id = 'field'; field.textContent = 'ab';
            field.style.cssText = 'position:fixed;inset:0;z-index:9999';
            document.body.append(field);
            const context = globalThis.context = new globalThis.EditContext({{ text: 'ab', selectionStart: 2, selectionEnd: 2 }});
            globalThis.told = [];
            context.addEventListener('textupdate', event =>
                told.push([event.updateRangeStart, event.updateRangeEnd, event.text]));
            field.editContext = context;
            field.focus();
            return field.editContext === context; }})()"
        );
        assert_eq!(page.ask(cx, &start).await, true);
        page.click(cx, "document.getElementById('field')", 1).await;
        page.key(cx, "c", 67, Some("c")).await;
        page.until(cx, "context.text === 'abc' && context.selectionStart === 3")
            .await;
        page.ask(cx, "context.updateSelection(1, 3)").await;
        page.key(cx, "x", 88, Some("x")).await;
        page.until(cx, "context.text === 'ax'").await;
        assert_eq!(
            page.ask(cx, "told").await,
            json!([[2, 2, "c"], [1, 3, "x"]])
        );
        assert_eq!(
            page.ask(cx, "document.activeElement.id").await,
            json!("field")
        );
    }
    println!(
        "Verified the Markdown Editor with typing, undo, saving, a diagram, commands and text for pages of WebKit."
    );
}
