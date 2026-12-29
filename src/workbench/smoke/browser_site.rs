//! What a browser tab keeps for each site: its size, storage and permissions.
//! Also find, downloads, and files that load again when they change.
use super::*;
use browser_tab_probe::{count, into_page, page, painted, shows, state};
use gpui::AsyncApp;
use std::{
    io::{Read, Write},
    net::TcpListener,
};

const WORDS: &str = r#"<!doctype html><title>Words</title>
<p>needle one, needle two</p><p>Needle three</p><p>four needles</p>"#;
/// Each click asks once and says how it went.
const ASK: &str = r#"<!doctype html><title>Ask</title>
<style>body{margin:0} button{position:absolute;left:0;top:0;width:300px;height:50px}</style>
<button onclick="Notification.requestPermission().then(state => document.title = state + ' ' + ++count)">Ask</button>
<script>let count = 0;</script>"#;
/// A browser without a window shows no notifications.
const ASK_DRAWN: &str = r#"<!doctype html><title>Ask</title>
<style>body{margin:0} button{position:absolute;left:0;top:0;width:300px;height:50px}</style>
<button>Ask</button>
<script>
let count = 0;
document.querySelector('button').onclick = async () => {
  await navigator.clipboard.readText().catch(() => {});
  const { state } = await navigator.permissions.query({ name: 'clipboard-read' });
  document.title = state + ' ' + ++count;
};
</script>"#;

