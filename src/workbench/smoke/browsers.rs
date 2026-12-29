use super::*;
use gpui::AsyncApp;
use std::{
    io::{Read, Write},
    net::TcpListener,
};

// Exercise the real page, including in-page navigation without a reload.
// The test server only binds to an ephemeral loopback address.
// This page shadows DOM properties by name and replaces built-in functions.
const HOSTILE: &str = r#"<!DOCTYPE html><html lang="en"><meta charset="utf-8"><title>Loading</title>
<body data-note="1 &amp; 2 😀"><!-- note --><h1 id="top">Hello <b>big</b> world</h1>
<form><input name="attributes" value="shadow"><input name="nodeName"><input name="firstChild"></form>
<img name="querySelectorAll"><img name="nodeType"><a id="Node">link</a><iframe srcdoc="frame"></iframe>
<script>
Object.defineProperty(Node.prototype, 'nodeName', { get() { return 'replaced'; } });
JSON.stringify = () => '"replaced"';
Element.prototype.querySelectorAll = Document.prototype.querySelectorAll = () => { throw 1; };
document.title = 'Hostile page';
</script></body></html>"#;

/// All numbers that an answer of the page has, in the order of their names.
#[cfg(not(target_os = "macos"))]
fn numbers(answer: &Value) -> Vec<f64> {
    fn add(value: &Value, all: &mut Vec<f64>) {
        match value {
            Value::Array(items) => items.iter().for_each(|item| add(item, all)),
            Value::Object(items) => {
                let items: BTreeMap<_, _> = items.iter().collect();
                items.values().for_each(|item| add(item, all));
            }
            _ => all.extend(value.as_f64()),
        }
    }
    let mut all = vec![];
    add(&answer["reply"]["result"], &mut all);
    all
}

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
            let mut body = format!(
                r#"<!doctype html><meta charset="utf-8"><script>
                document.title=typeof acquireVsCodeApi === 'undefined' && !window.webkit?.messageHandlers?.ipc
                    ? '{title}' : 'unexpected bridge';
                {nav}
                </script>"#
            );
            if buf[..n].starts_with(b"GET /hostile ") {
                body = HOSTILE.to_owned();
            }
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

async fn cdp(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    session: u32,
    method: &str,
    params: Value,
) -> Value {
    extension(
        view,
        cx,
        json!(["send",session,{"id":100,"method":method,"params":params}]),
    )
    .await
}

/// Run something in the page itself, as its own scripts do.
#[cfg(not(target_os = "macos"))]
async fn in_page(view: &Entity<Workbench>, cx: &mut AsyncApp, script: &str) {
    let ran = view.read_with(cx, |app, _| {
        let Tab::Browser(page) = &app.tabs[app.active] else {
            panic!("Expected an active browser");
        };
        let script = json!({"expression":script});
        page.browser.devtools("Runtime.evaluate", script)
    });
    let ran = ran.await.unwrap();
    assert!(ran.get("exceptionDetails").is_none(), "{ran}");
}

/// The next changes of the page that session 1 hears of.
#[cfg(not(target_os = "macos"))]
async fn changes(view: &Entity<Workbench>, cx: &mut AsyncApp, count: usize) -> Vec<Value> {
    let mut heard = vec![];
    for _ in 0..400 {
        let report = extension(view, cx, json!(["snapshot"])).await;
        let events = report["events"].as_array().unwrap().iter();
        heard.extend(events.map(|event| event[2].clone()));
        if heard.len() >= count {
            break;
        }
        let pause = Duration::from_millis(50);
        cx.background_executor().timer(pause).await;
    }
    assert_eq!(heard.len(), count, "{heard:#?}");
    heard
}

