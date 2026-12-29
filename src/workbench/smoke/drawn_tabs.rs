//! Browser tabs that an installed browser draws, as on Linux: messages of
//! pages, names with passwords, frames of other sites, keys and clicks through
//! the window, and what stays when the last tab closes.
use super::*;
use crate::webview;
use browser_tab_probe::{count, into_page, page, painted, shows, state};
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    NavigationDirection, PlatformInput, point,
};
use std::{
    io::{Read, Write},
    net::TcpListener,
};

const LOOK: &str = "<style>body{margin:0} body>*{position:absolute;box-sizing:border-box;left:0;width:300px;height:40px}</style>";
const TALK: &str = r#"
<button style="top:0" onclick="alert('Hello'); document.title = 'said'">Say</button>
<button style="top:50px" onclick="document.title = 'sure ' + confirm('Sure?')">Ask</button>
<button style="top:100px" onclick="document.title = 'name ' + prompt('Your name?', 'Ada')">Name</button>
<button style="top:150px" onclick="onbeforeunload = event => event.preventDefault(); document.title = 'stays'">Stay</button>
<a style="top:200px" href="/other">Another page</a>
<div style="top:300px; height:1000px; background: rgb(10, 200, 30)"></div>"#;
const FRAME: &str = r#"<title>Frame</title>
<input style="top:0" oninput="top.postMessage(value, '*')">
<button style="top:50px" onclick="top.postMessage('sure ' + confirm('Frame?'), '*')">Ask</button>
<a style="top:100px" href="/other" target="_blank">Another page</a>"#;
const NOTES: &str = r#"<script>
const heard = [Notification.permission];
Notification.requestPermission().then(() => {
    const told = new Notification('Built', { body: 'No errors' });
    for (const type of ['click', 'close']) told['on' + type] = () => {
        heard.push(type);
        document.title = heard.join(' ');
    };
});
</script>"#;

/// Serves the pages of this check to this computer only.
fn server() -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut asked = [0; 4096];
                let count = stream.read(&mut asked).unwrap_or(0);
                let asked = String::from_utf8_lossy(&asked[..count]).into_owned();
                let path = asked.split(' ').nth(1).unwrap_or("");
                // "me:right" in Base64.
                let signed = asked.contains("Basic bWU6cmlnaHQ=");
                let kept = asked.contains("kept=yes");
                let page = |title: &str, body: &str| format!("<title>{title}</title>{LOOK}{body}");
                let (state, more, body) = match path {
                    "/talk" => ("200 OK", "", page("Talk", TALK)),
                    "/frame" => ("200 OK", "", page("Frame", FRAME)),
                    "/host" => {
                        let frame = format!(
                            "<iframe style='top:20px;height:200px;border:0' src='http://localhost:{port}/frame'></iframe>
                            <script>addEventListener('message', event => document.title = event.data)</script>"
                        );
                        ("200 OK", "", page("Host", &frame))
                    }
                    "/notes" => ("200 OK", "", page("Notes", NOTES)),
                    "/keep" => (
                        "200 OK",
                        "Set-Cookie: kept=yes; Max-Age=600\r\n",
                        page("Keeps", ""),
                    ),
                    "/kept" => ("200 OK", "", page(&format!("Kept {kept}"), "")),
                    "/members" if signed => ("200 OK", "", page("Members", "")),
                    "/members" => (
                        "401 Unauthorized",
                        "WWW-Authenticate: Basic realm=\"Members\"\r\n",
                        page("Refused", ""),
                    ),
                    _ => ("200 OK", "", page("Other", "")),
                };
                let head = format!(
                    "HTTP/1.1 {state}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n{more}Cache-Control: no-store\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all((head + &body).as_bytes());
            });
        }
    });
    format!("http://127.0.0.1:{port}")
}

