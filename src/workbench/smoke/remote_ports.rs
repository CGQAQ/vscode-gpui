//! Ports of a window for "another computer". Programs there answer with their
//! names, and the window reaches them at other addresses.
use super::*;
use crate::{
    remote,
    workbench::{distant::Reach, terminals::profiles},
};
use gpui::AsyncApp;
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::OnceLock,
};

/// Where the programs listen.
static SITES: OnceLock<[u16; 3]> = OnceLock::new();

/// A program that says its name to everybody.
fn site(name: &'static str) -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().map_while(Result::ok) {
            let _ = stream.read(&mut [0; 1000]);
            let length = name.len();
            let head = "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length:";
            let _ = write!(stream, "{head} {length}\r\n\r\n{name}");
        }
    });
    port
}

fn read(address: &str) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(address)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(b"GET / HTTP/1.1\r\nHost: there\r\n\r\n")?;
    let mut text = String::new();
    stream.read_to_string(&mut text)?;
    Ok(text)
}

fn folder() -> PathBuf {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let path = there.join("files").to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    remote::path("test+box", &path).unwrap()
}

pub(super) fn launch(cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install_all(cx);
    answers::expect(cx, question, "Trust Workspace");
    let sites = *SITES.get_or_init(|| [site("first"), site("second"), site("third")]);
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    let node = std::env::var("CODE_GPUI_NODE").expect("a program that both sides have");
    let shell = json!({"path": node, "args": [fixture.join("shell.mjs")]});
    let settings = json!({
        (profiles::key("defaultProfile")): "Usual",
        (profiles::key("profiles")): { "Usual": shell },
        "remote.portsAttributes": {
            (sites[1].to_string()): {"label": "Site"},
            (sites[2].to_string()): {"onAutoForward": "ignore"},
        },
    });
    // The extension host reads them, too, and it only knows the usual place.
    let data = std::env::var_os("CODE_GPUI_DATA_DIR").expect("data of its own");
    let file = Path::new(&data).join("settings.json");
    fs::write(file, settings.to_string()).unwrap();
    Launch {
        project: workspace::Project::single(folder()),
        files: vec![],
        extensions: vec![fixture],
        disable_extensions: false,
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let [first, second, third] = *SITES.get().unwrap();
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let find = |app: &Workbench, port: u16| {
        let mut all = app.ports.all.iter();
        all.find(|one| one.port == port).cloned()
    };
    let address = |cx: &mut AsyncApp, port: u16| {
        let found = view.read_with(cx, |app, _| find(app, port).unwrap());
        // This computer has the number already.
        assert!(!found.address.ends_with(&format!(":{port}")));
        found.address
    };
    let says = |cx: &mut AsyncApp, text: String| {
        view.update(cx, |app, cx| {
            let term = app.active_terminal().unwrap().clone();
            term.update(cx, |term, cx| term.run_text(&text, true, false, cx));
        });
    };
    let notice = |app: &Workbench, start: &str| {
        let mut all = app.notices.list.items().iter();
        let found = all.find(|notice| notice.text.raw.starts_with(start));
        found.map(|notice| (notice.id, notice.text.raw.clone()))
    };

    wait_for!(|app: &Workbench, cx: &App| {
        app.distant.reach() == Reach::Here && answers::done(cx) && app.is_settled()
    });
    run(cx, LIST_PORTS);
    draw(cx, "remote-ports-none");
    view.read_with(cx, |app, _| {
        let (count, tip) = app.ports_note().unwrap();
        assert_eq!((&*count, &*tip), ("0", "No Ports Forwarded"));
    });

    // The user names a port.
    run(cx, ports::ADD);
    wait_for!(|app: &Workbench, _: &App| app.ports.edit.is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let text = first.to_string();
            (app.ports.input).update(cx, |input, cx| input.set_value(text, w, cx));
        })
        .unwrap();
    draw(cx, "");
    key(cx, "enter");
    wait_for!(move |app: &Workbench, _: &App| find(app, first).is_some());
    let at = address(cx, first);
    let text = cx.background_spawn({
        let at = at.clone();
        async move { read(&at) }
    });
    assert!(text.await.unwrap().ends_with("first"));

    // A program prints where it is.
    run(cx, "terminalNew");
    wait_for!(|app: &Workbench, cx: &App| {
        let term = app.active_terminal();
        term.is_some_and(|term| term.read(cx).contents().contains("there"))
    });
    says(cx, format!("print ready on http://127.0.0.1:{second}/"));
    wait_for!(move |app: &Workbench, _: &App| find(app, second).is_some());
    let start = format!("Your application (Site) running on port {second} is available.");
    wait_for!(|app: &Workbench, _: &App| notice(app, &start).is_some());
    run(cx, LIST_PORTS);
    draw(cx, "remote-ports");
    let at = address(cx, second);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(find(app, second).unwrap().origin, "Auto Forwarded");
            let (id, _) = notice(app, &start).unwrap();
            app.press_notice(id, 0, w, cx);
        })
        .unwrap();
    let opened = format!("Open link: http://{at}");
    wait_for!(|app: &Workbench, _: &App| notice(app, &opened).is_some());

    // A link that nobody has forwarded before.
    run(cx, "terminal");
    says(cx, format!("print or http://localhost:{third}/page"));
    wait_for!(|app: &Workbench, cx: &App| {
        let term = app.active_terminal().unwrap().read(cx);
        term.contents().contains("\nor http")
    });
    draw(cx, "");
    view.read_with(cx, |app, _| assert!(find(app, third).is_none()));
    run(cx, "workbench.action.terminal.openUrlLink");
    wait_for!(move |app: &Workbench, _: &App| find(app, third).is_some());
    let opened = format!("Open link: http://{}/page", address(cx, third));
    wait_for!(|app: &Workbench, _: &App| notice(app, &opened).is_some());

    // The end of a port is the end of its address.
    run(cx, LIST_PORTS);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let row = ports::Row::Port(find(app, second).unwrap().key);
            app.choose_port(row, w, cx);
        })
        .unwrap();
    draw(cx, "");
    key(cx, "delete");
    wait_for!(move |app: &Workbench, _: &App| find(app, second).is_none());
    assert!(cx.background_spawn(async move { read(&at) }).await.is_err());
    println!(
        "Verified ports of another computer: one that the user forwards, one that a program prints, its message, a link that leads to one, and an end."
    );
}
