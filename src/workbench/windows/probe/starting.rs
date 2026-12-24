//! What the options of a start do, and what further starts ask of a window that
//! is open. Those are processes of their own, as a terminal starts them.
use super::*;
use crate::workbench::profiles::Ask;
use std::{
    ffi::OsString,
    io::{Read as _, Write as _},
    net::{TcpListener, TcpStream},
    process::{Command, Stdio},
    time::Instant,
};

const CHANGE: &str = "one, two";

/// Start the app again. It must end without a window of its own.
pub(super) async fn call(
    cx: &mut AsyncApp,
    input: &'static str,
    args: Vec<OsString>,
) -> (String, String) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(&args);
    command.stdin(if input.is_empty() {
        Stdio::null()
    } else {
        Stdio::piped()
    });
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let done = cx.background_spawn(async move {
        let mut child = command.spawn().unwrap();
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input.as_bytes()).unwrap();
        }
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(40) {
                child.kill().unwrap();
                panic!("{args:?} goes on");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let mut texts = [String::new(), String::new()];
        let mut out = child.stdout.take().unwrap();
        out.read_to_string(&mut texts[0]).unwrap();
        let mut err = child.stderr.take().unwrap();
        err.read_to_string(&mut texts[1]).unwrap();
        assert!(child.wait().unwrap().success(), "{args:?}: {texts:?}");
        texts.map(|text| text.replace("\r\n", "\n"))
    });
    let [out, err] = done.await;
    (out, err)
}

fn extension(folder: &Path, name: &str) -> PathBuf {
    let dir = folder.join(name);
    fs::create_dir_all(&dir).unwrap();
    let manifest = json!({"name":name, "publisher":"local", "version":"1.0.0", "main":"./index.cjs",
        "engines":{"vscode":"^1.90.0"}, "activationEvents":["*"]});
    fs::write(dir.join("package.json"), manifest.to_string()).unwrap();
    let code = "const v = require('vscode');
        exports.activate = context => {
            const log = v.window.createOutputChannel('Log', { log: true });
            context.subscriptions.push(log);
            v.window.setStatusBarMessage(context.extension.id + ' has the level ' + log.logLevel);
        };";
    fs::write(dir.join("index.cjs"), code).unwrap();
    dir
}

fn folders(app: &Workbench) -> Vec<String> {
    let folders = app.workspace.project.folders.iter();
    folders.map(|folder| folder.name.clone()).collect()
}

fn says(cx: &App, text: &str) -> bool {
    items(cx).iter().any(|item| {
        let mut status = item.1.read(cx).status.iter();
        status.any(|item| item.entry.text == text)
    })
}

