//! Devices in a browser tab with the script that tells a page about them, and
//! a page as large as the device. WebView2 pretends to be a device by itself,
//! which this turns off.
use super::*;
use gpui::AsyncApp;
use std::{
    io::{Read, Write},
    net::TcpListener,
};

/// Its title says what the page knows about the device.
const PAGE: &str = r#"<!doctype html><meta name="viewport" content="width=device-width"><title>Device</title>
<style>body{margin:0;background:#fff;font:16px sans-serif} header{background:#26c;color:#fff;padding:16px} p{margin:16px}</style>
<header>A page on a device</header><p>This line is long enough to break on a phone, and short enough for a desktop.</p>
<script>
const counts = { touchstart: 0, touchend: 0, click: 0 };
for (const kind in counts) addEventListener(kind, () => counts[kind]++);
setInterval(() => {
  const pointer = matchMedia('(pointer: coarse)').matches ? 'touch' : 'mouse';
  const name = navigator.userAgent.match(/iPhone/)?.[0] ?? 'computer';
  const events = 'ontouchstart' in window && typeof TouchEvent === 'function' ? 'events' : 'none';
  document.title = [innerWidth, innerHeight, screen.width, devicePixelRatio, pointer, events, name,
    ...Object.values(counts)].join(' ');
}, 50);
</script>"#;

/// Serves the page to this computer only.
fn server() -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = stream.read(&mut [0; 4096]);
            let size = PAGE.len();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all((head + PAGE).as_bytes());
        }
    });
    base
}

fn page(app: &Workbench) -> &browsers::Page {
    let Some(Tab::Browser(page)) = app.tabs.get(app.active) else {
        panic!("No browser tab is active");
    };
    page
}

/// A row more can be in sight than the device has, or a few in a tiny page.
fn is(app: &Workbench, (width, height): (u32, u32), rest: &str) -> bool {
    let title = &page(app).title;
    let mut parts = title.splitn(3, ' ');
    let mut number = || parts.next().and_then(|text| text.parse::<u32>().ok());
    number() == Some(width)
        && number().is_some_and(|rows| (height..height + 4).contains(&rows))
        && parts.next().is_some_and(|text| text.starts_with(rest))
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
            let now = view.read_with(cx, |app, _| page(app).title.clone());
            assert!(
                view.read_with(cx, $condition),
                "{}: {now}",
                stringify!($condition)
            );
            draw(cx, "");
        }};
    }
    #[cfg(windows)]
    crate::webview::WITHOUT_NATIVE_DEVICE.set(true);
    // A browser does this itself, and tells the page only when it loads.
    let touch = match crate::webview::draws() {
        true => "393 3 touch",
        false => "393 3 touch events",
    };
    let address = server();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_aside(&address, false, w, cx).unwrap();
        })
        .unwrap();
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let device = |cx: &mut AsyncApp| view.read_with(cx, |app, _| page(app).device().unwrap());
    wait_for!(|app: &Workbench, _: &App| page(app).title.contains(" mouse "));
    let before = view.read_with(cx, |app, _| page(app).title.clone());

    // The page that is there learns about the phone, and gets its size.
    run(cx, browsers::DEVICE);
    run(cx, browsers::PRESET);
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| is(app, (393, 852), touch));
    draw(cx, "page-device-phone");
    // The next page knows it from the start, and the site sees another name.
    run(cx, browsers::RELOAD);
    wait_for!(|app: &Workbench, _: &App| {
        is(app, (393, 852), "393 3 touch events iPhone 0 0 0") && !page(app).loads_now()
    });
    #[cfg(not(target_os = "macos"))]
    {
        // WebKit has no real clicks for a workflow.
        browser_tab_probe::painted(view, cx).await;
        for kind in ["mousePressed", "mouseReleased"] {
            let event = json!({"type":kind,"x":20,"y":20,"button":"left","clickCount":1});
            let sent = view.read_with(cx, |app, _| {
                let browser = &page(app).browser;
                browser.devtools("Input.dispatchMouseEvent", event)
            });
            cx.spawn(async move |_| sent.await).detach();
        }
        wait_for!(|app: &Workbench, _: &App| {
            is(app, (393, 852), "393 3 touch events iPhone 1 1 1")
        });
    }

    // Any size and scale, on macOS also one that has no room in the tab.
    run(cx, "workbench.browser.swapDimensions");
    run(cx, "workbench.browser.scale50");
    wait_for!(|app: &Workbench, _: &App| is(app, (852, 393), "852 3 touch"));
    assert_eq!(device(cx).scale, 0.5);
    draw(cx, "page-device-half");
    let fields = view.read_with(cx, |app, _| page(app).device_fields().unwrap());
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
    write(cx, &fields[2], "1.5");
    write(cx, &fields[0], "911");
    wait_for!(|app: &Workbench, _: &App| is(app, (911, 393), "911 1.5 touch"));
    if cfg!(target_os = "macos") {
        write(cx, &fields[0], "2411");
        wait_for!(|app: &Workbench, _: &App| is(app, (2411, 393), "2411 1.5 touch"));
        let shown = f64::from(device(cx).width);
        assert!(
            shown < 2411. * 0.5,
            "the rest of the device is out of sight"
        );
    }

    // It is as usual at the end, and so is the next page.
    run(cx, browsers::DEVICE);
    let size = before.split(" mouse ").next().unwrap().to_owned();
    wait_for!(|app: &Workbench, _: &App| {
        let title = &page(app).title;
        title.starts_with(&size) && title.contains(" mouse ")
    });
    run(cx, browsers::RELOAD);
    wait_for!(|app: &Workbench, _: &App| {
        // The switch for Windows can't take back what the script had added.
        let left = if cfg!(target_os = "macos") {
            " events "
        } else {
            " none "
        };
        page(app).title.replace(" events ", left) == before
    });
    println!(
        "Verified devices in a browser tab with a script: sizes, scales, dots, touches and the way back."
    );
}
