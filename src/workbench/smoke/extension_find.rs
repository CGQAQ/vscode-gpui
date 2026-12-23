//! Find in the page of an extension, and web views that load again.
use super::*;
use crate::installed;
use details::{PageState, Section, find};
use gpui::{AsyncApp, Focusable as _};

const ID: &str = "local.pages";

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    launch.extensions.clear();
    let manifest = json!({
        "publisher":"local", "name":"pages", "displayName":"Pages", "version":"1.0.0",
        "engines":{"vscode":"*"}, "main":"./main.js", "activationEvents":["*"]
    });
    let filler = "Some more words about nothing.\n\n".repeat(60);
    let readme = format!(
        "# Pages\n\nA **needle** in a paragraph, and `needles` in code.\n\n\
         | Name | Use |\n| --- | --- |\n| Needle | sewing |\n\n{filler}The last NEEDLE.\n"
    );
    let main = r#"
const { commands, window, ViewColumn } = require('vscode');
exports.activate = context => {
  const out = window.createOutputChannel('Pages');
  context.subscriptions.push(out, commands.registerCommand('pages.open', () => {
    const page = window.createWebviewPanel('pages', 'Counter', ViewColumn.One, { enableScripts: true });
    page.webview.onDidReceiveMessage(count => out.appendLine(`loaded ${count}`));
    page.webview.html = `<h1 id="count"></h1><script>
      const api = acquireVsCodeApi();
      const count = (api.getState() || 0) + 1;
      api.setState(count);
      document.getElementById('count').textContent = 'Loaded ' + count;
      api.postMessage(count);
    </script>`;
  }));
};
"#;
    let file = root.with_file_name("pages.vsix");
    let mut zip = ZipWriter::new(fs::File::create(&file).unwrap());
    for (name, text) in [
        ("package.json", manifest.to_string().as_str()),
        ("README.md", &readme),
        ("CHANGELOG.md", "# Changes\n\n## 1.0.0\n\n- First needle.\n"),
        ("main.js", main),
    ] {
        zip.start_file(format!("extension/{name}"), SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let dir = installed::for_workspace(root).unwrap();
    installed::stage(&file, &dir).unwrap().install().unwrap();
}

fn page(app: &Workbench) -> &details::ExtensionPage {
    let Some(Tab::Extension(page)) = app.tabs.get(app.active) else {
        panic!("No page of an extension");
    };
    page
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for press in keys {
            key(cx, press);
        }
        draw(cx, "");
    };
    // The match that the page is at, and whether the field has the keyboard.
    let state = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let find = page(app).shown_find()?;
                let focused = find.query.focus_handle(cx).is_focused(w);
                Some((find.current(), focused))
            })
            .unwrap()
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded(ID));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.preview_local(ID, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| matches!(page(app).state, PageState::Ready { .. }));
    draw(cx, "");
    let text = view.read_with(cx, |app, cx| {
        let PageState::Ready { readme, .. } = &page(app).state else {
            unreachable!()
        };
        let text = readme.as_ref().unwrap().read(cx).rendered_text();
        text.as_str().to_lowercase()
    });
    let hits: Vec<_> = text.match_indices("needle").map(|(at, _)| at).collect();
    assert_eq!(hits.len(), 4, "{text}");

    // The keys, from the page into the field and back.
    write(cx, &["cmd-f"]);
    assert_eq!(state(cx), Some((None, true)));
    write(cx, &["n", "e", "e", "d", "l", "e"]);
    assert_eq!(state(cx), Some((Some(hits[0]), true)));
    draw(cx, "extension-find");
    for (press, hit) in [
        ("enter", 1),
        ("enter", 2),
        ("shift-enter", 1),
        ("shift-enter", 0),
        ("shift-enter", 3),
    ] {
        write(cx, &[press]);
        assert_eq!(state(cx), Some((Some(hits[hit]), true)), "{press}");
    }
    draw(cx, "");
    draw(cx, "extension-find-last");
    write(cx, &["enter"]);
    assert_eq!(state(cx), Some((Some(hits[0]), true)));
    write(cx, &["x"]);
    assert_eq!(state(cx), Some((None, true)));
    draw(cx, "extension-find-nothing");
    write(cx, &["escape"]);
    assert_eq!(state(cx), None);
    // The field comes back with its text, which a new one replaces.
    write(cx, &["cmd-f"]);
    let query = |app: &Workbench, cx: &App| {
        let find = page(app).shown_find().unwrap();
        find.query.read(cx).value().to_string()
    };
    view.read_with(cx, |app, cx| assert_eq!(query(app, cx), "needlex"));
    write(cx, &["n", "e", "e"]);
    view.read_with(cx, |app, cx| assert_eq!(query(app, cx), "nee"));
    assert_eq!(state(cx), Some((Some(hits[0]), true)));
    // It goes on from the match that it was at.
    write(cx, &["enter", "escape", "cmd-f"]);
    assert_eq!(state(cx), Some((None, true)));
    view.read_with(cx, |app, _| assert!(page(app).shown_find().unwrap().found));
    write(cx, &["enter"]);
    assert_eq!(state(cx), Some((Some(hits[1]), true)));

    // Another text has a search of its own.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.extension_section(Section::Changelog, w, cx)
        })
        .unwrap();
    assert_eq!(state(cx), None);
    wait_for!(|app: &Workbench, _: &App| matches!(
        &page(app).state,
        PageState::Ready {
            changelog: details::Changelog::Ready { .. },
            ..
        }
    ));
    write(cx, &["cmd-f", "n", "e", "e"]);
    assert!(matches!(state(cx), Some((Some(_), true))));
    draw(cx, "extension-find-changelog");
    command(cx, find::CLOSE);
    assert_eq!(state(cx), None);
    // Nothing to search here.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.extension_section(Section::Info, w, cx))
        .unwrap();
    write(cx, &["cmd-f"]);
    assert_eq!(state(cx), None);

    // A page loads again and still knows what it has saved.
    #[cfg(any(windows, target_os = "macos"))]
    {
        fn loaded(app: &Workbench, count: usize) -> bool {
            let mut channels = app.channels.items.values();
            channels.any(|channel| {
                channel.label == "Pages" && channel.text().contains(&format!("loaded {count}\n"))
            })
        }
        view.read_with(cx, |app, _| app.execute("pages.open"));
        wait_for!(|app: &Workbench, _: &App| loaded(app, 1));
        command(cx, page_reload::RELOAD);
        wait_for!(|app: &Workbench, _: &App| loaded(app, 2));
    }
    println!(
        "Verified find in the README and changelog of an extension, its keys, and web views that load again with their state."
    );
}