/// The changes of single nodes, and the size of an element.
#[cfg(not(target_os = "macos"))]
async fn follow(view: &Entity<Workbench>, cx: &mut AsyncApp) {
    in_page(
        view,
        cx,
        "var top1 = document.getElementById('top');
         top1.style.cssText = 'width:200px;height:50px;padding:10px;margin:5px;border:0'",
    )
    .await;
    let document = cdp(view, cx, 1, "DOM.getDocument", json!({"depth":-1})).await;
    let body = &document["reply"]["result"]["root"]["children"][1]["children"][1];
    let children = body["children"].as_array().unwrap();
    let (body_id, note) = (&body["nodeId"], &children[0]["nodeId"]);
    let (heading, form) = (&children[1], &children[2]);
    let bold = &heading["children"][1]["children"][0]["nodeId"];

    in_page(
        view,
        cx,
        "top1.className = 'big'; top1.removeAttribute('style'); top1.children[0].firstChild.data = 'small'",
    )
    .await;
    let heading_id = &heading["nodeId"];
    assert_eq!(
        changes(view, cx, 3).await,
        [
            json!({"method":"DOM.attributeModified","params":{"nodeId":heading_id,"name":"class","value":"big"}}),
            json!({"method":"DOM.attributeRemoved","params":{"nodeId":heading_id,"name":"style"}}),
            json!({"method":"DOM.characterDataModified","params":{"nodeId":bold,"characterData":"small"}}),
        ]
    );
    // A node that moves leaves its place first, and a new one is described.
    in_page(
        view,
        cx,
        "document.forms[0].remove(); document.body.prepend(top1);
         var added = document.createElement('p'); added.textContent = 'new'; top1.after(added)",
    )
    .await;
    let heard = changes(view, cx, 4).await;
    let gone = |node: &Value| json!({"method":"DOM.childNodeRemoved","params":{"parentNodeId":body_id,"nodeId":node}});
    assert_eq!(heard[0], gone(&form["nodeId"]));
    assert_eq!(heard[1], gone(heading_id));
    assert_eq!(heard[2]["method"], "DOM.childNodeInserted");
    assert_eq!(heard[2]["params"]["previousNodeId"], 0);
    assert_eq!(heard[2]["params"]["node"]["nodeId"], *heading_id);
    assert_eq!(heard[2]["params"]["node"]["childNodeCount"], 3);
    let new = &heard[3]["params"];
    assert_eq!(new["previousNodeId"], *heading_id);
    assert_eq!(new["node"]["children"][0]["nodeValue"], "new");
    // Its children were not sent this time, so only their number is news.
    in_page(view, cx, "top1.append('more')").await;
    assert_eq!(
        changes(view, cx, 1).await,
        [
            json!({"method":"DOM.childNodeCountUpdated","params":{"nodeId":heading_id,"childNodeCount":4}})
        ]
    );

    in_page(
        view,
        cx,
        "top1.style.cssText = 'width:200px;height:50px;padding:10px;margin:5px;border:0'",
    )
    .await;
    changes(view, cx, 1).await;
    let node = json!({"nodeId":heading_id});
    let measured = cdp(view, cx, 1, "DOM.getBoxModel", node.clone()).await;
    let model = &measured["reply"]["result"]["model"];
    assert_eq!(model["width"], 220, "{measured}");
    assert_eq!(model["height"], 70);
    let side = |quad: &Value| quad[2].as_f64().unwrap() - quad[0].as_f64().unwrap();
    assert_eq!(side(&model["content"]), 200.);
    assert_eq!(side(&model["margin"]), 230.);
    let areas = cdp(view, cx, 1, "DOM.getContentQuads", node).await;
    let areas = areas["reply"]["result"]["quads"].as_array().unwrap();
    assert_eq!((areas.len(), side(&areas[0])), (1, 220.));
    // The script that macOS uses gives the same answers.
    #[cfg(not(target_os = "macos"))]
    {
        use crate::webview::WITHOUT_NATIVE_BOXES;
        in_page(
            view,
            cx,
            "top1.style.cssText = 'width:200px;height:50px;padding:1px 2px 3px 4px;\
             margin:5px 6px 7px 8px;border:solid red;border-width:9px 10px 11px 12px'",
        )
        .await;
        changes(view, cx, 1).await;
        let asks = [
            ("DOM.getBoxModel", heading_id),
            ("DOM.getContentQuads", heading_id),
            ("DOM.getContentQuads", bold),
        ];
        for (method, node) in asks {
            let mut answers = vec![];
            for script in [false, true] {
                WITHOUT_NATIVE_BOXES.set(script);
                answers.push(cdp(view, cx, 1, method, json!({"nodeId":node})).await);
            }
            WITHOUT_NATIVE_BOXES.set(false);
            let [browser, script] = [&answers[0], &answers[1]].map(numbers);
            assert!(!browser.is_empty(), "{method}: {answers:?}");
            let near = |(a, b): (&f64, &f64)| (a - b).abs() < 0.1;
            assert!(
                browser.len() == script.len() && browser.iter().zip(&script).all(near),
                "{method}: {answers:?}"
            );
        }
    }
    let nothing = cdp(view, cx, 1, "DOM.getBoxModel", json!({"nodeId":note})).await;
    assert_eq!(
        nothing["reply"]["error"]["message"],
        "Could not compute box model."
    );
    let removed = json!({"nodeId":form["nodeId"]});
    let removed = cdp(view, cx, 1, "DOM.getBoxModel", removed).await;
    let message = removed["reply"]["error"]["message"].as_str().unwrap();
    assert!(message.contains("Could not find node"), "{removed}");

    // Someone who asks for the document again hears of what comes next, too.
    for turn in 0..10 {
        cdp(view, cx, 1, "DOM.getDocument", json!({"depth":-1})).await;
        in_page(view, cx, &format!("top1.title = '{turn}'")).await;
        let heard = changes(view, cx, 1).await;
        assert_eq!(heard[0]["params"]["value"], turn.to_string());
    }
    // The page waits for the next change, so nobody has to ask again and again.
    let looks = |cx: &AsyncApp| view.read_with(cx, |app, _| app.browsers.looks.get());
    let before = looks(cx);
    let pause = Duration::from_secs(1);
    cx.background_executor().timer(pause).await;
    let asked = looks(cx) - before;
    assert!(asked <= 1, "asked {asked} times");

    // Nothing more comes after the session stops to listen.
    cdp(view, cx, 1, "DOM.disable", json!({})).await;
    in_page(view, cx, "top1.className = 'silent'").await;
    let pause = Duration::from_millis(300);
    cx.background_executor().timer(pause).await;
    changes(view, cx, 0).await;
}

