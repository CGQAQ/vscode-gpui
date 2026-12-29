//! Keys while a page has the keyboard: the page sees them first, and the
//! workbench runs its shortcuts, those of the user and of extensions. With
//! WebView2 they arrive as if someone pressed them.
use super::*;
use crate::{installed, webview};
use browser_tab_probe::{into_page, page, painted, shows, state};
use gpui::AsyncApp;
use std::{io::Read, net::TcpListener};

const ID: &str = "local.keys";
const MAIN: &str = r#"
const { commands, window, ViewColumn } = require('vscode');
const { writeFileSync } = require('fs');
exports.activate = context => {
  const ran = [];
  context.subscriptions.push(
    commands.registerCommand('keys.note', text => {
      ran.push(text ?? 'own');
      writeFileSync(RAN, ran.join(', '));
    }),
    commands.registerCommand('keys.open', () => {
      const page = window.createWebviewPanel('keys', 'Keys', ViewColumn.One, { enableScripts: true });
      page.webview.html = `<!doctype html><input autofocus><script>PAGE</script>`;
    }),
  );
};
"#;
/// F6 is prevented, and F7 doesn't get to the end of its way.
const PAGE: &str = "
    window.heard = [];
    document.addEventListener('keydown', event => {
        heard.push(event.key);
        document.title = heard.join(' ');
        if (event.key === 'F6') event.preventDefault();
        if (event.key === 'F7') event.stopPropagation();
    });";

fn server() -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = stream.read(&mut [0; 4096]);
            let page = format!("<title>None</title><input autofocus><script>{PAGE}</script>");
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                page.len()
            );
            let _ = stream.write_all((head + &page).as_bytes());
        }
    });
    format!("http://127.0.0.1:{port}/")
}

