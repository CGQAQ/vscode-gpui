//! Schemas from a server on this computer, what the status bar says about them
//! and how a place on the web gets trusted.
use super::*;
use crate::host::StatusPart;
use gpui::AsyncApp;
use std::io::Read as _;

const SCHEMA: &str = r#"{"type":"object","properties":{
    "soup": {"type":"string","description":"The soup of the day.","enum":["Tomato","Pumpkin"]},
    "price": {"type":"number"}}}"#;
const FAR: &str = "https://menus.example.test/menu.json";

/// A server that knows one schema.
fn serve() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut asked = [0; 4096];
            let size = stream.read(&mut asked).unwrap_or_default();
            let known = asked[..size].starts_with(b"GET /menu.json ");
            let (status, body) = if known {
                ("200 OK", SCHEMA)
            } else {
                ("404 Not Found", "")
            };
            let head = format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: ");
            let _ = write!(stream, "{head}{}\r\n\r\n{body}", body.len());
        }
    });
    port
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("menus");
    fs::create_dir_all(&base).unwrap();
    let near = format!("http://127.0.0.1:{}/menu.json", serve());
    let menu = |url: &str| format!("{{\n  \"$schema\": \"{url}\",\n  \"soup\": 3\n}}\n");
    fs::write(base.join("near.json"), menu(&near)).unwrap();
    fs::write(base.join("far.json"), menu(FAR)).unwrap();
    Launch {
        files: vec![base.join("near.json").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![],
    }
}

/// The command and the details of an entry in the status bar.
fn status<'a>(app: &'a Workbench, wanted: &str) -> Option<(&'a host::LanguageStatusItem, u64)> {
    let has = |part: &StatusPart| matches!(part, StatusPart::Text { text } if text == wanted);
    let state = &app.language_status;
    let mut items = state.items.iter();
    let item = items.find(|item| item.parts.iter().any(has))?;
    Some((item, state.revision))
}

fn told(app: &Workbench, text: &str) -> bool {
    app.problems.iter().any(|p| p.message.contains(text))
}

fn entries(app: &Workbench) -> Vec<&host::PickItem> {
    match &app.picker {
        Some(Picker::Extension { items, .. }) => items.iter().flatten().collect(),
        _ => vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let press = |cx: &mut AsyncApp, text: &str| {
        view.read_with(cx, |app, _| {
            let (item, revision) = status(app, text).unwrap();
            app.send(json!({"type":"languageStatusAction","id":item.id,"revision":revision}));
        });
    };

    wait_for!(|app: &Workbench, _: &App| told(app, "Incorrect type"));
    wait_for!(|app: &Workbench, _: &App| status(app, "Schema validated").is_some());
    draw(cx, "");
    let at = view.read_with(cx, |app, _| app.language_status.indicator.unwrap());
    click(cx, at.x.into(), at.y.into());
    draw(cx, "json-schemas-status");
    key(cx, "escape");
    // The server can say it once more, and then its old command is gone.
    let revision = |app: &Workbench| app.language_status.revision;
    let mut last = None;
    while last != Some(view.read_with(cx, |app, _| revision(app))) {
        last = Some(view.read_with(cx, |app, _| revision(app)));
        let pause = Duration::from_millis(400);
        cx.background_executor().timer(pause).await;
    }
    press(cx, "Schema validated");
    wait_for!(|app: &Workbench, _: &App| entries(app).len() > 1);
    view.read_with(cx, |app, _| {
        assert!(entries(app)[0].label.ends_with("/menu.json"));
    });
    draw(cx, "json-schemas-list");
    key(cx, "escape");

    // Nobody asks this server before the user trusts it.
    let far = root.with_file_name("menus").join("far.json");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let at = Pos {
                line: 1,
                character: 16,
            };
            assert!(app.open_file(&far, Some(at), w, cx));
            app.focus_editor(w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| told(app, "is untrusted"));
    wait_for!(|app: &Workbench, _: &App| {
        status(app, "Schema download issue").is_some_and(|(s, _)| s.detail == "Location untrusted")
    });
    draw(cx, "");
    key(cx, "cmd-.");
    wait_for!(|app: &Workbench, _: &App| app.action_list.is_about("Quick Fix"));
    draw(cx, "json-schemas-fix");
    view.read_with(cx, |app, _| {
        assert_eq!(app.action_list.titles()[0], "Configure Trusted Domains...");
    });
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| entries(app).len() == 3);
    draw(cx, "json-schemas-trust");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        let known = app.settings.user.get("json.schemaDownload.trustedDomains");
        known.is_some_and(|sites| sites["https://menus.example.test"] == true)
    });
    // This program has no way to the internet, which is another problem.
    wait_for!(|app: &Workbench, _: &App| told(app, "This test has no connection"));
    draw(cx, "json-schemas-setting");
    println!(
        "Verified a schema from a server, the list of schemas, and a site that is only asked after the user trusts it."
    );
}