/// Serves the pages of this check to this computer only.
fn server() -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut asked = [0; 4096];
                let count = stream.read(&mut asked).unwrap_or(0);
                let asked = String::from_utf8_lossy(&asked[..count]).into_owned();
                let path = asked.split(' ').nth(1).unwrap_or("");
                let kept = asked.contains("kept=yes");
                let (more, body) = match path {
                    "/words" => ("", WORDS.to_owned()),
                    "/ask" if crate::webview::draws() => ("", ASK_DRAWN.to_owned()),
                    "/ask" => ("", ASK.to_owned()),
                    "/keep" => (
                        "Set-Cookie: kept=yes; Max-Age=600\r\n",
                        "<title>Keeps</title>".to_owned(),
                    ),
                    "/kept" => ("", format!("<title>Kept {kept}</title>")),
                    "/notes" => (
                        "Content-Disposition: attachment; filename=\"site notes.txt\"\r\n",
                        "notes".to_owned(),
                    ),
                    _ => ("", "<title>Other</title>".to_owned()),
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n{more}Cache-Control: no-store\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body.as_bytes());
            });
        }
    });
    base
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("site");
    fs::create_dir_all(&base).unwrap();
    let file = base.join("page.html");
    fs::write(&file, "<title>First</title>").unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: true,
        files: vec![file.into()],
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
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
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    // For keys after a wait.
    let press = |cx: &mut AsyncApp, name: &'static str| {
        into_page(view, cx);
        key(cx, name);
    };
    let go = |cx: &mut AsyncApp, url: &str| {
        let url = url.to_owned();
        press(cx, "cmd-l");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let field = page(app).address.clone();
                assert!(field.focus_handle(cx).is_focused(w), "no keyboard");
                field.update(cx, |field, cx| field.replace_all(url, w, cx));
            })
            .unwrap();
        draw(cx, "");
        key(cx, "enter");
    };
    let click = async |cx: &mut AsyncApp| {
        painted(view, cx).await;
        for kind in ["mousePressed", "mouseReleased"] {
            let event = json!({"type":kind,"x":20,"y":10,"button":"left","clickCount":1});
            let sent = view.read_with(cx, |app, _| {
                page(app)
                    .browser
                    .devtools("Input.dispatchMouseEvent", event)
            });
            sent.await.unwrap();
        }
    };
    let measure = async |cx: &mut AsyncApp| {
        let query = json!({"expression":"devicePixelRatio"});
        let ratio = view.read_with(cx, |app, _| {
            page(app).browser.devtools("Runtime.evaluate", query)
        });
        ratio.await.unwrap()["result"]["value"].as_f64().unwrap()
    };
    let zoom = |cx: &mut AsyncApp| view.read_with(cx, |app, _| page(app).size());
    let answer = |cx: &mut AsyncApp, button: usize| {
        view.update(cx, |app, _| app.answer_pages(button));
    };
    let asked = |cx: &mut AsyncApp| view.update(cx, |app, _| app.page_questions());

    let (base, other) = (server(), server());
    let host = base.trim_start_matches("http://").to_owned();
    let at = |path: &str| format!("{base}{path}");

    // A site keeps its size, and all others have the usual one.
    run(cx, browsers::OPEN);
    go(cx, &at("/words"));
    wait_for!(shows("Words"));
    let usual = measure(cx).await;
    assert_eq!(zoom(cx), "100%");
    press(cx, "cmd-=");
    assert_eq!(zoom(cx), "110%");
    draw(cx, "browser-zoom");
    // The page hears of its new size a moment later.
    let mut larger = 1.;
    for _ in 0..100 {
        larger = measure(cx).await / usual;
        if larger != 1. {
            break;
        }
        let pause = Duration::from_millis(20);
        cx.background_executor().timer(pause).await;
    }
    assert!((larger - 1.1).abs() < 0.02, "{larger}");
    press(cx, "cmd--");
    press(cx, "cmd--");
    assert_eq!(zoom(cx), "90%");
    run(cx, browsers::DUPLICATE);
    wait_for!(shows("Words"));
    assert_eq!(zoom(cx), "90%");
    go(cx, &format!("{other}/words"));
    let host_now = other.trim_start_matches("http://").to_owned();
    wait_for!(
        |app: &Workbench, _: &App| page(app).url.contains(&host_now) && !page(app).loads_now()
    );
    assert_eq!(zoom(cx), "100%");
    set(cx, "workbench.browser.pageZoom", json!("150%"));
    assert_eq!(zoom(cx), "150%");
    press(cx, "cmd-w");
    assert_eq!(zoom(cx), "90%", "a site keeps its own size");
    run(cx, browsers::ZOOM_RESET);
    assert_eq!(zoom(cx), "150%");
    set(cx, "workbench.browser.pageZoom", json!("Match Window"));
    assert_eq!(zoom(cx), "100%");

    // Find counts matches and goes from one to the next.
    press(cx, "cmd-f");
    wait_for!(|app: &Workbench, _: &App| page(app).found().is_some());
    let search = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let field = page(app).find_field().unwrap();
                assert!(field.focus_handle(cx).is_focused(w), "no keyboard");
                field.update(cx, |field, cx| field.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let found = |at: usize, all: usize| {
        move |app: &Workbench, _: &App| page(app).found() == Some((at, all))
    };
    search(cx, "needle");
    wait_for!(found(1, 4));
    key(cx, "enter");
    wait_for!(found(2, 4));
    key(cx, "shift-enter");
    wait_for!(found(1, 4));
    draw(cx, "browser-find");
    view.read_with(cx, |app, _| {
        let facts = |app: &Workbench| page(app).found().is_some();
        assert!(facts(app));
    });
    search(cx, "nothing like it");
    wait_for!(found(0, 0));
    draw(cx, "browser-find-none");
    key(cx, "escape");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let page = page(app);
            assert_eq!(page.found(), None);
            assert!(page.browser.focus_handle(cx).is_focused(w));
        })
        .unwrap();

    // Sites get nothing without a question.
    go(cx, &at("/ask"));
    wait_for!(shows("Ask"));
    answer(cx, 2);
    click(cx).await;
    wait_for!(|app: &Workbench, _: &App| page(app).title.ends_with(" 1"));
    let (right, rights) = match crate::webview::draws() {
        true => ("Clipboard", 5),
        false => ("Notifications", 6),
    };
    let question = format!("{host} wants access to {right}");
    assert_eq!(asked(cx), std::slice::from_ref(&question));
    click(cx).await;
    wait_for!(|app: &Workbench, _: &App| page(app).title.ends_with(" 2"));
    assert_eq!(asked(cx), [""; 0], "it was dismissed");
    run(cx, browsers::RELOAD);
    wait_for!(shows("Ask"));
    answer(cx, 1);
    click(cx).await;
    wait_for!(shows("denied 1"));
    assert_eq!(asked(cx), std::slice::from_ref(&question));
    run(cx, browsers::RELOAD);
    wait_for!(shows("Ask"));
    click(cx).await;
    wait_for!(shows("denied 1"));
    assert_eq!(asked(cx), [""; 0], "it was blocked");
    // The list changes that.
    run(cx, browsers::RIGHTS);
    let rows = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let rows = app.choices.iter();
            let rows = rows.map(|row| format!("{}: {}", row.title, row.detail));
            rows.collect::<Vec<_>>()
        })
    };
    let last = |cx: &mut AsyncApp| rows(cx).pop().unwrap();
    assert_eq!(rows(cx).len(), rights);
    assert!(
        last(cx).starts_with(&format!("{right}: Blocked")),
        "{}",
        last(cx)
    );
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.press_quick_button(rights - 1, quick_access::Button::Allow, w, cx);
        })
        .unwrap();
    assert!(
        last(cx).starts_with(&format!("{right}: Allowed")),
        "{}",
        last(cx)
    );
    draw(cx, "browser-permissions");
    key(cx, "enter");
    run(cx, browsers::RELOAD);
    wait_for!(shows("Ask"));
    click(cx).await;
    wait_for!(shows("granted 1"));
    assert_eq!(asked(cx), [""; 0]);

    // A file is saved after a question, or not at all.
    answer(cx, 1);
    go(cx, &at("/notes"));
    let question = format!("Do you want to save site notes.txt (5B) from {host}?");
    wait_for!(|app: &Workbench, _: &App| app.asked_pages() == 1);
    assert_eq!(asked(cx), std::slice::from_ref(&question));
    let saved = settings::profile().unwrap().join("site notes.txt");
    answer(cx, 0);
    go(cx, &at("/notes"));
    wait_for!(|app: &Workbench, _: &App| app.asked_pages() == 1);
    wait_for!(|_: &Workbench, _: &App| fs::read(&saved).is_ok_and(|text| text == b"notes"));
    assert_eq!(asked(cx), [question]);

    // Each kind of storage has its own cookies.
    macro_rules! kept {
        ($expected:expr) => {
            go(cx, &at("/kept"));
            wait_for!(shows($expected));
        };
    }
    go(cx, &at("/keep"));
    wait_for!(shows("Keeps"));
    kept!("Kept true");
    set(cx, "workbench.browser.dataStorage", json!("workspace"));
    run(cx, browsers::NEW);
    kept!("Kept false");
    view.read_with(cx, |app, _| assert_eq!(app.browser_storage(), "workspace"));
    set(cx, "workbench.browser.dataStorage", json!("ephemeral"));
    run(cx, browsers::NEW);
    go(cx, &at("/keep"));
    wait_for!(shows("Keeps"));
    run(cx, browsers::DUPLICATE);
    wait_for!(shows("Keeps"));
    kept!("Kept true");
    run(cx, browsers::NEW);
    kept!("Kept false");
    run(cx, browsers::HISTORY);
    assert_eq!(
        rows(cx).len(),
        1,
        "private tabs have histories of their own"
    );
    key(cx, "escape");
    draw(cx, "browser-private");
    for _ in 0..4 {
        press(cx, "cmd-w");
    }
    view.read_with(cx, |app, _| {
        assert_eq!((count(app), app.browser_storage()), (1, "global"));
    });
    kept!("Kept true");
    run(cx, browsers::CLEAR_GLOBAL);
    wait_for!(|app: &Workbench, _: &App| !app.clears_storage());
    kept!("Kept false");
    // The decisions about sites went too.
    go(cx, &at("/ask"));
    wait_for!(shows("Ask"));
    answer(cx, 1);
    click(cx).await;
    wait_for!(shows("denied 1"));
    assert_eq!(asked(cx).len(), 1);
    run(cx, browsers::CLOSE_ALL);

    // The page of a file follows it, unless someone turns that off.
    let file = view.read_with(cx, |app, _| app.workspace.root.join("page.html"));
    run(cx, browsers::OPEN_FILE);
    wait_for!(shows("First"));
    let pause = Duration::from_millis(700);
    cx.background_executor().timer(pause).await;
    fs::write(&file, "<title>Second, longer</title>").unwrap();
    wait_for!(shows("Second, longer"));
    run(cx, browsers::FOLLOW);
    fs::write(&file, "<title>Third</title>").unwrap();
    cx.background_executor().timer(2 * pause).await;
    view.read_with(cx, |app, _| assert_eq!(page(app).title, "Second, longer"));
    draw(cx, "browser-still");
    run(cx, browsers::RELOAD);
    wait_for!(shows("Third"));
    println!(
        "Verified sizes, find, permissions, downloads, storage and automatic reload of browser tabs."
    );
}
