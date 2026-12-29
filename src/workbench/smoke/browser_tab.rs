//! A browser tab in use: its address bar and lists, titles and icons, links
//! that open tabs, pages that fail, bad certificates and files.
use super::*;
use browsers::Page;
use gpui::AsyncApp;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    sync::atomic::AtomicUsize,
};

const MARKS: &str = "\u{202e}";

/// How often the server was asked for the script that pages keep.
static SCRIPTS: AtomicUsize = AtomicUsize::new(0);

fn start_page(near: &str) -> String {
    format!(
        r#"<!doctype html><meta charset="utf-8"><title>Start{MARKS} here</title>
<link rel="icon" href="/icon.png"><style>body{{margin:0}} body>*{{position:absolute;left:0;width:300px;height:50px}}</style>
<a style="top:0" target="_blank" href="/second">New tab</a>
<a style="top:60px" href="/second">Same tab</a>
<img style="top:120px" src="/icon.png">
<input style="top:180px" value="typed">
<button style="top:240px" onclick="window.close()">Close</button>
<script src="/kept.js"></script><script src="{near}"></script>
<script>window.open('/auto'); setTimeout(() => {{ window.open('/auto'); window.tried = true; }}, 200);</script>"#
    )
}

fn icon() -> Vec<u8> {
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbaImage::from_pixel(32, 32, image::Rgba([0x2a, 0xa1, 0x98, 0xff]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    png.into_inner()
}

/// Serves the pages of this check to this computer only.
fn server(near: &str) -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let start = start_page(near);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let start = start.clone();
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut asked = [0; 4096];
                let count = stream.read(&mut asked).unwrap_or(0);
                let asked = String::from_utf8_lossy(&asked[..count]).into_owned();
                let path = asked.split(' ').nth(1).unwrap_or("");
                let page = |title: &str| {
                    let text = format!("<!doctype html><title>{title}</title><h1>{title}</h1>");
                    ("text/html", text.into_bytes())
                };
                let (kind, body) = match path {
                    "" | "/empty" => return,
                    "/start" => ("text/html", start.into_bytes()),
                    "/icon.png" => ("image/png", icon()),
                    "/kept.js" => {
                        SCRIPTS.fetch_add(1, Ordering::Relaxed);
                        ("text/javascript", b"window.kept = 1;".to_vec())
                    }
                    "/slow" => {
                        std::thread::sleep(Duration::from_secs(20));
                        page("Slow page")
                    }
                    "/second" => page("Second page"),
                    "/auto" => page("Unwanted window"),
                    _ => page("Other page"),
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: max-age=600\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            });
        }
    });
    base
}

/// A server whose certificate nobody knows. The key exists only while it runs.
const SECURE: &str = r#"
const { generateKeyPairSync, sign } = require('crypto');
const size = n => n < 128 ? [n] : n < 256 ? [0x81, n] : [0x82, n >> 8, n & 255];
const tlv = (tag, ...parts) => {
  const body = Buffer.concat(parts.map(part => Buffer.from(part)));
  return Buffer.concat([Buffer.from([tag, ...size(body.length)]), body]);
};
const seq = (...parts) => tlv(0x30, ...parts), oid = hex => tlv(6, Buffer.from(hex, 'hex'));
const ecdsa = seq(oid('2a8648ce3d040302'));
const name = text => seq(tlv(0x31, seq(oid('550403'), tlv(0x0c, text))));
const { publicKey, privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
const body = seq(tlv(0xa0, tlv(2, [2])), tlv(2, [1]), ecdsa, name('Test issuer'),
  seq(tlv(0x17, '260101000000Z'), tlv(0x17, '360101000000Z')), name('Test server'),
  publicKey.export({ type: 'spki', format: 'der' }));
const der = seq(body, ecdsa, tlv(3, [0], sign('sha256', body, privateKey)));
const cert = '-----BEGIN CERTIFICATE-----\n' + der.toString('base64') + '\n-----END CERTIFICATE-----\n';
const key = privateKey.export({ type: 'pkcs8', format: 'pem' });
const server = require('https').createServer({ cert, key }, (_, reply) => {
  reply.setHeader('content-type', 'text/html');
  reply.end('<title>Secure page</title>');
});
server.listen(0, '127.0.0.1', () => console.log('https://127.0.0.1:' + server.address().port));
process.stdin.resume().on('end', () => process.exit());
"#;

/// Ends with this check, whatever happens.
struct Secure(Child, String);

impl Secure {
    fn new() -> Self {
        let node = std::env::var_os("CODE_GPUI_NODE").unwrap_or_else(|| "node".into());
        let mut child = Command::new(node)
            .args(["-e", SECURE])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        Self(child, line.trim().to_owned())
    }
}

impl Drop for Secure {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("site");
    fs::create_dir_all(&base).unwrap();
    let outside = root.with_file_name("outside.js");
    fs::write(&outside, "document.title += ' and outside';").unwrap();
    fs::write(base.join("near.js"), "document.title += ' and near';").unwrap();
    let outside = url::Url::from_file_path(&outside).unwrap();
    fs::write(
        base.join("page.html"),
        format!(
            r#"<!doctype html><title>File</title><script src="near.js"></script><script src="{outside}"></script>
<style>body{{margin:0}} a{{position:absolute;left:0;top:0;width:300px;height:50px}}</style><a href="other.html">Other</a>"#
        ),
    )
    .unwrap();
    fs::write(base.join("other.html"), "<title>Other file</title>").unwrap();
    let file = base.join("page.html");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: true,
        files: vec![file.into()],
        extensions: vec![],
    }
}

