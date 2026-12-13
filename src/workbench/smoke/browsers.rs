use super::*;
use gpui::AsyncApp;
use std::{
    io::{Read, Write},
    net::TcpListener,
};

// Exercise the real page, including in-page navigation without a reload.
// The test server only binds to an ephemeral loopback address.
fn server() -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            stream
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            let mut buf = [0; 4096];
            let Ok(n) = stream.read(&mut buf) else {
                continue;
            };
            let second = buf[..n].starts_with(b"GET /second ");
            let title = if second {
                "Second page"
            } else {
                "No editor bridge"
            };
            let nav = if second {
                ""
            } else {
                "setTimeout(()=>history.replaceState(null,'','#state'),350);"
            };
            let body = format!(
                r#"<!doctype html><meta charset="utf-8"><script>
                document.title=typeof acquireVsCodeApi === 'undefined' && !window.webkit?.messageHandlers?.ipc
                    ? '{title}' : 'unexpected bridge';
                {nav}
                </script>"#
            );
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
        }
    });
    url
}

fn report(app: &Workbench) -> Option<Value> {
    app.output.iter().rev().find_map(|s| {
        let start = s.find(r#"{"ok":"#)?;
        serde_json::from_str::<Value>(&s[start..]).ok()
    })
}

async fn extension(view: &Entity<Workbench>, cx: &mut AsyncApp, args: Value) -> Value {
    view.update(cx, |app, _| {
        app.output.clear();
        app.send(json!({"type":"command","id":"test.browser","args":args}));
    });
    wait_until!(view, cx, |app: &Workbench, _: &App| report(app).is_some());
    view.read_with(cx, |app, _| report(app).unwrap())
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("test.browser-tabs"));
    let base = server();
    let original = view.read_with(cx, |app, _| app.tabs[app.active].tab_id());
    let denied = extension(view, cx, json!(["open", base])).await;
    assert_eq!(denied["ok"], false);
    assert_eq!(denied["tabs"], json!([]));
    let opened = extension(
        view,
        cx,
        json!(["open","about:blank",{"viewColumn":2,"preserveFocus":true}]),
    )
    .await;
    assert_eq!(opened["opened"], 0, "{opened}");
    assert_eq!(opened["active"], -1);
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs[app.active].tab_id(), original);
        assert_eq!(app.groups.len(), 2);
    });
    let attached = extension(view, cx, json!(["attach", 0])).await;
    assert_eq!(attached["session"], 0, "{attached}");
    for (id, method) in ["Page.bringToFront", "Page.enable"].into_iter().enumerate() {
        let result = extension(view, cx, json!(["send",0,{"id":id,"method":method}])).await;
        assert_eq!(result["reply"]["result"], json!({}), "{result}");
    }
    draw(cx, "");
    let enter = |cx: &mut AsyncApp, url: String| {
        key(cx, "cmd-l");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let Tab::Browser(page) = &app.tabs[app.active] else {
                    panic!("Expected an active browser");
                };
                assert!(page.address.focus_handle(cx).is_focused(w));
                page.address
                    .update(cx, |field, cx| field.set_value(url, w, cx));
            })
            .unwrap();
        key(cx, "enter");
    };
    enter(cx, format!("{base}/first"));
    let first = format!("{base}/first#state");
    wait_until!(
        view,
        cx,
        |app: &Workbench, cx: &App| matches!(&app.tabs[app.active],Tab::Browser(page) if page.title=="No editor bridge" && page.url==first && page.address.read(cx).value().as_str()==first)
    );
    let snapshot = extension(view, cx, json!(["snapshot"])).await;
    assert_eq!(snapshot["tabs"][0]["url"], first);
    assert_eq!(snapshot["active"], 0);
    assert!(
        snapshot["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event[2]["method"] == "Page.frameNavigated")
    );
    enter(cx, format!("{base}/second"));
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs[app.active]
        .title()
        == "Second page");
    for (command, expected) in [
        (browsers::BACK, "No editor bridge"),
        (browsers::FORWARD, "Second page"),
    ] {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(command), w, cx))
            .unwrap();
        wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs[app.active]
            .title()
            == expected);
    }
    let target = extension(
        view,
        cx,
        json!(["send",0,{"id":9,"method":"Target.getTargets"}]),
    )
    .await;
    assert_eq!(
        target["reply"]["result"]["targetInfos"][0]["title"],
        "Second page"
    );
    let closed = extension(view, cx, json!(["close", 0])).await;
    assert_eq!(closed["tabs"], json!([]), "{closed}");
    assert!(
        closed["events"]
            .as_array()
            .unwrap()
            .contains(&json!(["detached", 0]))
    );
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.tabs[app.active].tab_id(), original);
            app.command(&Cmd(browsers::OPEN), w, cx);
            assert!(matches!(app.tabs[app.active], Tab::Browser(_)));
            app.command(&Cmd(browsers::DUPLICATE), w, cx);
        })
        .unwrap();
    let snapshot = extension(view, cx, json!(["snapshot"])).await;
    assert_eq!(snapshot["tabs"].as_array().unwrap().len(), 2);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(browsers::CLOSE_ALL), w, cx)
        })
        .unwrap();
    assert_eq!(
        extension(view, cx, json!(["snapshot"])).await["tabs"],
        json!([])
    );
    println!(
        "Verified browser isolation, approvals, editor placement, navigation, URL changes, session events and disposal."
    );
}