fn recent(dir: &Path) -> String {
    fs::read_to_string(dir.join("recent.json")).unwrap_or_default()
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let [one, two, three] = ["one", "two", "three"].map(|name| base.join(name));
    for folder in [&one, &two, &three] {
        fs::create_dir_all(folder).unwrap();
    }
    fs::write(three.join("a.txt"), "first\nsecond\n").unwrap();
    let data = settings::profile().unwrap();

    // A start with options, one of them for a file that isn't there.
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = port.local_addr().unwrap().port();
    let new = one.join("new.txt");
    let port_text = port.to_string();
    let args: Vec<OsString> = vec![
        "--disable-workspace-trust".into(),
        "--skip-add-to-recently-opened".into(),
        "--disable-extension".into(),
        "LOCAL.quiet".into(),
        "--log".into(),
        "local.loud:trace".into(),
        "--inspect-extensions".into(),
        port_text.into(),
        "--extension".into(),
        extension(&base, "loud").into(),
        "--extension".into(),
        extension(&base, "quiet").into(),
        "--goto".into(),
        format!("{}:3", new.display()).into(),
    ];
    let launch = crate::cli::pretend(&args).unwrap();
    cx.update(|cx| start(launch, Ask::Usual, false, None, cx));
    let mut item = count(cx, 1, "the first window").await.remove(0);
    settled(cx, "the extension that is on", |cx| {
        says(cx, "local.loud has the level 1")
    })
    .await;
    with(cx, &item, |app, _, _| {
        assert_eq!(folders(app), ["one"]);
        assert!(app.trust.trusted && !app.is_loaded("local.quiet"));
        let reason = app.disabled_reason("local.quiet").unwrap();
        assert!(reason.contains("--disable-extension"), "{reason}");
        let doc = app.tabs[app.active].doc().unwrap();
        assert!(doc.path.as_ref() == Some(&new) && doc.unwritten && doc.dirty());
    });
    assert!(TcpStream::connect(("127.0.0.1", port)).is_ok());
    assert!(!new.exists() && recent(&data).is_empty());
    draw(cx, &item, "starting-new-file");
    write_text(cx, &item, "written\n");
    assert!(!new.exists());
    with(cx, &item, |app, w, cx| {
        app.save(app.active, None, w, cx).unwrap()
    });
    settled(cx, "the new file", |cx| {
        let app = item.1.read(cx);
        !app.tabs[app.active].dirty()
    })
    .await;
    // A new file has the line ends of the system.
    let end = if cfg!(windows) { "\r\n" } else { "\n" };
    assert_eq!(fs::read_to_string(&new).unwrap(), format!("written{end}"));

    // Folders come to this window and leave it.
    with(cx, &item, |app, _, _| {
        app.folder_changes.decisions.extend([true, true])
    });
    let (out, err) = call(cx, "", vec!["--add".into(), two.clone().into()]).await;
    assert_eq!((&*out, &*err), ("", ""));
    settled(cx, "a second folder", |cx| {
        folders(item.1.read(cx)).join(", ") == CHANGE
    })
    .await;
    draw(cx, &item, "starting-added");
    call(cx, "", vec!["--remove".into(), two.clone().into()]).await;
    settled(cx, "one folder", |cx| folders(item.1.read(cx)) == ["one"]).await;

    // Another folder in the same window, and then a file of it on a line.
    let old = item.1.downgrade();
    drop(item);
    call(cx, "", vec!["-r".into(), three.clone().into()]).await;
    settled(cx, "the released window", |_| old.upgrade().is_none()).await;
    item = count(cx, 1, "the same window").await.remove(0);
    with(cx, &item, |app, _, _| assert_eq!(folders(app), ["three"]));
    settled(cx, "extensions of the folder", |cx| {
        item.1.read(cx).session.is_some()
    })
    .await;
    // The option was only for what the first start had opened.
    settled(cx, "the recent list", |_| recent(&data).contains("three")).await;
    let mut place = three.join("a.txt").into_os_string();
    place.push(":2:3");
    let args = vec!["-r".into(), "-g".into(), three.clone().into(), place];
    call(cx, "", args).await;
    settled(cx, "the file", |cx| {
        texts(item.1.read(cx)) == ["first\nsecond\n"]
    })
    .await;

    // No window has the folder of this one, so it comes to the last one.
    let args = vec!["-r".into(), base.join("one/new.txt").into()];
    call(cx, "", args).await;
    settled(cx, "a file from elsewhere", |cx| {
        texts(item.1.read(cx)).contains(&"written\n".to_owned())
    })
    .await;

    // Standard input goes into an editor.
    let (out, err) = call(cx, "piped λ\n", vec!["-r".into(), "-".into()]).await;
    assert!(out.starts_with("Reading from stdin via: ") && err.is_empty());
    settled(cx, "the text of standard input", |cx| {
        texts(item.1.read(cx)).contains(&"piped λ\n".to_owned())
    })
    .await;
    draw(cx, &item, "starting-stdin");
    let file = PathBuf::from(out.trim().split_once(": ").unwrap().1);
    let list = recent(&data);
    assert!(!list.contains("code-stdin-"), "{list}");
    fs::remove_file(file).unwrap();

    // What a window says about itself, and what needs none.
    let (out, _) = call(cx, "", vec!["--status".into()]).await;
    for part in [
        "Version:          Code GPUI ",
        "OS:               ",
        "Folder (three): 1 files",
        "File types: txt(1)",
        "extension-host",
    ] {
        assert!(out.contains(part), "{part} is missing: {out}");
    }
    let elsewhere = ["--user-data-dir".into(), base.join("nothing").into()];
    let args = elsewhere.iter().cloned().chain(["--status".into()]);
    let (out, _) = call(cx, "", args.collect()).await;
    assert!(out.starts_with("Warning: The --status argument can only be used"));
    let (out, err) = call(cx, "", vec!["--unheard".into(), "--version".into()]).await;
    assert_eq!(out, format!("Code GPUI {}\n", env!("CARGO_PKG_VERSION")));
    assert_eq!(
        err,
        "Warning: 'unheard' is not in the list of known options.\n"
    );
    let (out, _) = call(cx, "", vec!["--help".into()]).await;
    assert!(out.contains("\nExtensions Management\n") && !out.contains("--skip"));

    command(cx, &item, QUIT);
    drop(item);
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    println!(
        "Verified a start with options and a file that is not there yet, and further starts that add, remove and replace folders, open standard input, and print a report."
    );
}
