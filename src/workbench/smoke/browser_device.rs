//! Pages in browser tabs as phones and tablets show them.
use super::*;
use browser_tab_probe::{into_page, page, state};
use gpui::{
    AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, point, px,
};
use std::{
    io::{Read, Write},
    net::TcpListener,
};

/// Its title says what the page knows about the device.
const SCREEN: &str = r#"<!doctype html><meta name="viewport" content="width=device-width"><title>Screen</title>
<style>body{margin:0;background:#fff;font:16px sans-serif} header{background:#26c;color:#fff;padding:16px} p{margin:16px}</style>
<header>A page on a device</header><p>This line is long enough to break on a phone, and short enough for a desktop.</p>
<script>
let touches = 0;
addEventListener('touchstart', () => touches++);
setInterval(() => {
  const pointer = matchMedia('(pointer: coarse)').matches ? 'touch' : 'mouse';
  const name = navigator.userAgent.match(/iPhone|Pixel|Test|HeadlessChrome/)?.[0] ?? 'usual';
  const ratio = Math.round(devicePixelRatio * 1000) / 1000;
  document.title = [innerWidth, innerHeight, ratio, navigator.maxTouchPoints, pointer, name, touches].join(' ');
}, 50);
</script>"#;

/// Serves the page to this computer only.
fn server() -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let _ = stream.read(&mut [0; 4096]);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                    SCREEN.len()
                );
                let _ = stream.write_all((head + SCREEN).as_bytes());
            });
        }
    });
    base
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("devices");
    fs::create_dir_all(&base).unwrap();
    let file = base.join("notes.txt");
    fs::write(&file, "notes\n").unwrap();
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
    /// The title of the page starts like this.
    macro_rules! wait_for_title {
        ($start:expr) => {{
            let start: String = $start.to_string();
            wait_for!(|app: &Workbench, _: &App| page(app).title.starts_with(&start));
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
    let write = |cx: &mut AsyncApp, field: &Entity<InputState>, text: &'static str| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                field.update(cx, |field, cx| {
                    field.focus(w, cx);
                    field.replace_all(text, w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
        key(cx, "enter");
    };
    let device = |cx: &mut AsyncApp| view.read_with(cx, |app, _| page(app).device().unwrap());
    let fact = |cx: &mut AsyncApp, name: &'static str| {
        view.read_with(cx, |app, _| {
            app.browser_facts().any(|(fact, on)| fact == name && on)
        })
    };
    // Web pages are not in the pictures of the window.
    let picture = async |cx: &mut AsyncApp, name: &str| {
        let shot = view.read_with(cx, |app, _| {
            let params = json!({"format":"png","fromSurface":true});
            page(app).browser.devtools("Page.captureScreenshot", params)
        });
        if let Ok(shot) = shot.await {
            use base64::{Engine as _, engine::general_purpose::STANDARD};
            let png = STANDARD.decode(shot["data"].as_str().unwrap()).unwrap();
            fs::write(format!("target/smoke/{name}.png"), png).unwrap();
        }
    };
    let handle: AnyWindowHandle = cx.update(|cx| cx.windows()[0]);

    let (base, other) = (server(), server());
    run(cx, browsers::OPEN);
    go(cx, &base);
    // The screen of this computer may have touch as well.
    wait_for!(|app: &Workbench, _: &App| page(app).title.ends_with(" mouse usual 0"));
    let before = view.read_with(cx, |app, _| page(app).title.clone());
    let (width, _) = before.split_once(' ').unwrap();
    let width: u32 = width.parse().unwrap();

    // Without a size the device is as large as the tab, with room for handles.
    assert!(!fact(cx, "browserEmulationToolbarVisible"));
    run(cx, browsers::DEVICE);
    assert!(fact(cx, "browserEmulationToolbarVisible"));
    wait_for_title!(format!("{} ", width - 16));
    draw(cx, "browser-device-none");

    // A phone has its own size, a touch screen and a name.
    run(cx, browsers::PRESET);
    let rows = view.read_with(cx, |app, _| {
        let rows = app.choices.iter();
        rows.map(|row| format!("{} {}", row.title, row.detail))
            .collect::<Vec<_>>()
    });
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0], "iPhone 15 Pro 393×852 • mobile");
    draw(cx, "browser-device-list");
    key(cx, "enter");
    wait_for_title!("393 852 3 5 touch");
    assert!(fact(cx, "browserEmulationIsMobile") && fact(cx, "browserEmulationHasUserAgent"));
    let loads = view.read_with(cx, |app, _| page(app).loads());
    run(cx, browsers::RELOAD);
    wait_for!(|app: &Workbench, _: &App| page(app).loads() > loads);
    wait_for_title!("393 852 3 5 touch iPhone 0");
    draw(cx, "browser-device-phone");
    picture(cx, "browser-device-page").await;
    let phone = device(cx);
    assert!(phone.scale > 0.3 && phone.scale < 1., "{phone:?}");
    let shown = (f64::from(phone.width), f64::from(phone.height));
    assert!((shown.0 / phone.scale - 393.).abs() < 2., "{phone:?}");
    assert!((shown.1 / phone.scale - 852.).abs() < 2., "{phone:?}");
    // A click is a touch there, and Chromium does not answer for the click.
    for kind in ["mousePressed", "mouseReleased"] {
        let event = json!({"type":kind,"x":20,"y":20,"button":"left","clickCount":1});
        let sent = view.read_with(cx, |app, _| {
            page(app)
                .browser
                .devtools("Input.dispatchMouseEvent", event)
        });
        cx.spawn(async move |_| sent.await).detach();
    }
    wait_for_title!("393 852 3 5 touch iPhone 1");
    // Another site gets the same device.
    go(cx, &other);
    wait_for!(|app: &Workbench, _: &App| {
        page(app).url.starts_with(&other) && page(app).title == "393 852 3 5 touch iPhone 0"
    });

    // The fields, the scale and the handles change it.
    run(cx, "workbench.browser.swapDimensions");
    wait_for_title!("852 393 3 ");
    run(cx, "workbench.browser.scale50");
    assert_eq!(device(cx).scale, 0.5);
    draw(cx, "browser-device-half");
    let found = screen_reader_probe::read(view, cx, &draw).await;
    for name in ["Viewport width", "Viewport height", "Device pixel ratio"] {
        found.find("TextInput", name);
    }
    found.find("Button", "Zoom factor, 50%");
    assert_eq!(found.find("Button", "Mobile Emulation")["toggled"], "True");
    assert_eq!(found.find("Button", "Set User Agent...")["toggled"], "True");
    let [wide, high, ratio] = view.read_with(cx, |app, _| page(app).device_fields().unwrap());
    write(cx, &wide, "600");
    write(cx, &ratio, "2");
    wait_for_title!("600 393 2 ");
    write(cx, &high, "tall");
    wait_for_title!("600 ");
    assert_ne!(device(cx).height, 196.5, "the tab says how tall it is");
    write(cx, &high, "400");
    wait_for_title!("600 400 2 ");
    let (edge, half) = view.read_with(cx, |app, _| {
        let at = page(app).browser.corner();
        let device = page(app).device().unwrap();
        (
            at + point(px(device.width + 8.), px(device.height / 2.)),
            device.width,
        )
    });
    assert_eq!(half, 300.);
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_event(event, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let press = |clicks| {
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: edge,
            click_count: clicks,
            ..Default::default()
        })
    };
    let release = |position| {
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..Default::default()
        })
    };
    let to = edge + point(px(20.), px(0.));
    send(cx, press(1));
    send(
        cx,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: to,
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        }),
    );
    send(cx, release(to));
    wait_for_title!("680 400 2 ");
    let width_field = wide.read_with(cx, |field, _| field.value().to_string());
    assert_eq!(width_field, "680");

    // It can have a mouse again, or be as usual with the bar still open.
    run(cx, browsers::MOBILE);
    wait_for!(|app: &Workbench, _: &App| {
        let title = &page(app).title;
        title.starts_with("680 400 2 ") && title.contains(" mouse ")
    });
    run(cx, browsers::DEVICE_RESET);
    wait_for_title!(format!("{} ", width - 16));
    assert!(fact(cx, "browserEmulationToolbarVisible"));
    assert!(!fact(cx, "browserEmulationHasUserAgent"));

    // The name alone, and the usual name of all tabs.
    run(cx, browsers::USER_AGENT);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.query
                .update(cx, |query, cx| query.replace_all("Test/1.0", w, cx));
        })
        .unwrap();
    draw(cx, "browser-device-name");
    key(cx, "enter");
    assert!(fact(cx, "browserEmulationHasUserAgent"));
    run(cx, browsers::RELOAD);
    wait_for!(|app: &Workbench, _: &App| page(app).title.ends_with("mouse Test 0"));
    run(cx, browsers::DEVICE);
    assert!(!fact(cx, "browserEmulationToolbarVisible"));
    run(cx, browsers::RELOAD);
    wait_for!(|app: &Workbench, _: &App| page(app).title == before);
    view.update(cx, |app, cx| {
        let name = "workbench.browser.userAgent";
        app.write_preference(false, name, json!("Test/2.0"), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    run(cx, browsers::NEW);
    go(cx, &base);
    wait_for!(|app: &Workbench, _: &App| page(app).title.ends_with("mouse Test 0"));
    println!("Verified devices, sizes, scales, touch and user agents of browser tabs.");
}