pub(super) fn launch(root: &Path) -> Launch {
    #[cfg(windows)]
    webview::INSTEAD.set(true);
    browser_site_probe::launch(root)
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
    let go = |cx: &mut AsyncApp, url: &str| {
        let url = url.to_owned();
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
    let answer = |cx: &mut AsyncApp, button: usize| {
        view.update(cx, |app, _| app.answer_pages(button));
    };
    let asked = |cx: &mut AsyncApp| view.update(cx, |app, _| app.page_questions());
    let window = view
        .downgrade()
        .update_in(cx, |_, w, _| w.window_handle())
        .unwrap();
    // A click as the system reports it to the window.
    let click = async |cx: &mut AsyncApp, y: f32, button: MouseButton, modifiers: Modifiers| {
        painted(view, cx).await;
        draw(cx, "");
        let position = view.read_with(cx, |app, _| page(app).browser.corner());
        let position = position + point(px(20.), px(y));
        let moved = MouseMoveEvent {
            position,
            ..Default::default()
        };
        let down = MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        };
        cx.update_window(window, |_, w, cx| {
            for event in [
                PlatformInput::MouseMove(moved),
                PlatformInput::MouseDown(down),
                PlatformInput::MouseUp(up),
            ] {
                w.dispatch_event(event, cx);
            }
        })
        .unwrap();
        draw(cx, "");
    };
    let left = async |cx: &mut AsyncApp, y: f32| {
        click(cx, y, MouseButton::Left, Modifiers::default()).await;
    };
    let base = server();
    let at = |path: &str| format!("{base}{path}");
    let host = base.trim_start_matches("http://");

    // The page waits for an answer to its messages.
    run(cx, browsers::OPEN);
    go(cx, &at("/talk"));
    wait_for!(shows("Talk"));
    left(cx, 20.).await;
    wait_for!(shows("said"));
    assert_eq!(asked(cx), [format!("{host} says")]);
    left(cx, 70.).await;
    wait_for!(shows("sure true"));
    answer(cx, 1);
    left(cx, 70.).await;
    wait_for!(shows("sure false"));
    assert_eq!(asked(cx).len(), 2);
    // Someone types a name, and takes the box away the second time.
    let boxed = |app: &Workbench, cx: &App| {
        app.picker.is_some() && app.query.read(cx).value().as_str() == "Ada"
    };
    left(cx, 120.).await;
    wait_for!(boxed);
    draw(cx, "drawn-tabs-prompt");
    for letter in ["end", "m"] {
        key(cx, letter);
    }
    key(cx, "enter");
    wait_for!(shows("name Adam"));
    left(cx, 120.).await;
    wait_for!(boxed);
    key(cx, "escape");
    wait_for!(shows("name null"));
    assert_eq!(asked(cx).len(), 2);
    // Enough of that: the page gets no more boxes until it loads again.
    answer(cx, 2);
    left(cx, 70.).await;
    wait_for!(shows("sure false"));
    assert_eq!(asked(cx).len(), 1);
    answer(cx, 0);
    left(cx, 20.).await;
    wait_for!(shows("said"));
    left(cx, 70.).await;
    wait_for!(shows("sure false"));
    assert_eq!(asked(cx), [""; 0]);

    // A page that has changes asks before it goes.
    run(cx, browsers::RELOAD);
    wait_for!(shows("Talk"));
    left(cx, 170.).await;
    wait_for!(shows("stays"));
    answer(cx, 1);
    go(cx, &at("/other"));
    wait_for!(|app: &Workbench, _: &App| app.asked_pages() == 1 && !page(app).loads_now());
    assert_eq!(asked(cx), ["Leave this page?"]);
    wait_for!(shows("stays"));
    // The browser drops an address that comes before it has closed its question.
    cx.background_executor()
        .timer(Duration::from_millis(500))
        .await;
    answer(cx, 0);
    go(cx, &at("/other"));
    wait_for!(shows("Other"));
    assert_eq!(asked(cx).len(), 1);

    // The mouse has buttons for the way back, and one that opens links behind.
    let back = MouseButton::Navigate(NavigationDirection::Back);
    click(cx, 20., back, Modifiers::default()).await;
    wait_for!(shows("Talk"));
    let forward = MouseButton::Navigate(NavigationDirection::Forward);
    click(cx, 20., forward, Modifiers::default()).await;
    wait_for!(shows("Other"));
    run(cx, browsers::BACK);
    wait_for!(shows("Talk"));
    click(cx, 220., MouseButton::Middle, Modifiers::default()).await;
    wait_for!(|app: &Workbench, _: &App| count(app) == 2);
    click(cx, 220., MouseButton::Left, Modifiers::control()).await;
    wait_for!(|app: &Workbench, _: &App| count(app) == 3);
    assert_eq!(view.read_with(cx, |app, _| page(app).title.clone()), "Talk");
    run(cx, browsers::CLOSE_ALL);
    run(cx, browsers::OPEN);

    // Frames of other sites run in another process. They get keys and clicks,
    // and say who they are.
    go(cx, &at("/host"));
    wait_for!(shows("Host"));
    cx.background_executor()
        .timer(Duration::from_millis(500))
        .await;
    left(cx, 40.).await;
    cx.background_executor()
        .timer(Duration::from_millis(200))
        .await;
    for letter in ["o", "k"] {
        key(cx, letter);
    }
    wait_for!(shows("ok"));
    left(cx, 90.).await;
    wait_for!(shows("sure true"));
    let other = host.replace("127.0.0.1", "localhost");
    assert_eq!(asked(cx), [format!("{other} says")]);
    view.update(cx, |app, _| app.forget_page_menu());
    click(cx, 140., MouseButton::Right, Modifiers::default()).await;
    wait_for!(|app: &Workbench, _: &App| app.page_menu_size().is_some_and(|size| size > 0));
    // Text goes there from the menu, too.
    let text = gpui::ClipboardItem::new_string("from the menu".into());
    cx.update(|cx| clipboard::put(text, cx));
    for entry in [4, 2] {
        view.update(cx, |app, _| app.forget_page_menu());
        click(cx, 40., MouseButton::Right, Modifiers::default()).await;
        wait_for!(|app: &Workbench, _: &App| app.page_menu_size() == Some(5));
        view.downgrade()
            .update_in(cx, |app, w, cx| app.choose_in_page_menu(entry, w, cx))
            .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
    }
    wait_for!(shows("from the menu"));
    draw(cx, "drawn-tabs-frame");
    left(cx, 140.).await;
    wait_for!(|app: &Workbench, _: &App| count(app) == 2);
    wait_for!(shows("Other"));
    run(cx, browsers::CLOSE_ALL);
    run(cx, browsers::OPEN);

    // A name and a password: first wrong ones, then the right ones.
    go(cx, &at("/members"));
    let asks = |field: &'static str| {
        move |app: &Workbench, cx: &App| {
            let masked = app.query.read(cx).presentation().is_masked();
            matches!(&app.picker, Some(Picker::Extension { placeholder: Some(text), .. })
                if text == field && masked == (field == "Password"))
        }
    };
    let first = [("Name", "me"), ("Password", "wrong")];
    let second = [("Name", "me"), ("Password", "right")];
    for (field, text) in first.into_iter().chain(second) {
        wait_for!(asks(field));
        for at in 0..text.len() {
            key(cx, &text[at..=at]);
        }
        draw(cx, "drawn-tabs-sign-in");
        key(cx, "enter");
    }
    wait_for!(shows("Members"));
    let secret = "The password goes there without encryption.";
    assert_eq!(
        asked(cx),
        [
            format!("Sign in to {host}. {secret}"),
            format!("Sign in to {host}. The last name or password was wrong. {secret}"),
        ]
    );
    // Without an answer the site says no.
    run(cx, browsers::CLOSE_ALL);
    let ended = |_: &Workbench, _: &App| webview::alive() == (0, 0);
    wait_for!(ended);
    run(cx, browsers::OPEN);
    go(cx, &at("/members"));
    wait_for!(asks("Name"));
    key(cx, "escape");
    wait_for!(shows("Refused"));

    // A site asks before it shows a notification, and hears of a click on it.
    answer(cx, 0);
    asked(cx);
    go(cx, &at("/notes"));
    wait_for!(shows("default click close"));
    let questions = asked(cx);
    assert_eq!(
        questions,
        [
            format!("{host} wants access to Notifications"),
            format!("Built: No errors\n{host}"),
        ]
    );
    // It knows the answer the next time.
    run(cx, browsers::RELOAD);
    wait_for!(shows("granted click close"));
    assert_eq!(asked(cx).len(), 1);

    // A browser that has ended keeps what sites stored, until someone clears
    // it. Open tabs load again then.
    go(cx, &at("/keep"));
    wait_for!(shows("Keeps"));
    run(cx, browsers::CLOSE_ALL);
    wait_for!(ended);
    run(cx, browsers::OPEN);
    go(cx, &at("/kept"));
    wait_for!(shows("Kept true"));
    run(cx, browsers::CLEAR_GLOBAL);
    wait_for!(shows("Kept false"));
    wait_for!(|app: &Workbench, _: &App| !app.clears_storage());
    run(cx, browsers::CLOSE_ALL);
    wait_for!(ended);
    println!(
        "Verified browser tabs that an installed browser draws: messages of pages, sign-ins, notifications, frames of other sites, clicks and keys through the window, and cookies that stay until someone clears them."
    );
}