/// Where the extension writes what ran.
fn ran(root: &Path) -> PathBuf {
    root.with_file_name("ran.txt")
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    webview::AT_ONCE.set(false);
    launch.extensions.clear();
    let manifest = json!({
        "publisher":"local", "name":"keys", "displayName":"Keys", "version":"1.0.0",
        "engines":{"vscode":"*"}, "main":"./main.js", "activationEvents":["*"],
        "contributes":{
            "commands":[{"command":"keys.open", "title":"Keys: Open"}, {"command":"keys.note", "title":"Keys: Note"}],
            "keybindings":[{"command":"keys.note", "key":"f10"}],
        }
    });
    let file = root.with_file_name("keys.vsix");
    let mut zip = ZipWriter::new(fs::File::create(&file).unwrap());
    for (name, text) in [
        ("package.json", manifest.to_string()),
        (
            "main.js",
            MAIN.replace("PAGE", PAGE)
                .replace("RAN", &json!(ran(root)).to_string()),
        ),
    ] {
        zip.start_file(format!("extension/{name}"), SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let dir = installed::for_workspace(root).unwrap();
    installed::stage(&file, &dir).unwrap().install().unwrap();
}

#[cfg(windows)]
fn child(app: &Workbench) -> &webview::Child {
    let child = match &app.tabs[app.active] {
        Tab::Browser(page) => page.browser.native(),
        tab => tab.pane().unwrap().panel.native(),
    };
    child.unwrap()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            for _ in 0..200 {
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(50);
                cx.background_executor().timer(pause).await;
            }
            view.read_with(cx, |app, cx| {
                let reached = ($condition)(app, cx);
                assert!(reached, "{}: {}", stringify!($condition), state(app));
            });
            draw(cx, "");
        }};
    }
    let native = cfg!(windows) && !webview::shows_files();
    // Keys of WebView2 don't come from the window.
    let press = |cx: &mut AsyncApp, name: &'static str| {
        #[cfg(windows)]
        if native {
            let code = 0x6f + name[1..].parse::<u16>().unwrap();
            view.read_with(cx, |app, _| child(app).press(code)).unwrap();
            return;
        }
        key(cx, name);
    };
    let has_keyboard = |app: &Workbench, _: &App| {
        #[cfg(windows)]
        if native {
            return child(app).take_keyboard();
        }
        let _ = app;
        true
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(ID));
    let note = |keys: &str| json!({"key": keys, "command": "keys.note", "args": keys});
    let rules = json!([
        note("f5"),
        note("f6"),
        note("f7"),
        note("f8 x"),
        note("f9"),
        note("ctrl+alt+9"),
        {"key": "f12", "command": "workbench.action.quickOpen"},
    ]);
    let file = settings::profile().unwrap().join("keybindings.json");
    fs::write(file, rules.to_string()).unwrap();
    let pause = |cx: &AsyncApp| cx.background_executor().timer(Duration::from_millis(50));
    wait_for!(|app: &Workbench, _: &App| app.contributions.has_user_keys());
    let file = ran(root);
    let ran = || fs::read_to_string(&file).unwrap_or_default();
    let runs = async |cx: &mut AsyncApp, expected: &str| {
        for _ in 0..100 {
            if ran() == expected {
                break;
            }
            pause(cx).await;
        }
        assert_eq!(ran(), expected);
    };

    // A page of an extension sees a key that also runs something. It can keep
    // it for itself.
    view.read_with(cx, |app, _| app.execute("keys.open"));
    wait_for!(|app: &Workbench, _: &App| matches!(app.tabs.get(app.active), Some(Tab::Web(_))));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let focus = app.tabs[app.active].pane().unwrap().panel.focus_handle(cx);
            w.focus(&focus, cx);
        })
        .unwrap();
    let own = markdown_preview_probe::Page {
        view,
        id: view.read_with(cx, |app, _| app.tabs[app.active].pane().unwrap().id.clone()),
    };
    let heard = async |cx: &mut AsyncApp, keys: &[&str]| {
        for _ in 0..100 {
            if own.ask(cx, "window.heard").await == json!(keys) {
                return;
            }
            pause(cx).await;
        }
        assert_eq!(own.ask(cx, "window.heard").await, json!(keys));
    };
    // Chromium drops keys until a page is there to see.
    own.until(cx, "performance.getEntriesByType('paint').length > 0")
        .await;
    heard(cx, &[]).await;
    wait_for!(has_keyboard);
    press(cx, "f9");
    runs(cx, "f9").await;
    press(cx, "f7");
    press(cx, "f6");
    runs(cx, "f9, f6").await;
    press(cx, "f10");
    runs(cx, "f9, f6, own").await;
    heard(cx, &["F9", "F7", "F6", "F10"]).await;
    // The second key of a shortcut can be a letter. The page doesn't get it.
    press(cx, "f8");
    wait_for!(|app: &Workbench, _: &App| app.contributions.has_pending());
    draw(cx, "page-keys-chord");
    heard(cx, &["F9", "F7", "F6", "F10", "F8"]).await;
    key(cx, "x");
    runs(cx, "f9, f6, own, f8 x").await;
    heard(cx, &["F9", "F7", "F6", "F10", "F8"]).await;
    wait_for!(|app: &Workbench, _: &App| !app.contributions.has_pending());
    wait_for!(has_keyboard);
    press(cx, "f5");
    runs(cx, "f9, f6, own, f8 x, f5").await;
    heard(cx, &["F9", "F7", "F6", "F10", "F8", "F5"]).await;
    if !native {
        key(cx, "ctrl-alt-9");
        runs(cx, "f9, f6, own, f8 x, f5, ctrl+alt+9").await;
    }
    // The workbench can take the keyboard for good.
    press(cx, "f12");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    key(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());

    // A page of the web keeps what it prevents, too.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(browsers::OPEN), w, cx))
        .unwrap();
    draw(cx, "");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let field = page(app).address.clone();
            field.update(cx, |field, cx| field.replace_all(server(), w, cx));
        })
        .unwrap();
    draw(cx, "");
    key(cx, "enter");
    wait_for!(shows("None"));
    painted(view, cx).await;
    into_page(view, cx);
    draw(cx, "");
    wait_for!(has_keyboard);
    let before = ran();
    press(cx, "f6");
    press(cx, "f7");
    press(cx, "f9");
    wait_for!(shows("F6 F7 F9"));
    runs(cx, &format!("{before}, f9")).await;
    println!(
        "Verified that pages see keys first, and that shortcuts of the app, of the user and of extensions work in them."
    );
}
