//! A sign-in to a proxy, once for extensions and for the window. A small
//! server on this computer plays the proxy. Nothing leaves the computer.
use super::*;
use crate::proxies::sign_in::Password;
use gpui::{AnyWindowHandle, AsyncApp};
use std::{
    io::{BufRead as _, BufReader},
    net::{TcpListener, TcpStream},
    sync::mpsc,
};

const HELLO: &str = "Hello from behind the proxy";

const CLIENT: &str = "const { commands, window } = require('vscode');
exports.activate = context => {
  const status = window.createStatusBarItem();
  status.show();
  const visit = () => fetch('http://page.invalid/').then(answer => answer.text(), error => String(error.cause ?? error));
  context.subscriptions.push(status, commands.registerCommand('visits.start', async () => {
    // Several at once still ask only once.
    status.text = (await Promise.all([visit(), visit()])).join(' + ');
  }));
};
";

/// What a program asks for, and what it says about its user.
fn head(reader: &mut BufReader<TcpStream>) -> Option<(String, Option<String>)> {
    let mut lines = vec![];
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line.trim().is_empty() {
            break;
        }
        lines.push(line.trim().to_owned());
    }
    let said = lines.iter().find_map(|line| {
        let (name, value) = line.split_once(": ")?;
        name.eq_ignore_ascii_case("proxy-authorization")
            .then(|| value.to_owned())
    });
    Some((lines.swap_remove(0), said))
}

type Heard = (String, Option<String>);

fn answer(mut stream: TcpStream, right: &str, told: &mpsc::Sender<Heard>) -> Option<()> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let (first, said) = head(&mut reader)?;
    told.send((first.clone(), said.clone())).ok()?;
    let text = if said.as_deref() != Some(right) {
        "HTTP/1.1 407 Who are you?\r\nProxy-Authenticate: Basic realm=\"Office\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
    } else if first.starts_with("CONNECT page.invalid:80 ") {
        stream.write_all(b"HTTP/1.1 200 Come in\r\n\r\n").ok()?;
        head(&mut reader)?;
        let length = HELLO.len();
        format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{HELLO}")
    } else {
        "HTTP/1.1 403 Closed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
    };
    stream.write_all(text.as_bytes()).ok()
}

/// A proxy that lets one user in, and what it hears.
fn serve(right: String) -> (u16, mpsc::Receiver<Heard>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let (told, heard) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (told, right) = (told.clone(), right.clone());
            std::thread::spawn(move || answer(stream, &right, &told));
        }
    });
    (port, heard)
}

pub(super) fn launch(root: &Path) -> Launch {
    let dir = root.with_file_name("visits");
    fs::create_dir_all(&dir).unwrap();
    let package = json!({"name":"visits", "displayName":"Visits", "publisher":"fixture", "version":"1.0.0",
        "engines":{"vscode":"*"}, "main":"./extension.cjs", "activationEvents":["*"],
        "contributes":{"commands":[{"command":"visits.start", "title":"Visits: Start"}]}});
    fs::write(dir.join("package.json"), package.to_string()).unwrap();
    fs::write(dir.join("extension.cjs"), CLIENT).unwrap();
    let folder = root.with_file_name("office");
    fs::create_dir_all(&folder).unwrap();
    Launch {
        project: workspace::Project::open(vec![folder]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![dir],
    }
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let user = |password: &str| Password {
        user: "me".into(),
        password: password.into(),
    };
    let (port, heard) = serve(user("right").header());
    let place = format!("127.0.0.1:{port}");
    crate::proxies::pretend(&place, None);
    cx.update(answers::install_all);
    let entered = handle.update(cx, |_, w, cx| windows::enter(view, w, cx));
    entered.unwrap();
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.visits"));

    // An extension wants a page. The first password is wrong.
    let question = format!("Sign in to the proxy {place}?");
    cx.update(|cx| answers::expect(cx, &question, "Sign In…"));
    view.read_with(cx, |app, _| app.execute("visits.start"));
    let asks = |field: &'static str| {
        move |app: &Workbench, cx: &App| {
            let masked = app.query.read(cx).presentation().is_masked();
            matches!(&app.picker, Some(Picker::Extension { placeholder: Some(text), .. })
                if text == field && masked == (field == "Password"))
        }
    };
    let enter = |cx: &mut AsyncApp, text: &'static str| {
        for at in 0..text.len() {
            key(cx, &text[at..=at]);
        }
        view.read_with(cx, |app, cx| {
            let query = app.query.read(cx);
            assert_eq!(query.value().len(), text.len());
            assert!(!query.presentation().is_masked() || !query.is_copyable());
        });
    };
    wait_for!(asks("Name"));
    enter(cx, "me");
    key(cx, "enter");
    wait_for!(asks("Password"));
    enter(cx, "wrong");
    draw(cx, "proxy-auth-password");
    let question = format!("The proxy {place} did not accept the sign-in. Try again?");
    cx.update(|cx| answers::expect(cx, &question, "Sign In…"));
    key(cx, "enter");
    // The name is still there.
    wait_for!(asks("Name"));
    view.read_with(cx, |app, cx| assert_eq!(app.query.read(cx).value(), "me"));
    key(cx, "enter");
    wait_for!(asks("Password"));
    enter(cx, "right");
    key(cx, "enter");
    let wanted = format!("{HELLO} + {HELLO}");
    wait_for!(|app: &Workbench, _: &App| app.status.iter().any(|one| one.entry.text == wanted));
    view.read_with(cx, |app, cx| {
        let query = app.query.read(cx);
        assert!(query.value().is_empty() && !query.presentation().is_masked());
    });
    let all: Vec<_> = heard.try_iter().collect();
    assert_eq!(all[0].1, None);
    for password in ["wrong", "right"] {
        let said = Some(user(password).header());
        assert!(all.iter().any(|(_, one)| *one == said), "{all:?}");
    }

    // The window knows it now as well. This proxy has no way to Open VSX.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.search_for_extensions("stripes", w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.gallery.error.is_some() && !app.gallery.searching);
    let error = view.read_with(cx, |app, _| app.gallery.error.clone().unwrap());
    assert!(error.contains("status 403"), "{error}");
    let all: Vec<_> = heard.try_iter().collect();
    let registry = "CONNECT open-vsx.org:443 HTTP/1.1".to_owned();
    assert_eq!(all[0], (registry, Some(user("right").header())));
    assert!(cx.update(|cx| answers::done(cx)));
    println!(
        "Verified a sign-in to a proxy with a wrong and a right password, once for an extension and the gallery."
    );
}
