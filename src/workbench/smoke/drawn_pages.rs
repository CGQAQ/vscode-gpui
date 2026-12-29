//! Pages that an installed browser draws, as on Linux: their pictures in the
//! window, clicks, keys and shortcuts, text of an input method, lists, the
//! clipboard, and a browser that ends.
use super::{markdown_preview_probe::Page, *};
use crate::{installed, webview};
use gpui::{
    AsyncApp, CursorStyle, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, ScrollDelta, ScrollEvent, point,
};

const ID: &str = "local.drawn";
const MAIN: &str = r#"
const { commands, window, ViewColumn } = require('vscode');
exports.activate = context => {
  context.subscriptions.push(commands.registerCommand('drawn.open', () => {
    const page = window.createWebviewPanel('drawn', 'Drawn', ViewColumn.One, { enableScripts: true, retainContextWhenHidden: true });
    page.webview.html = `<!doctype html><title>Drawn</title>
    <style>
      body { margin: 0; padding: 0; font: 16px sans-serif; }
      #box, input, select, button, a, #drop { position: absolute; box-sizing: border-box; }
      #box { left: 0; top: 0; width: 100px; height: 100px; background: rgb(10, 200, 30); }
      #drop { left: 0; top: 120px; width: 100px; height: 100px; background: rgb(30, 10, 200); }
      input { left: 120px; top: 0; width: 200px; height: 30px; }
      select { left: 120px; top: 40px; width: 200px; height: 30px; }
      button { left: 120px; top: 80px; width: 200px; height: 30px; }
      a { left: 120px; top: 130px; }
    </style>
    <div id="box" draggable="true"></div><div id="drop"></div><input id="field">
    <select id="list"><option>One<option>Two<option>Three</select>
    <button id="press" title="Press it once">Press</button><a href="https://example.com/">A link</a>
    <div style="height: 4000px"></div>
    <script>
      const heard = window.heard = [];
      for (const name of ['click', 'dblclick', 'contextmenu', 'keydown', 'focus', 'blur', 'change', 'dragstart', 'drop']) {
        addEventListener(name, event => {
          heard.push([name, event.key ?? event.target.id ?? ''].join(' ').trim());
        }, true);
      }
      drop.addEventListener('dragover', event => event.preventDefault());
      box.addEventListener('dragstart', event => event.dataTransfer.setData('text/plain', 'box'));
      drop.addEventListener('drop', event => heard.push('dropped ' + event.dataTransfer.getData('text/plain')));
      const field = document.getElementById('field');
      const list = document.getElementById('list');
    </script>`;
  }));
};
"#;