pub(super) fn page(app: &Workbench) -> &Page {
    match &app.tabs[app.active] {
        Tab::Browser(page) => page,
        tab => panic!("{} is no browser tab", tab.title()),
    }
}

pub(super) fn shows(title: &'static str) -> impl Fn(&Workbench, &App) -> bool {
    move |app, _| matches!(&app.tabs[app.active], Tab::Browser(page) if page.title == title && !page.loads_now() && page.noted())
}

pub(super) fn count(app: &Workbench) -> usize {
    let tabs = app.tabs.iter();
    tabs.filter(|tab| matches!(tab, Tab::Browser(_))).count()
}

/// Put the keyboard into the page. The window of a check is on the screen, so
/// a click or another window can take the keyboard away during a wait.
pub(super) fn into_page(view: &Entity<Workbench>, cx: &mut AsyncApp) {
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            if let Tab::Browser(page) = &app.tabs[app.active] {
                w.focus(&page.browser.focus_handle(cx), cx);
            }
        })
        .unwrap();
}

/// Chromium drops clicks until a page is painted, which can be after its load.
pub(super) async fn painted(view: &Entity<Workbench>, cx: &mut AsyncApp) {
    const PAINTED: &str = "new Promise(done => {
        const end = performance.now() + 2000;
        const look = () => performance.getEntriesByType('paint').length || performance.now() > end
            ? done() : setTimeout(look, 20);
        look();
    })";
    let query = json!({"expression":PAINTED,"awaitPromise":true});
    let waits = view.read_with(cx, |app, _| {
        page(app).browser.devtools("Runtime.evaluate", query)
    });
    let _ = waits.await;
}

/// What a failed check needs to say.
pub(super) fn state(app: &Workbench) -> String {
    let tabs = app.tabs.iter().enumerate().map(|(ix, tab)| {
        let mark = if ix == app.active { "* " } else { "" };
        let more = match tab {
            Tab::Browser(page) => format!(
                " {} loads {} loading {} failure {:?}",
                page.url,
                page.loads(),
                page.loads_now(),
                page.failed()
            ),
            _ => String::new(),
        };
        format!("{mark}{}{more}", tab.title())
    });
    let tabs: Vec<_> = tabs.collect();
    format!("{tabs:#?} {:?}", app.output)
}

