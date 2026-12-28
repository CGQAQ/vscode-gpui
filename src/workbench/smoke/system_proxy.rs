//! The proxy that the system has. A small server on this computer plays the
//! proxy, and also has the script that names it. Nothing leaves the computer.
use super::*;
use gpui::AsyncApp;
use std::{
    io::{BufRead as _, BufReader},
    net::{TcpListener, TcpStream},
    sync::mpsc,
};

const HELLO: &str = "Hello from the proxy";

const CLIENT: &str = "const { commands, window } = require('vscode');
const http = require('node:http');
exports.activate = context => {
  const status = window.createStatusBarItem();
  status.show();
  const get = url => new Promise((resolve, reject) => http.get(url, async answer => {
    let text = '';
    for await (const part of answer) text += part;
    resolve(text);
  }).on('error', reject));
  context.subscriptions.push(status, commands.registerCommand('pages.fetch', async () => {
    const texts = [
      await fetch('http://page.invalid/fetch').then(answer => answer.text()).catch(error => String(error.cause ?? error)),
      await get('http://page.invalid/get').catch(String),
    ];
    status.text = texts.join(' + ');
  }));
};
";

/// The first line of what a program asks for. The rest is of no interest.
fn head(reader: &mut BufReader<TcpStream>) -> String {
    let mut first = String::new();
    reader.read_line(&mut first).unwrap();
    let mut line = first.clone();
    while !line.trim().is_empty() {
        line.clear();
        reader.read_line(&mut line).unwrap();
    }
    first.trim().to_owned()
}

fn answer(mut stream: TcpStream, port: u16, told: &mpsc::Sender<String>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut first = head(&mut reader);
    told.send(first.clone()).unwrap();
    if first.starts_with("CONNECT page.invalid:80 ") {
        stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        first = head(&mut reader);
    }
    let (status, text) = if first.starts_with("GET /proxy.pac ") {
        let script = format!(
            "function FindProxyForURL(url, host) {{\n  return 'PROXY 127.0.0.1:{port}';\n}}\n"
        );
        ("200 OK", script)
    } else if first.starts_with("GET ") {
        ("200 OK", HELLO.to_owned())
    } else {
        ("403 Closed", String::new())
    };
    let kind = "application/x-ns-proxy-autoconfig";
    let length = text.len();
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{text}"
    );
}

/// A server that answers for all others, and the first lines that it gets.
fn serve() -> (u16, mpsc::Receiver<String>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let (told, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let told = told.clone();
            let stream = stream.unwrap();
            std::thread::spawn(move || answer(stream, port, &told));
        }
    });
    (port, lines)
}

pub(super) fn launch(root: &Path) -> Launch {
    let dir = root.with_file_name("pages");
    fs::create_dir_all(&dir).unwrap();
    let package = json!({"name":"pages", "displayName":"Pages", "publisher":"fixture", "version":"1.0.0",
        "engines":{"vscode":"*"}, "main":"./extension.cjs", "activationEvents":["*"],
        "contributes":{"commands":[{"command":"pages.fetch", "title":"Pages: Fetch"}]}});
    fs::write(dir.join("package.json"), package.to_string()).unwrap();
    fs::write(dir.join("extension.cjs"), CLIENT).unwrap();
    let folder = root.with_file_name("proxied");
    fs::create_dir_all(&folder).unwrap();
    Launch {
        project: workspace::Project::open(vec![folder]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![dir],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let (port, lines) = serve();
    let place = format!("127.0.0.1:{port}");
    let has_scripts = !cfg!(target_os = "linux");
    if has_scripts {
        // The script knows better than the proxy beside it.
        let script = format!("http://{place}/proxy.pac");
        crate::proxies::pretend("127.0.0.1:9", Some(script));
    } else {
        crate::proxies::pretend(&place, None);
    }
    cx.update(answers::install_all);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.pages"));

    // An extension gets its pages through the proxy.
    view.read_with(cx, |app, _| app.execute("pages.fetch"));
    let wanted = format!("{HELLO} + {HELLO}");
    wait_for!(|app: &Workbench, _: &App| app.status.iter().any(|one| one.entry.text == wanted));
    let asked: Vec<_> = lines.try_iter().collect();
    let count = |start: &str| asked.iter().filter(|line| line.starts_with(start)).count();
    // The script is only read once, and the window keeps its answer.
    assert_eq!(
        count("GET /proxy.pac "),
        usize::from(has_scripts),
        "{asked:?}"
    );
    assert_eq!(count("GET http://page.invalid/get "), 1, "{asked:?}");
    assert!(count("CONNECT page.invalid:80 ") + count("GET http://page.invalid/fetch ") == 1);

    // So does the window itself, which says when nobody lets it through.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.search_for_extensions("stripes", w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.gallery.error.is_some() && !app.gallery.searching);
    let error = view.read_with(cx, |app, _| app.gallery.error.clone().unwrap());
    assert!(error.starts_with("Could not reach Open VSX"), "{error}");
    assert!(error.contains("proxy"), "{error}");
    let asked: Vec<_> = lines.try_iter().collect();
    let registry = "CONNECT open-vsx.org:443 HTTP/1.1";
    assert!(asked.iter().any(|line| line == registry), "{asked:?}");
    draw(cx, "system-proxy-refused");
    println!(
        "Verified a proxy that a script of the system names, for pages of an extension and for the gallery."
    );
}
