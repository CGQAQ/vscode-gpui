//! `code` in a terminal of another computer: files, a comparison, a merge,
//! folders and windows, a link, the status, and extensions over there. The
//! server stays all the time.
use super::{
    computer_folders::{agree, names},
    computers::{PLACE, TRUST, able, package},
    starting::call,
    *,
};
use crate::{
    installed, remote,
    terminal::Terminal,
    workbench::{
        gallery::shelves::Shelf,
        smoke::signed_registry::{self, Release, archive},
        source_control::merge,
        terminals::{profiles, sessions::probe as shells},
    },
};

const TOOL: &str = "remote.tool";

/// The window with this folder, whichever workbench it has by now.
async fn shown(
    cx: &mut AsyncApp,
    root: &Path,
    what: &str,
    ready: impl Fn(&Workbench, &App) -> bool,
) -> Item {
    let find = |cx: &App| {
        let mut all = items(cx).into_iter();
        all.find(|item| item.1.read(cx).workspace.root == *root)
    };
    settled(cx, what, |cx| {
        find(cx).is_some_and(|item| ready(item.1.read(cx), cx))
    })
    .await;
    let item = cx.update(|cx| find(cx)).unwrap();
    draw(cx, &item, "");
    item
}

fn connected(app: &Workbench) -> bool {
    app.distant.reach() == distant::Reach::Here && app.shells_there().is_ok()
}

/// A program that asks as `code` of the server does.
struct Shell {
    item: Item,
    term: Entity<Terminal>,
    /// How much of its text somebody has read.
    read: usize,
}

impl Shell {
    fn text(&self, cx: &mut AsyncApp) -> String {
        let text = self.term.read_with(cx, |term, _| term.all_text());
        text.replace("\r\n", "\n")
    }

    /// Wait for a line after those before. What came with it comes back.
    async fn says(&mut self, cx: &mut AsyncApp, line: &str) -> String {
        for _ in 0..600 {
            let text = self.text(cx);
            let new = &text[self.read..];
            if let Some(at) = new.find(line) {
                let said = new[..at + line.len()].to_owned();
                self.read += said.len();
                draw(cx, &self.item, "");
                return said;
            }
            let pause = Duration::from_millis(25);
            cx.background_executor().timer(pause).await;
        }
        panic!("No {line} in {}", self.text(cx));
    }

    fn asks(&mut self, cx: &mut AsyncApp, order: &Value) {
        self.read = self.text(cx).len();
        let line = format!("code {order}");
        let run = |term: &mut Terminal, cx: &mut Context<Terminal>| {
            term.run_text(&line, true, false, cx);
        };
        self.term.update(cx, run);
    }

    /// The program ends at once.
    async fn opens(&mut self, cx: &mut AsyncApp, order: Value) {
        self.asks(cx, &order);
        self.says(cx, "\ncode 200 null").await;
    }

    /// The program waits until its files are closed.
    async fn waits(&mut self, cx: &mut AsyncApp, mut order: Value, marker: &Path) {
        order["waitMarkerFilePath"] = json!(marker);
        self.opens(cx, order).await;
        assert!(marker.exists());
    }

    async fn goes_on(&mut self, cx: &mut AsyncApp) {
        self.says(cx, "\ncode goes on").await;
    }

    async fn manages(&mut self, cx: &mut AsyncApp, mut order: Value, end: &str) -> String {
        order["type"] = json!("extensionManagement");
        self.asks(cx, &order);
        self.says(cx, "\ncode 200 ").await;
        self.says(cx, end).await
    }
}

fn tool(version: &str) -> Vec<u8> {
    let manifest = json!({
        "publisher":"remote", "name":"tool", "version":version, "main":"main.js",
        "engines":{"vscode":"^1.80.0"}, "categories":["Linters"]
    });
    let manifest = serde_json::to_vec(&manifest).unwrap();
    archive(&[
        ("extension/package.json", &manifest),
        ("extension/main.js", b"exports.activate = () => {};"),
    ])
}

/// All of this computer, and it isn't for the other one.
fn look() -> Vec<u8> {
    let manifest = json!({
        "publisher":"local", "name":"look", "version":"1.0.0", "main":"main.js",
        "engines":{"vscode":"^1.80.0"}, "extensionKind":["ui"]
    });
    let manifest = serde_json::to_vec(&manifest).unwrap();
    archive(&[
        ("extension/package.json", &manifest),
        ("extension/main.js", b"exports.activate = () => {};"),
    ])
}

