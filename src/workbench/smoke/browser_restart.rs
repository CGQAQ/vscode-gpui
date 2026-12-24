//! Browser tabs after a restart. Only the pages in front load, and the others
//! wait until someone looks at them.
use super::*;
use browser_tab_probe::{count, into_page, page, shows, state};
use gpui::AsyncApp;
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
};

/// A red dot.
const ICON: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAYAAACNbyblAAAAHElEQVQI12P4//8/w38GIAXDIBKE0DHxgljNBAAO9TXL0Y4OHwAAAABJRU5ErkJggg==";

type Asked = Arc<Mutex<Vec<String>>>;

/// Serves the pages of this check to this computer only, and notes each one.
fn server(asked: Asked) -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let asked = asked.clone();
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut head = [0; 4096];
                let count = stream.read(&mut head).unwrap_or(0);
                let head = String::from_utf8_lossy(&head[..count]).into_owned();
                let path = head.split(' ').nth(1).unwrap_or("");
                asked.lock().unwrap().push(path.to_owned());
                let more = match path {
                    "/keep" => "Set-Cookie: kept=yes; Max-Age=600\r\n",
                    _ => "",
                };
                let title = match path {
                    "/kept" => format!("Kept {}", head.contains("kept=yes")),
                    path => format!("Page {}", path.trim_start_matches('/')),
                };
                let body = format!(
                    "<!doctype html><link rel=icon href=\"{ICON}\"><title>{title}</title><h1>{title}</h1>"
                );
                let answer = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n{more}Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(answer.as_bytes());
            });
        }
    });
    base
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
    let go = |cx: &mut AsyncApp, url: String| {
        into_page(view, cx);
        key(cx, "cmd-l");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let field = page(app).address.clone();
                field.update(cx, |field, cx| field.replace_all(url, w, cx));
            })
            .unwrap();
        draw(cx, "");
        key(cx, "enter");
    };
    // The titles of all browser tabs, with a mark for those that sleep.
    let tabs = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let pages = app.tabs.iter().filter_map(|tab| match tab {
                Tab::Browser(page) => Some(page),
                _ => None,
            });
            let named = |page: &browsers::Page| match page.browser.sleeps() {
                true => format!("{} asleep", page.title),
                false => page.title.clone(),
            };
            pages.map(|page| named(page)).collect::<Vec<_>>()
        })
    };
    let show = |cx: &mut AsyncApp, title: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.tabs.iter().position(|tab| tab.title() == title);
                app.activate(ix.unwrap_or_else(|| panic!("{title}")), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let restart = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.restart_editors(w, cx))
            .unwrap();
    };

    let asked = Asked::default();
    let base = server(asked.clone());
    let at = |path: &str| format!("{base}{path}");
    let visits = |path: &str| {
        asked
            .lock()
            .unwrap()
            .iter()
            .filter(|one| *one == path)
            .count()
    };

    // Three pages in one group, a page beside them, and the page of a file.
    run(cx, browsers::OPEN);
    go(cx, at("/one"));
    wait_for!(shows("Page one"));
    run(cx, browsers::NEW);
    go(cx, at("/two"));
    wait_for!(shows("Page two"));
    let file = view.read_with(cx, |app, _| app.workspace.root.join("page.html"));
    fs::write(&file, "<title>A file</title>").unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_browser_file(&file, Default::default(), w, cx)
                .unwrap();
        })
        .unwrap();
    wait_for!(shows("A file"));
    set(cx, "workbench.browser.newTabPlacement", json!("sideGroup"));
    run(cx, browsers::OPEN);
    go(cx, at("/side"));
    wait_for!(shows("Page side"));
    show(cx, "Page two");
    wait_for!(|app: &Workbench, _: &App| {
        let mut tabs = app.tabs.iter();
        tabs.all(|tab| !matches!(tab, Tab::Browser(page) if page.icon().is_none() && page.file.is_none()))
    });
    assert_eq!(tabs(cx), ["Page one", "Page two", "A file", "Page side"]);
    assert_eq!((visits("/one"), visits("/two"), visits("/side")), (1, 1, 1));

    // The pages in front of both groups load, and only they.
    restart(cx);
    let all = [
        "Page one asleep",
        "Page two asleep",
        "A file asleep",
        "Page side asleep",
    ];
    assert_eq!(tabs(cx), all);
    wait_for!(shows("Page two"));
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs.iter().any(|tab| matches!(tab, Tab::Browser(page) if page.title == "Page side" && page.loads() > 0))
    });
    let some = ["Page one asleep", "Page two", "A file asleep", "Page side"];
    assert_eq!(tabs(cx), some);
    assert_eq!((visits("/one"), visits("/two"), visits("/side")), (1, 2, 2));
    view.read_with(cx, |app, _| {
        assert_eq!((count(app), app.groups.len()), (4, 2));
        for tab in &app.tabs {
            if let Tab::Browser(page) = tab
                && page.file.is_none()
            {
                assert!(page.icon().is_some(), "{} has no icon", page.title);
            }
        }
    });
    draw(cx, "browser-restart-front");
    // Another restart doesn't lose what never woke up.
    restart(cx);
    wait_for!(shows("Page two"));
    assert_eq!(visits("/one"), 1);
    show(cx, "Page one");
    wait_for!(shows("Page one"));
    assert_eq!(visits("/one"), 2);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let page = page(app);
            assert_eq!(page.address.read(cx).value().as_str(), page.url);
            assert!(page.browser.focus_handle(cx).is_focused(w));
        })
        .unwrap();

    // A file that is gone says so, and Reload finds it again.
    fs::remove_file(&file).unwrap();
    show(cx, "A file");
    wait_for!(|app: &Workbench, _: &App| page(app).failed() == Some("ERR_FILE_NOT_FOUND"));
    draw(cx, "browser-restart-missing");
    fs::write(&file, "<title>A new file</title>").unwrap();
    run(cx, browsers::RELOAD);
    wait_for!(shows("A new file"));

    // A closed tab comes back too.
    show(cx, "Page two");
    let before = tabs(cx).len();
    run(cx, "close");
    assert_eq!(tabs(cx).len(), before - 1);
    run(cx, "reopenClosed");
    wait_for!(shows("Page two"));
    assert_eq!(tabs(cx).len(), before);

    // Private tabs lose what they stored, and still share a storage.
    run(cx, browsers::CLOSE_ALL);
    set(cx, "workbench.browser.dataStorage", json!("ephemeral"));
    run(cx, browsers::OPEN);
    go(cx, at("/keep"));
    wait_for!(shows("Page keep"));
    run(cx, browsers::DUPLICATE);
    go(cx, at("/kept"));
    wait_for!(shows("Kept true"));
    set(cx, "workbench.browser.dataStorage", json!("default"));
    restart(cx);
    wait_for!(shows("Kept false"));
    show(cx, "Page keep");
    wait_for!(shows("Page keep"));
    view.read_with(cx, |app, _| assert_eq!(app.browser_storage(), "ephemeral"));
    show(cx, "Kept false");
    run(cx, browsers::RELOAD);
    wait_for!(shows("Kept true"));
    draw(cx, "browser-restart-private");
    run(cx, browsers::CLOSE_ALL);
    println!(
        "Verified browser tabs after a restart, of which only those in front load, a file that is gone and private tabs."
    );
}
