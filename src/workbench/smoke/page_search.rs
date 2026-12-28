//! Find in a browser tab with the script that counts and marks the matches.
//! WebView2 has a search of its own, which this turns off.
use super::*;
use gpui::AsyncApp;
use std::{
    io::{Read, Write},
    net::TcpListener,
};

/// Words over several elements, blanks, hidden and folded parts, elements
/// that hide the properties of a form, a frame, and parts out of sight.
const PAGE: &str = r#"<!doctype html><title>Search</title>
<style>.box { height: 60px; overflow: auto } .off { display: none } .hid { visibility: hidden }</style>
<h1>A nee<b>dle</b> in
   the    hay</h1>
<p>NEEDLE and nee<br>dle, nee<wbr>dle and nee&shy;dle</p>
<div>nee</div><div>dle</div>
<p class="off">needle</p><p class="hid">needle <i style="visibility:visible">needle</i></p>
<details><summary>more</summary>needle</details>
<form><input name="childNodes"><input name="parentNode"><input name="nodeType"><span>needle</span></form>
<div class="box"><div style="height:900px">top</div><pre>one
two needle
three</pre></div>
<div id="host"><em>slotted needle</em></div>
<iframe srcdoc="<div style='height:2000px'>x</div><p>a needle in a frame</p>" style="height:100px"></iframe>
<div style="height:3000px"></div><p>It’s the last “needle”.&nbsp;The end</p>
<script>
const needle = 'needle';
document.getElementById('host').attachShadow({ mode: 'open' }).innerHTML = '<p>shadow <slot></slot> needle</p>';
</script>"#;
const ALL: usize = 11;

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

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($what:expr, $condition:expr) => {{
            draw(cx, "");
            for _ in 0..200 {
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(50);
                cx.background_executor().timer(pause).await;
            }
            let now = view.read_with(cx, |app, _| page(app).found());
            assert!(view.read_with(cx, $condition), "{}: {now:?}", $what);
            draw(cx, "");
        }};
    }
    #[cfg(windows)]
    crate::webview::WITHOUT_NATIVE_FIND.set(true);
    let address = server();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_aside(&address, false, w, cx).unwrap();
        })
        .unwrap();
    wait_for!("the page", |app: &Workbench, _: &App| page(app).title
        == "Search"
        && !page(app).loads_now());
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    // What the page says, from a place beside its own scripts.
    let ask = async |cx: &mut AsyncApp, script: &str| {
        let script = script.to_owned();
        let answer = view.read_with(cx, |app, _| page(app).browser.inspect(script, None));
        answer.unwrap().await.unwrap()
    };
    let search = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let field = page(app).find_field().unwrap();
                field.update(cx, |field, cx| {
                    field.focus(w, cx);
                    field.replace_all(text, w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let found = |at: usize, count: usize| {
        move |app: &Workbench, _: &App| page(app).found() == Some((at, count))
    };

    run(cx, browsers::FIND);
    wait_for!("the widget", |app: &Workbench, _: &App| page(app)
        .find_field()
        .is_some());
    search(cx, "needle");
    wait_for!("the first match", found(1, ALL));
    draw(cx, "page-search");
    for at in 2..=ALL {
        key(cx, "enter");
        wait_for!(format!("match {at}"), found(at, ALL));
    }
    let end = ask(cx, "String(scrollY > 2000)").await;
    assert_eq!(end, "true", "the last match is in sight");
    draw(cx, "page-search-last");
    key(cx, "enter");
    wait_for!("the first one again", found(1, ALL));
    key(cx, "shift-enter");
    wait_for!("the last one again", found(ALL, ALL));

    // Blanks, quotes and signs of patterns mean what a person sees.
    for (text, count) in [
        ("needle in the hay", 1),
        ("two needle", 1),
        ("one two", 0),
        (".*", 0),
        ("It's the last \"needle\". The", 1),
    ] {
        search(cx, "nowhere");
        wait_for!("nothing", found(0, 0));
        search(cx, text);
        wait_for!(text, found(count.min(1), count));
    }
    let marks = "String(CSS.highlights.size + document.adoptedStyleSheets.length)";
    assert_eq!(ask(cx, marks).await, "3");

    // The match stays selected, and the marks go away.
    key(cx, "escape");
    wait_for!("no widget", |app: &Workbench, _: &App| page(app)
        .find_field()
        .is_none());
    assert_eq!(ask(cx, marks).await, "0");
    let selected = ask(cx, "String(getSelection())").await;
    assert_eq!(
        selected.replace('\u{a0}', " "),
        "It’s the last “needle”. The"
    );
    println!(
        "Verified find in a browser tab with a script: words over several elements, blanks, hidden parts, frames, shadow trees, scrolling and the selection at the end."
    );
}