pub(super) async fn exercise(cx: &mut AsyncApp) {
    let side = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let side = workspace::canonicalize(Path::new(&side)).unwrap();
    let there = side.join("files");
    for (name, text) in [
        ("notes.txt", "one\ntwo\nthree\n"),
        ("left.txt", "same\nleft\n"),
        ("right.txt", "same\nright\n"),
        ("base.txt", "same\nbase\n"),
        ("deep/inner.txt", "inner\n"),
        ("other/more.txt", "more\n"),
    ] {
        let file = there.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    fs::write(there.join("tool.vsix"), tool("2.0.0")).unwrap();
    fs::write(there.join("look.vsix"), look()).unwrap();
    let marker = &side.join("marker");
    let text = there.to_str().unwrap().replace('\\', "/");
    let text = format!("/{}", text.trim_start_matches('/'));
    let folder = &remote::path(PLACE, &text).unwrap();
    let [deep, other] = &["deep", "other"].map(|name| folder.join(name));
    // The program over there names its own files.
    let uri = |name: &str| format!("file://{text}/{name}");
    let files = |names: &[&str]| {
        let all: Vec<_> = names.iter().map(|name| uri(name)).collect();
        json!({"type":"open", "fileURIs":all})
    };
    let with_folder = |name: &str, files: &Value| {
        let mut order = files.clone();
        order["folderURIs"] = json!([uri(name)]);
        order
    };
    let and = |mut order: Value, option: &str| {
        order[option] = json!(true);
        order
    };

    let set = installed::without_folder().unwrap();
    fs::create_dir_all(&set).unwrap();
    fs::write(set.join("local.remote.vsix"), package()).unwrap();
    crate::registry::mock_requests(|url| {
        let releases = |publisher: &str, name: &str| match (publisher, name) {
            ("remote", "tool") => vec![Release::old("1.0.0")],
            _ => vec![],
        };
        signed_registry::answer(url, releases, |_, _, version| tool(version))
    });
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    let node = std::env::var("CODE_GPUI_NODE").expect("a program that both sides have");
    configure(
        cx,
        json!({
            (profiles::key("defaultProfile")): "First",
            (profiles::key("profiles")): {
                "First": {"path": node, "args": [fixture.join("shell.mjs"), "first"]}
            },
        }),
    );

    cx.update(|cx| start(able(), Default::default(), true, None, cx));
    drop(count(cx, 1, "the first window").await);
    expect(cx, &[(TRUST, "Trust Workspace")]);
    let address = remote::uri(folder).unwrap();
    let args = ["-r", "--folder-uri", &address].map(Into::into);
    call(cx, "", args.into()).await;
    let item = shown(cx, folder, "the folder over there", |app, cx| {
        asked(cx) && app.is_trusted() && connected(app) && !app.awaits_shells()
    })
    .await;
    with(cx, &item, |app, _, _| app.bottom_height = 240.);
    command(cx, &item, "terminalNew");
    // The window can still ask for the shells.
    settled(cx, "a terminal", |cx| shells::count(item.1.read(cx)) == 1).await;
    let term = item
        .1
        .read_with(cx, |app, _| app.active_terminal().cloned());
    let mut shell = Shell {
        item,
        term: term.unwrap(),
        read: 0,
    };
    shell.says(cx, "there ").await;
    let item = &shell.item.clone();
    let active = |app: &Workbench| app.active_path().map(Path::to_owned);

    // A file at a line. It stays, although nobody has changed it.
    shell
        .opens(cx, and(files(&["notes.txt:3:2"]), "gotoLineMode"))
        .await;
    let notes = folder.join("notes.txt");
    shown(cx, folder, "a file at a line", |app, cx| {
        let editor = app.tabs.get(app.active).and_then(Tab::editor);
        active(app).as_ref() == Some(&notes)
            && editor.is_some_and(|editor| {
                let at = editor.read(cx).cursor_position();
                (at.line, at.character) == (2, 1)
            })
            && !app.groups.is_preview(app.active)
    })
    .await;

    // One that isn't there yet. The program waits until it is closed.
    shell
        .waits(cx, files(&["fresh.txt", "left.txt"]), marker)
        .await;
    let fresh = folder.join("fresh.txt");
    shown(cx, folder, "two more files", |app, _| {
        app.tabs.len() == 3 && app.index(&fresh).is_some()
    })
    .await;
    with(cx, item, |app, w, cx| {
        app.activate(app.index(&fresh).unwrap(), w, cx);
    });
    write_text(cx, item, "fresh\n");
    command(cx, item, "save");
    settled(cx, "the new file", |_| {
        fs::read_to_string(there.join("fresh.txt")).is_ok_and(|text| text.trim_end() == "fresh")
    })
    .await;
    settled(cx, "the end of the save", |cx| {
        !item.1.read(cx).tabs.iter().any(Tab::dirty)
    })
    .await;
    draw(cx, item, "remote-code-files");
    command(cx, item, "close");
    draw(cx, item, "");
    assert!(marker.exists(), "one of the files is still open");
    with(cx, item, |app, w, cx| {
        app.activate(app.index(&folder.join("left.txt")).unwrap(), w, cx);
    });
    command(cx, item, "close");
    shell.goes_on(cx).await;

    // A comparison, and a merge that makes a new file.
    let two = and(files(&["left.txt", "right.txt"]), "diffMode");
    shell.waits(cx, two, marker).await;
    shown(
        cx,
        folder,
        "a comparison",
        |app, _| matches!(app.front_tab(), Some(Tab::Diff(diff, _)) if !diff.is_waiting()),
    )
    .await;
    draw(cx, item, "remote-code-compared");
    command(cx, item, "close");
    shell.goes_on(cx).await;
    let sides = ["left.txt", "right.txt", "base.txt", "merged.txt"];
    shell
        .waits(cx, and(files(&sides), "mergeMode"), marker)
        .await;
    shown(cx, folder, "a merge", |app, _| app.active_merge().is_some()).await;
    draw(cx, item, "remote-code-merge");
    with(cx, item, |app, w, cx| {
        app.command(&Cmd("merge.goToNextUnhandledConflict"), w, cx);
        app.command(&Cmd(merge::INCOMING), w, cx);
    });
    assert!(!there.join("merged.txt").exists() && marker.exists());
    let question = "Save this merge result?";
    expect(cx, &[(question, "Save Result")]);
    command(cx, item, "save");
    shell.goes_on(cx).await;
    let merged = fs::read_to_string(there.join("merged.txt")).unwrap();
    assert_eq!(merged, "same\nright\n");
    settled(cx, "the end of the merge", |cx| {
        asked(cx) && item.1.read(cx).active_merge().is_none()
    })
    .await;

    // A folder gets a window of its own, with the file that somebody waits for.
    let inner = with_folder("deep", &files(&["deep/inner.txt"]));
    shell
        .waits(cx, and(inner.clone(), "forceNewWindow"), marker)
        .await;
    let second = shown(cx, deep, "a window for the folder", |app, _| {
        connected(app) && texts(app) == ["inner\n"]
    })
    .await;
    draw(cx, &second, "remote-code-window");
    command(cx, &second, "close");
    shell.goes_on(cx).await;
    // The next time, the same window gets it.
    shell.opens(cx, inner).await;
    shown(cx, deep, "the same window", |app, _| {
        texts(app) == ["inner\n"]
    })
    .await;
    drop(count(cx, 2, "two windows").await);
    command(cx, &second, CLOSE);
    drop(second);
    drop(count(cx, 1, "the first window alone").await);

    // An empty one, on the same computer.
    shell.opens(cx, json!({"type":"open"})).await;
    let empty = |cx: &App| {
        let mut all = items(cx).into_iter();
        all.find(|item| {
            let app = item.1.read(cx);
            app.workspace.project.folders.is_empty() && app.authority() == Some(PLACE)
        })
    };
    settled(cx, "an empty window", |cx| empty(cx).is_some()).await;
    let second = cx.update(|cx| empty(cx)).unwrap();
    draw(cx, &second, "");
    command(cx, &second, CLOSE);
    drop(second);
    drop(count(cx, 1, "the first window alone").await);

    // A link, and what the window says about itself.
    let link = "https://docs.example.org/guide";
    expect(
        cx,
        &[(
            "Do you want Code GPUI to open the external website?",
            "Open",
        )],
    );
    shell
        .opens(cx, json!({"type":"openExternal", "uris":[link]}))
        .await;
    let opened = format!("Open link: {link}");
    settled(cx, "a page", |cx| {
        let mut all = item.1.read(cx).notices.list.items().iter();
        asked(cx) && all.any(|note| note.text.raw == opened)
    })
    .await;
    shell.asks(cx, &json!({"type":"status"}));
    shell.says(cx, "\ncode 200 Version:").await;
    let about = shell.says(cx, "Folder (files)").await;
    assert!(about.contains("Workspace Stats:"), "{about}");

    // Extensions come from the registry or from a file over there.
    let still = |cx: &App| {
        let app = item.1.read(cx);
        app.gallery.installing.is_none() && app.knows_far_extensions() && connected(app)
    };
    let has =
        |cx: &App, version: Option<&str>| still(cx) && item.1.read(cx).far_version(TOOL) == version;
    settled(cx, "the extensions over there", still).await;
    let none = json!({"list":{"showVersions":true}});
    let all = shell.manages(cx, none.clone(), "on Test: box:").await;
    assert_eq!(all, "Extensions installed on Test: box:");
    let done = "Extension 'remote.tool' v1.0.0 was successfully installed.";
    let last = "Failed Installing Extensions: away";
    let said = shell
        .manages(cx, json!({"install":[TOOL, "away"]}), last)
        .await;
    let first = "Installing extensions on Test: box...";
    assert!(said.starts_with(first), "{said}");
    assert!(said.contains(done), "{said}");
    assert!(said.contains("Extension 'away' not found."), "{said}");
    settled(cx, "the new extension", |cx| has(cx, Some("1.0.0"))).await;
    let kept = side.join("server/extensions/remote.tool-1.0.0/main.js");
    assert!(kept.is_file());
    item.1
        .read_with(cx, |app, _| assert!(!app.is_installed(TOOL)));
    let said = shell
        .manages(
            cx,
            json!({"install":[TOOL]}),
            "for example: 'remote.tool@1.2.3'.",
        )
        .await;
    assert!(
        said.contains("Extension 'remote.tool' v1.0.0 is already installed."),
        "{said}"
    );
    let two = json!({"install":[uri("look.vsix"), uri("tool.vsix")]});
    let said = shell
        .manages(cx, two, "Extension 'tool.vsix' was successfully installed.")
        .await;
    let refused = "Cannot install the 'local.look' extension because it is declared to not run in this setup.";
    assert!(said.contains(refused), "{said}");
    settled(cx, "the extension of the file", |cx| has(cx, Some("2.0.0"))).await;
    let said = shell.manages(cx, none, "remote.tool@2.0.0").await;
    assert_eq!(
        said,
        "Extensions installed on Test: box:\nremote.tool@2.0.0"
    );
    with(cx, item, |app, w, cx| {
        app.show_side(Sidebar::Extensions, w, cx)
    });
    // The list has it, whether or not the extensions just start again.
    item.1
        .read_with(cx, |app, _| assert_eq!(app.shelf_ids(Shelf::There), [TOOL]));
    draw(cx, item, "");
    draw(cx, item, "remote-code-extensions");
    let said = shell
        .manages(cx, json!({"uninstall":[TOOL]}), "from Test: box!")
        .await;
    assert!(
        said.contains("Extension 'remote.tool' was successfully uninstalled"),
        "{said}"
    );
    settled(cx, "no extension", |cx| has(cx, None)).await;
    shell
        .manages(
            cx,
            json!({"uninstall":[TOOL]}),
            "is not installed on Test: box.",
        )
        .await;

    // A second folder for this window. That makes a workspace of it.
    agree(cx, item);
    shell
        .opens(cx, and(with_folder("other", &files(&[])), "addMode"))
        .await;
    settled(cx, "both folders", |cx| {
        let mut all = items(cx).into_iter();
        all.any(|item| names(item.1.read(cx)) == ["files", "other"])
    })
    .await;
    let item = count(cx, 1, "the window with both folders").await.remove(0);
    let more = other.join("more.txt");
    settled(cx, "the rows of the folder", |cx| {
        let app = item.1.read(cx);
        connected(app) && app.workspace.project.folder(&more).is_some()
    })
    .await;
    println!(
        "Verified code in a terminal of another computer: files at a line and new ones, a comparison and a merge that it waits for, windows and folders, a link, the status, and extensions over there."
    );
}