fn titles(app: &Workbench) -> Vec<String> {
    app.choices.iter().map(|row| row.title.clone()).collect()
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
    // The text of the address bar, as if it was typed.
    let typed = |cx: &mut AsyncApp, text: &str| {
        let text = text.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let field = page(app).address.clone();
                assert!(field.focus_handle(cx).is_focused(w), "no keyboard");
                field.update(cx, |field, cx| field.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    // For keys after a wait.
    let press = |cx: &mut AsyncApp, name: &'static str| {
        into_page(view, cx);
        key(cx, name);
    };
    let go = |cx: &mut AsyncApp, url: &str| {
        press(cx, "cmd-l");
        typed(cx, url);
        key(cx, "enter");
    };
    let rows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| page(app).suggested());
    let address =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| page(app).address.read(cx).value());
    let click = async |cx: &mut AsyncApp, y: u32, button: &str| {
        painted(view, cx).await;
        for kind in ["mousePressed", "mouseReleased"] {
            let event = json!({"type":kind,"x":20,"y":y,"button":button,"clickCount":1});
            let sent = view.read_with(cx, |app, _| {
                page(app)
                    .browser
                    .devtools("Input.dispatchMouseEvent", event)
            });
            sent.await.unwrap();
        }
    };

    // The page has tried to open a window without a click. A click or a key
    // before that would allow the window.
    let tried = async |cx: &mut AsyncApp| {
        for _ in 0..200 {
            let query = json!({"expression":"window.tried === true"});
            let asked = view.read_with(cx, |app, _| {
                page(app).browser.devtools("Runtime.evaluate", query)
            });
            if asked
                .await
                .is_ok_and(|told| told["result"]["value"] == true)
            {
                return;
            }
            let pause = Duration::from_millis(50);
            cx.background_executor().timer(pause).await;
        }
        panic!("{}", view.read_with(cx, |app, _| state(app)));
    };

    // A file of the workspace, with its neighbors only.
    let site = view.read_with(cx, |app, _| app.workspace.root.clone());
    let entries = |app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>| {
        let file = app.explorer_titles(&site.join("page.html"), false, w, cx);
        assert!(
            file.contains(&"Open in Integrated Browser".to_owned()),
            "{file:?}"
        );
        let script = app.explorer_titles(&site.join("near.js"), false, w, cx);
        assert!(!script.contains(&"Open in Integrated Browser".to_owned()));
    };
    view.downgrade().update_here(cx, entries).unwrap();
    run(cx, browsers::OPEN_FILE);
    wait_for!(shows("File and near"));
    view.read_with(cx, |app, _| {
        let page = page(app);
        assert!(page.url.starts_with("file:///") && page.url.ends_with("/page.html"));
        assert!(page.file.is_some());
    });
    draw(cx, "browser-file");
    click(cx, 10, "left").await;
    wait_for!(shows("Other file"));
    view.read_with(cx, |app, _| assert_eq!(count(app), 2));
    run(cx, browsers::CLOSE_ALL);

    // An empty tab offers a search or an address for what is typed.
    let near = url::Url::from_file_path(site.join("near.js")).unwrap();
    let base = server(near.as_str());
    let start = format!("{base}/start");
    run(cx, browsers::OPEN);
    // The field of an active window also lists recent pages.
    key(cx, "escape");
    draw(cx, "browser-new");
    assert_eq!(rows(cx), [""; 0]);
    typed(cx, "two words");
    assert_eq!(rows(cx), ["two words - Bing Search"]);
    set(cx, "workbench.browser.searchEngine", json!("google"));
    typed(cx, "example.test/a");
    assert_eq!(
        rows(cx),
        ["example.test/a", "example.test/a - Google Search"]
    );
    draw(cx, "browser-suggestions");
    key(cx, "escape");
    assert_eq!(rows(cx), [""; 0]);
    assert_eq!(address(cx), "example.test/a");
    key(cx, "escape");
    assert_eq!(address(cx), "");

    // The page brings its title and icon, but no windows and no other files.
    go(cx, &start);
    wait_for!(shows("Start here"));
    wait_for!(|app: &Workbench, _: &App| page(app).icon().is_some());
    view.read_with(cx, |app, _| {
        assert_eq!(count(app), 1);
        assert_eq!(app.tabs[app.active].title(), "Start here");
        assert_eq!(page(app).tooltip(), format!("Start here ({start})"));
    });
    wait_for!(|app: &Workbench, _: &App| page(app).loads() == 1);
    assert_eq!(rows(cx), [""; 0]);
    draw(cx, "browser-page");
    let asked = SCRIPTS.load(Ordering::Relaxed);
    tried(cx).await;
    press(cx, "cmd-r");
    wait_for!(|app: &Workbench, _: &App| page(app).loads() == 2);
    assert_eq!(SCRIPTS.load(Ordering::Relaxed), asked);
    tried(cx).await;
    press(cx, "cmd-shift-r");
    wait_for!(|app: &Workbench, _: &App| page(app).loads() == 3);
    assert_eq!(SCRIPTS.load(Ordering::Relaxed), asked + 1);

    // Links open tabs next to this one, and pages have menus.
    tried(cx).await;
    click(cx, 10, "left").await;
    wait_for!(shows("Second page"));
    view.read_with(cx, |app, _| assert_eq!(count(app), 2));
    press(cx, "cmd-w");
    wait_for!(shows("Start here"));
    for (y, entries) in [(70, 3), (130, 2), (190, 5), (400, 1)] {
        view.update(cx, |app, _| app.forget_page_menu());
        click(cx, y, "right").await;
        wait_for!(|app: &Workbench, _: &App| app.page_menu_size().is_some());
        let shown = view.read_with(cx, |app, _| app.page_menu_size());
        assert_eq!(shown, Some(entries), "at {y}");
    }
    click(cx, 70, "right").await;
    wait_for!(|app: &Workbench, _: &App| app.page_menu_size() == Some(3));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.choose_in_page_menu(0, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| count(app) == 2);
    view.read_with(cx, |app, _| assert_eq!(page(app).title, "Start here"));
    click(cx, 70, "left").await;
    wait_for!(shows("Second page"));
    press(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-["
        } else {
            "alt-left"
        },
    );
    wait_for!(shows("Start here"));
    // Only a tab without other pages can close itself.
    run(cx, browsers::DUPLICATE);
    wait_for!(shows("Start here"));
    tried(cx).await;
    view.read_with(cx, |app, _| assert_eq!(count(app), 3));
    click(cx, 250, "left").await;
    wait_for!(|app: &Workbench, _: &App| count(app) == 2);

    // A page that never comes, and pages that fail.
    run(cx, browsers::CLOSE_ALL);
    run(cx, browsers::OPEN);
    go(cx, &start);
    wait_for!(shows("Start here"));
    tried(cx).await;
    go(cx, &format!("{base}/slow"));
    wait_for!(|app: &Workbench, _: &App| page(app).loads_now());
    draw(cx, "browser-loading");
    run(cx, browsers::STOP);
    wait_for!(shows("Start here"));
    assert_eq!(address(cx).as_str(), start);
    // Nobody listens at this end of a connection, and no other program can
    // take its port.
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let taken = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let refused = format!("http://{}/", taken.local_addr().unwrap());
    for (url, code) in [
        (refused, "ERR_CONNECTION_REFUSED"),
        (format!("{base}/empty"), "ERR_EMPTY_RESPONSE"),
    ] {
        go(cx, &url);
        wait_for!(|app: &Workbench, _: &App| page(app).failed() == Some(code));
        view.read_with(cx, |app, _| assert_eq!(page(app).url, url));
    }
    draw(cx, "browser-failure");
    run(cx, browsers::BACK);
    let refused = |app: &Workbench, _: &App| {
        !page(app).loads_now() && page(app).failed() == Some("ERR_CONNECTION_REFUSED")
    };
    wait_for!(refused);
    run(cx, browsers::BACK);
    wait_for!(shows("Start here"));

    // A certificate that nobody knows needs a decision.
    let secure = Secure::new();
    let url = format!("{}/", secure.1);
    go(cx, &url);
    wait_for!(|app: &Workbench, _: &App| page(app).failed().is_some());
    view.read_with(cx, |app, _| {
        assert_eq!(page(app).failed(), Some("ERR_CERT_AUTHORITY_INVALID"));
    });
    draw(cx, "browser-certificate");
    run(cx, browsers::BACK);
    wait_for!(shows("Start here"));
    go(cx, &url);
    wait_for!(|app: &Workbench, _: &App| page(app).failed().is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.decide_certificate(true, w, cx))
        .unwrap();
    wait_for!(shows("Secure page"));
    draw(cx, "browser-insecure");
    run(cx, browsers::NEW);
    go(cx, &url);
    wait_for!(shows("Secure page"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.decide_certificate(false, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| count(app) == 0);
    run(cx, browsers::OPEN);
    go(cx, &url);
    wait_for!(|app: &Workbench, _: &App| page(app).failed().is_some());
    drop(secure);

    // The history and favorites come back in the list and in pickers.
    go(cx, &start);
    wait_for!(shows("Start here"));
    tried(cx).await;
    press(cx, "cmd-d");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let facts: BTreeMap<_, _> = app.browser_facts().collect();
            assert!(
                facts["browserUrlIsFavorited"] && facts["browserHasUrl"],
                "active {}, page {}, address {}, in {:?}: {}",
                w.is_window_active(),
                page(app).browser.focus_handle(cx).is_focused(w),
                page(app).address.focus_handle(cx).is_focused(w),
                w.context_stack(),
                state(app)
            );
        })
        .unwrap();
    press(cx, "cmd-t");
    draw(cx, "");
    if rows(cx).is_empty() {
        // Only an active window tells a field that it has the keyboard, and
        // the hidden window of this check is not always active.
        typed(cx, "s");
        typed(cx, "");
    }
    let recent = rows(cx);
    assert!(recent.contains(&"Start here".to_owned()), "{recent:?}");
    assert!(recent.contains(&start), "{recent:?}");
    draw(cx, "browser-recent");
    typed(cx, "secure");
    assert_eq!(
        rows(cx),
        ["secure - Google Search", "secure", "Secure page"]
    );
    typed(cx, "start");
    // One is in the history, the other an open tab.
    let found = rows(cx);
    let same = found.iter().filter(|row| *row == "Start here").count();
    assert_eq!((same, found.len()), (2, 5), "{found:?}");
    draw(cx, "browser-found");
    key(cx, "up");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| count(app) == 1);
    wait_for!(shows("Start here"));
    run(cx, browsers::HISTORY);
    let visited = view.read_with(cx, |app, _| titles(app));
    assert_eq!(&visited[..1], ["Start here"], "{visited:?}");
    assert!(visited.contains(&"Secure page".to_owned()), "{visited:?}");
    // Files are in the history too, as in VS Code.
    assert!(visited.contains(&"File and near".to_owned()), "{visited:?}");
    draw(cx, "browser-history");
    let second = visited.iter().position(|title| title == "Second page");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.choose(second.unwrap(), w, cx);
        })
        .unwrap();
    wait_for!(shows("Second page"));
    run(cx, browsers::HISTORY);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.press_quick_button(0, quick_access::Button::Forget, w, cx);
            app.press_quick_button(0, quick_access::Button::Day, w, cx);
            assert!(app.choices.is_empty(), "{:?}", titles(app));
        })
        .unwrap();
    key(cx, "escape");
    run(cx, browsers::DUPLICATE);
    wait_for!(shows("Second page"));
    press(cx, "cmd-shift-a");
    view.read_with(cx, |app, _| {
        let expected = ["Second page", "Second page", "New Integrated Browser Tab"];
        assert_eq!(titles(app), expected);
        assert_eq!(app.selected, 1);
    });
    draw(cx, "browser-tabs");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.press_quick_button(0, quick_access::Button::Forget, w, cx);
            assert_eq!((count(app), app.choices.len()), (1, 2));
        })
        .unwrap();
    key(cx, "escape");

    // What windows share is in a file, without the pages that were removed.
    let folder = settings::profile().unwrap();
    let saved = |_: &Workbench, _: &App| {
        let text = fs::read_to_string(folder.join("browser.json")).unwrap_or_default();
        text.contains("/start") && !text.contains("Start here")
    };
    wait_for!(saved);
    set(cx, "workbench.browser.newTabPlacement", json!("sideGroup"));
    run(cx, browsers::OPEN);
    run(cx, browsers::OPEN);
    view.read_with(cx, |app, _| {
        assert_eq!(app.groups.len(), 2);
        assert!(app.groups.locked(1) && app.groups.indices(1).len() == 2);
    });
    run(cx, browsers::CLOSE_GROUP);
    view.read_with(cx, |app, _| assert_eq!(count(app), 1));
    run(cx, browsers::CLOSE_ALL);

    // They can also have a window. It stays theirs, and the side is not it.
    set(cx, "workbench.browser.newTabPlacement", json!("window"));
    let pages = |app: &Workbench| -> Vec<(bool, bool, usize)> {
        let groups = 0..app.groups.columns();
        let about = |group| {
            let all = app.groups.indices(group).iter();
            let pages = all.filter(|&&ix| matches!(app.tabs[ix], Tab::Browser(_)));
            let elsewhere = app.groups.window_of(group) != groups::MAIN;
            (elsewhere, app.groups.locked(group), pages.count())
        };
        groups.map(about).filter(|group| group.2 > 0).collect()
    };
    run(cx, browsers::OPEN);
    wait_for!(|app: &Workbench, _: &App| {
        app.auxiliary_windows()
            .iter()
            .any(|other| other.window.is_some())
    });
    run(cx, browsers::OPEN);
    view.read_with(cx, |app, _| assert_eq!(pages(app), [(true, true, 2)]));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&site.join("near.js"), None, w, cx);
        })
        .unwrap();
    view.read_with(cx, |app, _| {
        let group = app.groups.group_of(app.active).unwrap();
        assert_eq!(app.groups.window_of(group), groups::MAIN);
        assert_eq!(pages(app), [(true, true, 2)]);
    });
    set(cx, "workbench.browser.newTabPlacement", json!("sideGroup"));
    run(cx, browsers::OPEN);
    view.read_with(cx, |app, _| {
        assert_eq!(pages(app), [(false, true, 1), (true, true, 2)]);
    });
    run(cx, browsers::CLOSE_ALL);
    println!(
        "Verified the address bar of browser tabs, their suggestions, history, favorites, icons, links, menus, failures, certificates and files."
    );
}