/// Another site, which only this computer can reach.
fn frame() -> String {
    use std::{io::Read, net::TcpListener};
    const FRAME: &str = "<body style='margin:0'><input style='width:300px;height:40px' \
        onfocus='tell(`focus`)' oninput='tell(value)'>\
        <script>const tell = text => parent.postMessage(text, '*'); tell('ready');</script>";
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = stream.read(&mut [0; 4096]);
            let size = FRAME.len();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all((head + FRAME).as_bytes());
        }
    });
    format!("http://127.0.0.1:{port}/")
}

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    #[cfg(windows)]
    webview::INSTEAD.set(true);
    webview::AT_ONCE.set(false);
    launch.extensions.clear();
    let manifest = json!({
        "publisher":"local", "name":"drawn", "displayName":"Drawn", "version":"1.0.0",
        "engines":{"vscode":"*"}, "main":"./main.js", "activationEvents":["onCommand:drawn.open"],
        "contributes":{"commands":[{"command":"drawn.open", "title":"Drawn: Open"}]}
    });
    let file = root.with_file_name("drawn.vsix");
    let mut zip = ZipWriter::new(fs::File::create(&file).unwrap());
    for (name, text) in [
        ("package.json", manifest.to_string().as_str()),
        ("main.js", MAIN),
    ] {
        zip.start_file(format!("extension/{name}"), SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let dir = installed::for_workspace(root).unwrap();
    installed::stage(&file, &dir).unwrap().install().unwrap();
}

/// What the page looks like in the window, at a place of the page.
fn color(view: &Entity<Workbench>, cx: &mut AsyncApp, x: f32, y: f32) -> [u8; 3] {
    view.downgrade()
        .update_in(cx, |app, w, _| {
            let pane = app.tabs[app.active].pane().unwrap();
            let at = pane.panel.origin() + point(px(x), px(y));
            let place = |at: Pixels| (f32::from(at) * w.scale_factor()) as u32;
            let (x, y) = (place(at.x), place(at.y));
            let image = w.render_to_image().unwrap();
            let pixel = image.get_pixel(x, y);
            [pixel[0], pixel[1], pixel[2]]
        })
        .unwrap()
}

fn is_near(color: [u8; 3], wanted: [u8; 3]) -> bool {
    (color.iter().zip(wanted)).all(|(have, want)| have.abs_diff(want) < 8)
}

const GREEN: [u8; 3] = [10, 200, 30];

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let pause = |cx: &AsyncApp| cx.background_executor().timer(Duration::from_millis(40));
    macro_rules! wait_for {
        ($what:expr, $condition:expr) => {{
            let mut rounds = 0;
            loop {
                draw(cx, "");
                if $condition {
                    break;
                }
                rounds += 1;
                assert!(rounds < 300, "{}", $what);
                pause(cx).await;
            }
        }};
    }
    let window = view
        .downgrade()
        .update_in(cx, |_, w, _| w.window_handle())
        .unwrap();
    let send = |cx: &mut AsyncApp, events: Vec<PlatformInput>| {
        draw(cx, "");
        cx.update_window(window, |_, w, cx| {
            for event in events {
                w.dispatch_event(event, cx);
            }
        })
        .unwrap();
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(ID));
    webview::HIDDEN.set(true);
    view.read_with(cx, |app, _| app.execute("drawn.open"));
    let id = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Web(pane)) => Some(pane.id.clone()),
        _ => None,
    };
    wait_for!(
        "the tab of the page",
        view.read_with(cx, |app, _| id(app)).is_some()
    );
    let page = Page {
        view,
        id: view.read_with(cx, |app, _| id(app)).unwrap(),
    };
    let looks = |app: &Workbench, cx: &App| {
        let pane = app.tabs[app.active].pane().unwrap();
        pane.panel.drawn().looks(cx)
    };
    // Someone installs a browser, and tries again.
    draw(cx, "drawn-pages-none");
    let missing = view.read_with(cx, |app, cx| looks(app, cx).1);
    assert!(missing.unwrap().starts_with("Pages need Chromium"));
    let origin = view.read_with(cx, |app, _| {
        app.tabs[app.active].pane().unwrap().panel.origin()
    });
    let at = |x: f32, y: f32| origin + point(px(x), px(y));
    let press = |cx: &mut AsyncApp, x: f32, y: f32, button: MouseButton| {
        let position = at(x, y);
        let moved = MouseMoveEvent {
            position,
            ..Default::default()
        };
        let down = MouseDownEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        };
        send(
            cx,
            vec![
                PlatformInput::MouseMove(moved),
                PlatformInput::MouseDown(down),
                PlatformInput::MouseUp(up),
            ],
        );
    };
    // The reason takes one line, or two in a small window.
    let again = |cx: &mut AsyncApp| {
        for y in [52., 71.] {
            if view.read_with(cx, |app, cx| looks(app, cx).1.is_some()) {
                press(cx, 40., y, MouseButton::Left);
            }
        }
        assert_eq!(view.read_with(cx, |app, cx| looks(app, cx).1), None);
    };
    webview::HIDDEN.set(false);
    again(cx);
    page.until(cx, "typeof heard === 'object'").await;
    wait_for!(
        "the picture of the page",
        is_near(color(view, cx, 50., 50.), GREEN)
    );
    let with = |cx: &mut AsyncApp, act: &mut dyn FnMut(&Panel, &mut Window, &mut App)| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let pane = app.tabs[app.active].pane().unwrap();
                act(&pane.panel, w, cx);
            })
            .unwrap();
    };

    // It is as large and as sharp as its place in the window.
    let scale = view
        .downgrade()
        .update_in(cx, |_, w, _| w.scale_factor())
        .unwrap();
    page.until(cx, &format!("devicePixelRatio === {scale}"))
        .await;
    page.until(cx, "innerWidth > 300 && innerHeight > 300")
        .await;

    // Clicks and keys.
    press(cx, 200., 15., MouseButton::Left);
    page.until(
        cx,
        "document.activeElement === field && heard.includes('click field')",
    )
    .await;
    wait_for!(
        "the cursor for text",
        view.read_with(cx, |app, cx| looks(app, cx).0) == CursorStyle::IBeam
    );
    for letter in ["h", "i", "shift-x", "backspace"] {
        key(cx, letter);
    }
    page.until(cx, "field.value === 'hi'").await;
    page.until(
        cx,
        "heard.includes('keydown X') && heard.includes('keydown Backspace')",
    )
    .await;
    with(cx, &mut |panel, w, cx| {
        panel.drawn().compose(&["n", "ni", "你"], "你好", w, cx);
    });
    page.until(cx, "field.value === 'hi你好'").await;

    // The clipboard is the one of the app.
    for keys in ["cmd-a", "cmd-x"] {
        key(cx, keys);
    }
    page.until(cx, "field.value === ''").await;
    let copied = |cx: &App| clipboard::get(cx).and_then(|item| item.text());
    wait_for!(
        "the text of the page",
        cx.update(|cx| copied(cx)).as_deref() == Some("hi你好")
    );
    cx.update(|cx| clipboard::put(gpui::ClipboardItem::new_string("from\toutside".into()), cx));
    key(cx, "cmd-v");
    page.until(cx, "field.value === 'from\\toutside'").await;
    page.ask(cx, "navigator.clipboard.writeText('by a script')")
        .await;
    wait_for!(
        "the text of a script",
        cx.update(|cx| copied(cx)).as_deref() == Some("by a script")
    );
    page.ask(
        cx,
        "navigator.clipboard.readText().then(text => window.read = text)",
    )
    .await;
    page.until(cx, "window.read === 'by a script'").await;

    // An event that a script made up copies nothing.
    let fake = "document.dispatchEvent(new ClipboardEvent('copy', { bubbles: true }))";
    page.ask(
        cx,
        &format!("getSelection().selectAllChildren(document.body), {fake}"),
    )
    .await;
    page.until(cx, "(field.focus(), document.activeElement === field)")
        .await;
    draw(cx, "");
    assert_eq!(cx.update(|cx| copied(cx)).as_deref(), Some("by a script"));

    // Shortcuts of the workbench run after the page has seen them.
    key(cx, "cmd-p");
    wait_for!(
        "Quick Open",
        view.read_with(cx, |app, _| app.picker.is_some())
    );
    page.until(cx, "heard.at(-1) === 'blur' && heard.includes('keydown p')")
        .await;
    key(cx, "escape");
    wait_for!(
        "the page again",
        view.read_with(cx, |app, _| app.picker.is_none())
    );
    page.until(
        cx,
        "heard.at(-1) === 'focus' && document.activeElement === field",
    )
    .await;

    // Lists that open are a part of the picture.
    let button = color(view, cx, 130., 85.);
    press(cx, 200., 55., MouseButton::Left);
    page.until(cx, "document.activeElement === list").await;
    wait_for!("the list", {
        // The rows cover the button.
        !is_near(color(view, cx, 130., 85.), button)
    });
    draw(cx, "drawn-pages-list");
    for keys in ["down", "enter"] {
        key(cx, keys);
    }
    page.until(cx, "list.value === 'Two' && heard.includes('change list')")
        .await;
    page.until(cx, "!heard.includes('keydown ArrowDown')").await;

    // The wheel, the right button, and boxes that would stop the page.
    press(cx, 50., 170., MouseButton::Right);
    page.until(cx, "heard.includes('contextmenu drop')").await;
    cx.background_executor()
        .timer(Duration::from_millis(500))
        .await;
    draw(cx, "drawn-pages-menu");
    // The menu of the workbench takes the first click.
    press(cx, 50., 300., MouseButton::Left);
    let down = ScrollEvent {
        position: at(50., 300.),
        delta: ScrollDelta::Lines(point(0., -5.)),
        ..Default::default()
    };
    send(cx, vec![PlatformInput::Scroll(down)]);
    page.until(cx, "scrollY > 100").await;
    page.until(cx, "(alert('Hi'), confirm('Yes?') === false)")
        .await;
    page.until(cx, "(scrollTo(0, 0), true)").await;
    wait_for!(
        "the start of the page",
        is_near(color(view, cx, 50., 50.), GREEN)
    );

    // Something that is dragged in the page.
    let mut events = vec![PlatformInput::MouseDown(MouseDownEvent {
        button: MouseButton::Left,
        position: at(50., 50.),
        click_count: 1,
        ..Default::default()
    })];
    send(cx, std::mem::take(&mut events));
    for y in [60., 80., 130., 160., 170.] {
        let moved = MouseMoveEvent {
            position: at(50., y),
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        };
        send(cx, vec![PlatformInput::MouseMove(moved)]);
        cx.background_executor()
            .timer(Duration::from_millis(120))
            .await;
    }
    let up = MouseUpEvent {
        button: MouseButton::Left,
        position: at(50., 170.),
        click_count: 1,
        ..Default::default()
    };
    send(cx, vec![PlatformInput::MouseUp(up)]);
    page.until(
        cx,
        "heard.slice(-3).join() === 'dragstart box,drop drop,dropped box'",
    )
    .await;
    draw(cx, "drawn-pages");

    // A frame of another site gets the mouse, keys and the clipboard as well.
    let add = format!(
        "(() => {{
            const frame = document.createElement('iframe');
            frame.style.cssText = 'position:fixed;left:0;top:240px;width:310px;height:50px;border:0';
            frame.src = '{}';
            addEventListener('message', event => heard.push('frame ' + event.data));
            document.body.append(frame);
        }})()",
        frame()
    );
    page.ask(cx, &add).await;
    page.until(cx, "heard.includes('frame ready')").await;
    cx.background_executor()
        .timer(Duration::from_millis(500))
        .await;
    press(cx, 50., 260., MouseButton::Left);
    page.until(cx, "heard.includes('frame focus')").await;
    key(cx, "a");
    page.until(cx, "heard.includes('frame a')").await;
    key(cx, "cmd-v");
    page.until(cx, "heard.includes('frame aby a script')").await;
    draw(cx, "drawn-pages-frame");
    press(cx, 200., 15., MouseButton::Left);
    page.until(cx, "document.activeElement === field").await;

    // Nothing is drawn while another tab covers it, and the page stays.
    let shown = |app: &Workbench| {
        let ix = app.panel_index(&page.id).unwrap();
        app.tabs[ix].pane().unwrap().panel.visible()
    };
    assert!(view.read_with(cx, |app, _| shown(app)));
    key(cx, "cmd-n");
    wait_for!(
        "a page that is hidden",
        view.read_with(cx, |app, _| !shown(app))
    );
    key(cx, "cmd-w");
    wait_for!("the same page", view.read_with(cx, |app, _| shown(app)));
    page.until(cx, "list.value === 'Two'").await;

    // The browser ends. A page that was new says so, and can start again.
    with(cx, &mut |panel, _, _| panel.drawn().crash());
    wait_for!(
        "a page without a browser",
        view.read_with(cx, |app, cx| looks(app, cx).1.is_some())
    );
    draw(cx, "drawn-pages-ended");
    again(cx);
    wait_for!("the page again", is_near(color(view, cx, 50., 50.), GREEN));
    page.until(cx, "list.value === 'One'").await;
    assert_eq!(webview::alive(), (1, 1));

    key(cx, "cmd-w");
    wait_for!("the end of all browsers", webview::alive() == (0, 0));
    println!(
        "Verified pages that an installed browser draws: their pictures, clicks, keys, shortcuts of the workbench, an input method, the clipboard, lists, dragging, hidden tabs and a browser that ends."
    );
}