// The tab shows the hostile page. Session 0 was approved for a blank page.
async fn inspect(view: &Entity<Workbench>, cx: &mut AsyncApp) {
    let refused = cdp(view, cx, 0, "DOM.getDocument", json!({})).await;
    let message = refused["reply"]["error"]["message"].as_str().unwrap();
    assert!(message.contains("Start a new session"), "{refused}");
    let attached = extension(view, cx, json!(["attach", 0])).await;
    assert_eq!(attached["session"], 1, "{attached}");

    let document = cdp(view, cx, 1, "DOM.getDocument", json!({"depth":-1})).await;
    let root = &document["reply"]["result"]["root"];
    assert_eq!(root["nodeName"], "#document", "{document}");
    assert_eq!(root["children"][0]["nodeName"], "html");
    let html = &root["children"][1];
    assert_eq!(html["attributes"], json!(["lang", "en"]));
    let body = &html["children"][1];
    assert_eq!(body["nodeName"], "BODY");
    assert_eq!(body["attributes"], json!(["data-note", "1 & 2 😀"]));
    assert_eq!(body["children"][0]["nodeValue"], " note ");
    let form = &body["children"][2];
    assert_eq!(form["nodeName"], "FORM");
    assert_eq!(form["childNodeCount"], 3);
    let frame = body["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["nodeName"] == "IFRAME")
        .unwrap();
    assert!(frame.get("contentDocument").is_none());

    let query = json!({"nodeId":root["nodeId"],"selector":"#top, input"});
    let found = cdp(view, cx, 1, "DOM.querySelectorAll", query).await;
    let ids = found["reply"]["result"]["nodeIds"].as_array().unwrap();
    assert_eq!(ids.len(), 4, "{found}");
    let heading = json!({"nodeId":ids[0]});
    let outer = cdp(view, cx, 1, "DOM.getOuterHTML", heading.clone()).await;
    assert_eq!(
        outer["reply"]["result"]["outerHTML"],
        r#"<h1 id="top">Hello <b>big</b> world</h1>"#
    );
    let attributes = cdp(view, cx, 1, "DOM.getAttributes", json!({"nodeId":ids[1]})).await;
    assert_eq!(
        attributes["reply"]["result"]["attributes"],
        json!(["name", "attributes", "value", "shadow"])
    );
    let children = cdp(view, cx, 1, "DOM.requestChildNodes", heading.clone()).await;
    let nodes = children["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event[2]["method"] == "DOM.setChildNodes")
        .unwrap();
    assert_eq!(nodes[2]["params"]["nodes"].as_array().unwrap().len(), 3);
    let invalid = json!({"nodeId":root["nodeId"],"selector":"')+alert(1)"});
    let invalid = cdp(view, cx, 1, "DOM.querySelector", invalid).await;
    assert_eq!(
        invalid["reply"]["error"]["message"],
        "DOM Error while querying"
    );

    // A reload keeps the address but replaces every node.
    let loads = |app: &Workbench| {
        let Tab::Browser(page) = &app.tabs[app.active] else {
            panic!("Expected an active browser");
        };
        page.loads()
    };
    let before = view.read_with(cx, |app, _| loads(app));
    let mut events = cdp(view, cx, 1, "Page.reload", json!({})).await["events"].clone();
    wait_until!(view, cx, |app: &Workbench, _: &App| loads(app) > before);
    let after = extension(view, cx, json!(["snapshot"])).await["events"].clone();
    events
        .as_array_mut()
        .unwrap()
        .extend(after.as_array().unwrap().iter().cloned());
    assert!(
        events
            .as_array()
            .unwrap()
            .contains(&json!(["cdp",1,{"method":"DOM.documentUpdated","params":{}}])),
        "{events}"
    );
    let stale = cdp(view, cx, 1, "DOM.getOuterHTML", heading).await;
    assert_eq!(
        stale["reply"]["error"]["message"],
        "Document needs to be requested first"
    );
    let fresh = cdp(view, cx, 1, "DOM.getDocument", json!({"depth":1})).await;
    assert_eq!(fresh["reply"]["result"]["root"]["childNodeCount"], 2);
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
    enter(cx, format!("{base}/hostile"));
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs[app.active]
        .title()
        == "Hostile page");
    inspect(view, cx).await;
    #[cfg(not(target_os = "macos"))]
    follow(view, cx).await;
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

    // A link to this computer opens in a tab only if a setting says so.
    let page = format!("{base}/second");
    let follow = |cx: &mut AsyncApp, url: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_page(url, sites::From::User, false, w, cx)
            })
            .unwrap();
    };
    follow(cx, &page);
    view.update(cx, |app, cx| {
        assert_eq!(app.tabs[app.active].tab_id(), original);
        let key = "workbench.browser.openLocalhostLinks";
        app.set_preference(false, key, json!(true), cx);
    });
    follow(cx, "https://example.org/second");
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs[app.active].tab_id(), original);
    });
    follow(cx, &page);
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs[app.active]
        .title()
        == "Second page");
    println!(
        "Verified browser isolation, approvals, editor placement, navigation, URL changes, DOM inspection and changes, measured elements, session events, disposal and links to this computer."
    );
}
