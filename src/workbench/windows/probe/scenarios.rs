//! What Microsoft's smoke test of VS Code does and no other workflow here:
//! lists and problems of a small web project, clicks into the status bar, an
//! extension host that stops answering, and editors after a restart.
use super::{options::set, *};
use crate::{
    processes,
    workbench::{
        Bottom, closing, source_control::git_fixture, terminals::sessions::probe as shells,
    },
};
use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};

const RESTART: &str = "workbench.action.restartExtensionHost";

const FILES: [(&str, &str); 15] = [
    (".eslintrc.json", "{}\n"),
    (".vscode/settings.json", "{}\n"),
    (
        ".vscode/tasks.json",
        r#"{"version": "2.0.0", "tasks": [
  {"label": "hidden", "type": "shell", "command": "echo 1", "hide": true},
  {"label": "shown", "type": "shell", "command": "echo 2", "hide": false},
  {"label": "usual", "type": "shell", "command": "echo 3"}
]}
"#,
    ),
    ("app.js", "module.exports = require('./routes');\n"),
    (
        "bin/www",
        "#!/usr/bin/env node
const app = require('../app');
const http = require('http');
const port = 3000;
const server = http.createServer(app);
function listening() {}
function failed(error) { throw error; }
server.on('error', failed).listen(port, listening);
",
    ),
    ("jsconfig.json", "{}\n"),
    ("package.json", "{\"name\": \"shop\"}\n"),
    (
        "public/stylesheets/style.css",
        "body { margin: 0; }\na { color: #00b7ff; }\n",
    ),
    ("readme.md", "# Shop\n"),
    ("routes/index.js", "exports.body = 'body';\n"),
    ("routes/users.js", "exports.users = [];\n"),
    ("views/error.pug", "h1= message\n"),
    ("views/index.pug", "body\n"),
    ("views/layout.pug", "html\n  body\n"),
    ("views/notes", "somebody\n"),
];

/// An extension that can stop answering, that needs time to end, and whose
/// terminal shows any text.
fn extension(base: &Path) -> PathBuf {
    let dir = base.join("scenario");
    fs::create_dir_all(&dir).unwrap();
    let manifest = json!({"name": "scenario", "publisher": "local", "version": "1.0.0",
        "main": "./index.cjs", "engines": {"vscode": "^1.90.0"}, "activationEvents": ["*"]});
    fs::write(dir.join("package.json"), manifest.to_string()).unwrap();
    let code = "const v = require('vscode');
const { writeFileSync } = require('node:fs');
const tell = name => writeFileSync(require('node:path').join(__dirname, name), String(process.pid));
let slow = false;
exports.activate = context => {
  const command = (name, run) => context.subscriptions.push(v.commands.registerCommand(name, run));
  command('scenario.block', () => setTimeout(() => {
    tell('blocked');
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 60000);
  }, 50));
  command('scenario.slow', () => { slow = true; tell('slow'); });
  const text = new v.EventEmitter();
  command('scenario.terminal', () => v.window.createTerminal({ name: 'Signs',
    pty: { onDidWrite: text.event, open() { tell('open'); }, close() {} } }).show());
  command('scenario.write', words => text.fire(words));
  tell('active');
};
exports.deactivate = async () => {
  if (!slow) return;
  await new Promise(done => setTimeout(done, 3000));
  tell('ended');
};
";
    fs::write(dir.join("index.cjs"), code).unwrap();
    dir
}

/// The process that an extension wrote into this file.
fn told(dir: &Path, name: &str) -> Option<u32> {
    fs::read_to_string(dir.join(name)).ok()?.parse().ok()
}

fn ask(cx: &mut AsyncApp, item: &Item, id: &str, args: Value) {
    with(cx, item, |app, _, _| {
        app.send(json!({"type": "command", "id": id, "args": args}))
    });
}

fn rows(app: &Workbench) -> Vec<String> {
    app.choices.iter().map(|row| row.title.clone()).collect()
}

fn tabs(app: &Workbench) -> Vec<(String, bool)> {
    let name = |tab: &Tab| (tab.title().to_string(), tab.dirty());
    app.tabs.iter().map(name).collect()
}

/// Quick Open finds these files, in any order.
async fn finds(cx: &mut AsyncApp, item: &Item, text: &str, names: &[&str]) {
    with(cx, item, |app, w, cx| app.show_quick(text, w, cx));
    let mut names: Vec<_> = names.iter().map(|name| (*name).to_owned()).collect();
    names.sort();
    let mut found = vec![];
    for _ in 0..200 {
        found = item.1.read_with(cx, |app, _| rows(app));
        found.sort();
        if found == names {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    assert_eq!(found, names, "{text}");
    draw(cx, item, "");
    with(cx, item, |app, w, cx| app.dismiss(w, cx));
}

fn show(cx: &mut AsyncApp, item: &Item, path: &Path) {
    with(cx, item, |app, w, cx| {
        assert!(app.open_file(path, None, w, cx))
    });
    draw(cx, item, "");
}

/// Take the file as it is on disk again.
fn revert(cx: &mut AsyncApp, item: &Item, name: &str) {
    let question = format!("Revert {name} to the version on disk?");
    cx.update(|cx| answers::expect(cx, &question, "Revert"));
    command(cx, item, "revert");
}

/// Click on an item of the status bar.
fn press(cx: &mut AsyncApp, item: &Item, id: &str) {
    draw(cx, item, "");
    let place = item.1.read_with(cx, |app, _| {
        let places = app.parts.status.places.borrow();
        places.get(id).copied()
    });
    let place = place.unwrap_or_else(|| panic!("{id} is not in the status bar"));
    assert!(place.size.width > px(4.) && place.size.height > px(4.));
    let (button, position) = (MouseButton::Left, place.center());
    let moved = gpui::MouseMoveEvent {
        position,
        ..Default::default()
    };
    let down = MouseDownEvent {
        button,
        position,
        click_count: 1,
        ..Default::default()
    };
    let up = MouseUpEvent {
        button,
        position,
        click_count: 1,
        ..Default::default()
    };
    item.0
        .update(cx, |_, w, cx| {
            w.dispatch_event(PlatformInput::MouseMove(moved), cx);
            w.draw(cx).clear(cx);
            w.dispatch_event(PlatformInput::MouseDown(down), cx);
            w.dispatch_event(PlatformInput::MouseUp(up), cx);
        })
        .unwrap();
    draw(cx, item, "");
}

/// The next workbench in a window whose workbench goes away.
async fn next(cx: &mut AsyncApp, item: Item, go: impl FnOnce(&mut AsyncApp, &Item)) -> Item {
    let old = item.1.downgrade();
    go(cx, &item);
    drop(item);
    settled(cx, "the old workbench", |_| old.upgrade().is_none()).await;
    count(cx, 1, "the next workbench").await.remove(0)
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    // The data of a test is beside the first folder of a window, so the
    // workspace has a copy.
    let [shop, parts] = ["shop", "parts"].map(|name| base.join(name));
    for (name, text) in FILES {
        for path in [shop.join(name), parts.join(name)] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }
    git_fixture::run(&shop, &["init", "--template=", "-b", "main"]);
    git_fixture::run(&shop, &["add", "--all"]);
    git_fixture::run(&shop, &["commit", "-m", "first"]);
    let far = base.join("far").to_string_lossy().into_owned();
    git_fixture::run(&shop, &["remote", "add", "origin", &far]);
    let several = base.join("shop parts.code-workspace");
    let folders =
        ["public", "routes", "views"].map(|name| json!({"path": format!("parts/{name}")}));
    fs::write(&several, json!({"folders": folders}).to_string()).unwrap();
    let scenario = extension(&base);
    let open = |path: &Path| Launch {
        project: workspace::Project::open(vec![path.to_owned()]).unwrap(),
        extensions: vec![scenario.clone()],
        ..Launch::empty(false)
    };

    several_folders(cx, open(&several)).await;
    let _ = fs::remove_file(scenario.join("active"));
    let item = {
        let launch = open(&shop);
        restart(cx, false, launch).await;
        count(cx, 1, "the project").await.remove(0)
    };
    settled(cx, "the extension", |_| told(&scenario, "active").is_some()).await;
    lists(cx, &item, &shop).await;
    problems(cx, &item, &shop).await;
    status_bar(cx, &item, &shop).await;
    signs(cx, &item, &scenario).await;
    terminals(cx, &item).await;
    let item = extension_host(cx, item, &scenario).await;
    editors(cx, item, &shop, || open(&shop)).await;
    println!(
        "Verified lists, outlines and problems of a web project, clicks into the status bar, written marks of terminals, an extension host that is blocked or slow to end, and editors after a restart."
    );
}

/// A workspace with three folders.
async fn several_folders(cx: &mut AsyncApp, launch: Launch) {
    cx.update(|cx| start(launch, Default::default(), false, None, cx));
    let item = count(cx, 1, "the workspace").await.remove(0);
    let names = [
        "error.pug",
        "index.js",
        "index.pug",
        "layout.pug",
        "style.css",
        "users.js",
    ];
    finds(cx, &item, "*.*", &names).await;
    let title = item.1.read_with(cx, |app, _| app.frame.title().to_owned());
    assert!(title.contains("shop parts (Workspace)"), "{title}");
    command(cx, &item, QUIT);
}

/// Quick Open, outlines, tasks and the count of a search.
async fn lists(cx: &mut AsyncApp, item: &Item, shop: &Path) {
    let scripts = [
        ".eslintrc.json",
        "tasks.json",
        "settings.json",
        "app.js",
        "index.js",
        "users.js",
        "package.json",
        "jsconfig.json",
    ];
    finds(cx, item, ".js", &scripts).await;
    finds(cx, item, "a.s", &["tasks.json", "app.js", "package.json"]).await;

    // A file without an ending is a script because of its first line.
    show(cx, item, &shop.join("bin/www"));
    command(cx, item, "gotoSymbol");
    settled(cx, "the outline of a script", |cx| {
        let rows = rows(item.1.read(cx));
        rows.len() >= 6 && rows.iter().any(|row| row == "listening")
    })
    .await;
    draw(cx, item, "scenarios-outline");
    with(cx, item, |app, w, cx| app.dismiss(w, cx));
    show(cx, item, &shop.join("public/stylesheets/style.css"));
    command(cx, item, "gotoSymbol");
    settled(cx, "the outline of styles", |cx| {
        let rows = rows(item.1.read(cx));
        rows.iter()
            .filter(|row| ["body", "a"].contains(&row.as_str()))
            .count()
            == 2
    })
    .await;
    with(cx, item, |app, w, cx| app.dismiss(w, cx));

    // Only one of the three tasks hides.
    command(cx, item, "runTask");
    let has = |app: &Workbench, name: &str| rows(app).iter().any(|row| row.contains(name));
    settled(cx, "the tasks", |cx| {
        let app = item.1.read(cx);
        has(app, "shown") && has(app, "usual")
    })
    .await;
    draw(cx, item, "scenarios-tasks");
    assert!(!item.1.read_with(cx, |app, _| has(app, "hidden")));
    with(cx, item, |app, w, cx| app.dismiss(w, cx));
    command(cx, item, "workbench.action.tasks.configureTaskRunner");
    settled(cx, "all tasks", |cx| {
        let app = item.1.read(cx);
        ["hidden", "shown", "usual"]
            .iter()
            .all(|name| has(app, name))
    })
    .await;
    with(cx, item, |app, w, cx| app.dismiss(w, cx));

    // A result that is dismissed counts no more.
    let search = |cx: &mut AsyncApp, only: &'static str| {
        with(cx, item, |app, w, cx| {
            app.show_side(Sidebar::Search, w, cx);
            for (input, text) in [(&app.search.query, "body"), (&app.search.include, only)] {
                input.update(cx, |input, cx| input.set_value(text, w, cx));
            }
            app.run_search(cx);
        });
    };
    let finds = |text: &'static str| {
        move |cx: &App| {
            let search = &item.1.read(cx).search;
            !search.searching && search.result_summary() == text
        }
    };
    search(cx, "");
    settled(cx, "the results", finds("6 results in 5 files")).await;
    draw(cx, item, "scenarios-search");
    search(cx, "*.js");
    settled(cx, "the scripts", finds("2 results in 1 file")).await;
    search(cx, "*.pug");
    settled(cx, "the templates", finds("2 results in 2 files")).await;
    with(cx, item, |app, w, cx| {
        let key = app.found.results.rows()[0]
            .key(&app.search.matches)
            .unwrap();
        app.found.results.choose(key);
        w.focus(&app.found.focus, cx);
        app.command(&Cmd("search.action.remove"), w, cx);
    });
    settled(cx, "one file less", finds("1 result in 1 file")).await;
    search(cx, "");
    settled(cx, "everything again", finds("6 results in 5 files")).await;
}

/// The built-in checks of styles, and how a setting changes them and the editor.
async fn problems(cx: &mut AsyncApp, item: &Item, shop: &Path) {
    let style = shop.join("public/stylesheets/style.css");
    show(cx, item, &style);
    write_text(cx, item, ".foo{}");
    let all = |cx: &App| item.1.read(cx).problem_view.rows.all;
    settled(cx, "the warning", |cx| all(cx) == [0, 1, 0]).await;
    command(cx, item, "problems");
    draw(cx, item, "scenarios-warning");
    assert!(
        item.1
            .read_with(cx, |app, _| app.tab_open(Bottom::Problems))
    );
    set(cx, json!({"css.lint.emptyRules": "error"}));
    settled(cx, "the error", |cx| all(cx) == [1, 0, 0]).await;
    draw(cx, item, "scenarios-error");
    command(cx, item, "workbench.action.closePanel");
    assert!(
        !item
            .1
            .read_with(cx, |app, _| app.tab_open(Bottom::Problems))
    );

    let edge = |cx: &mut AsyncApp| {
        item.1.read_with(cx, |app, cx| {
            let editor = app.tabs[app.active].editor().unwrap().read(cx);
            f32::from(editor.text_origin_offset().unwrap())
        })
    };
    let before = edge(cx);
    set(cx, json!({"editor.lineNumbers": "off"}));
    let after = edge(cx);
    draw(cx, item, "scenarios-no-numbers");
    assert!(after < before - 8., "{before} {after}");
    set(cx, json!({}));
    revert(cx, item, "style.css");
    settled(cx, "the saved styles", |cx| {
        let app = item.1.read(cx);
        !app.tabs[app.active].dirty() && all(cx) == [0, 0, 0]
    })
    .await;
}

async fn status_bar(cx: &mut AsyncApp, item: &Item, shop: &Path) {
    show(cx, item, &shop.join("readme.md"));
    settled(cx, "the branch", |cx| {
        !item.1.read(cx).git.tracking.remotes.is_empty()
    })
    .await;
    draw(cx, item, "scenarios-status");
    let ids = item.1.read_with(cx, |app, _| app.parts.status.ids());
    let expected = [
        "branch",
        "git-sync",
        "problem-count",
        "editor-encoding",
        "editor-eol",
        "editor-indentation",
        "language-mode",
        "cursor",
    ];
    for id in expected {
        assert!(ids.iter().any(|name| *name == id), "{id} in {ids:?}");
    }
    let picks = |cx: &App| item.1.read(cx).picker.is_some();
    for id in [
        "branch",
        "editor-indentation",
        "editor-encoding",
        "editor-eol",
        "language-mode",
        "cursor",
    ] {
        press(cx, item, id);
        settled(cx, id, picks).await;
        with(cx, item, |app, w, cx| app.dismiss(w, cx));
        settled(cx, "no list", |cx| !picks(cx)).await;
    }
    press(cx, item, "problem-count");
    assert!(
        item.1
            .read_with(cx, |app, _| app.tab_open(Bottom::Problems))
    );
    press(cx, item, "problem-count");

    // Another end of line is shown at once.
    let crlf = |cx: &App| {
        let app = item.1.read(cx);
        app.tabs[app.active].doc().is_some_and(|doc| doc.crlf)
    };
    assert!(!cx.update(|cx| crlf(cx)));
    press(cx, item, "editor-eol");
    settled(cx, "the ends of lines", picks).await;
    with(cx, item, |app, w, cx| {
        let row = app.choices.iter().position(|row| row.title == "CRLF");
        app.choose(row.unwrap(), w, cx);
    });
    settled(cx, "the other end of line", crlf).await;
    draw(cx, item, "scenarios-crlf");
    revert(cx, item, "readme.md");
    settled(cx, "the first end of line", |cx| !crlf(cx)).await;
}

/// Marks as any program can write them, without the script for the shell.
async fn signs(cx: &mut AsyncApp, item: &Item, scenario: &Path) {
    ask(cx, item, "scenario.terminal", json!([]));
    settled(cx, "the terminal", |_| told(scenario, "open").is_some()).await;
    let term = item.1.read_with(cx, |app, _| {
        let (_, term) = shells::named(app, "Signs").unwrap();
        term
    });
    let states = |cx: &App| -> Vec<_> {
        let signs = term.read(cx).shown_signs();
        signs.into_iter().map(|(_, state)| state).collect()
    };
    for code in ["633", "133"] {
        let mark = |name: &str| format!("\x1b]{code};{name}\x07");
        let steps = [
            (
                format!("{}Prompt> {}exitcode 0", mark("A"), mark("B")),
                vec![None],
            ),
            (
                format!("\r\n{}Success\r\n{}", mark("C"), mark("D;0")),
                vec![Some(true)],
            ),
            (
                format!("{}Prompt> {}exitcode 1", mark("A"), mark("B")),
                vec![Some(true), None],
            ),
            (
                format!("\r\n{}Failure\r\n{}", mark("C"), mark("D;1")),
                vec![Some(true), Some(false)],
            ),
            (
                format!("{}Prompt> {}", mark("A"), mark("B")),
                vec![Some(true), Some(false), None],
            ),
        ];
        ask(cx, item, "scenario.write", json!(["\x1b[2J\x1b[3J\x1b[H"]));
        for (text, expected) in steps {
            ask(cx, item, "scenario.write", json!([text]));
            settled(cx, code, |cx| states(cx) == expected).await;
        }
        draw(cx, item, "scenarios-marks");
    }

    // The command stays in view, with all rows of its prompt that have text.
    let mark = |name: &str| format!("\x1b]633;{name}\x07");
    let prompts = [
        ("Prompt> ", 1),
        ("Multi-line\r\nPrompt> ", 2),
        ("\r\nMulti-line Prompt> ", 1),
        ("\r\nMulti-line\r\nPrompt> ", 2),
    ];
    for (at, (prompt, kept)) in prompts.into_iter().enumerate() {
        let command = |mark: &dyn Fn(&str) -> String| {
            format!("{}{prompt}{}sticky scroll {at}", mark("A"), mark("B"))
        };
        let output = "\r\ndata".repeat(50);
        let text = format!(
            "{}\r\n{}{output}\r\n{}{}",
            command(&mark),
            mark("C"),
            mark("D;0"),
            command(&mark)
        );
        ask(cx, item, "scenario.write", json!([text]));
        settled(cx, prompt, |cx| term.read(cx).stuck_rows(cx) == kept).await;
        draw(cx, item, "scenarios-sticky");
        ask(cx, item, "scenario.write", json!(["\r\n"]));
    }
    command(cx, item, "workbench.action.terminal.kill");
}

/// Terminals that split, join and move, and their tabs in the editor area.
async fn terminals(cx: &mut AsyncApp, item: &Item) {
    let node = std::env::var_os("CODE_GPUI_NODE").unwrap_or("node".into());
    let quiet =
        json!({"path": node.to_string_lossy(), "args": ["-e", "setInterval(() => {}, 1e6)"]});
    let system = match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "osx",
        _ => "linux",
    };
    set(
        cx,
        json!({
            (format!("terminal.integrated.profiles.{system}")): {"Quiet": quiet, "Other": quiet},
            (format!("terminal.integrated.defaultProfile.{system}")): "Quiet",
            "terminal.integrated.confirmOnKill": "never",
        }),
    );
    let groups = |cx: &mut AsyncApp| {
        item.1.read_with(cx, |app, _| {
            let groups = shells::panel(app);
            groups.iter().map(Vec::len).collect::<Vec<_>>()
        })
    };
    let run = |cx: &mut AsyncApp, name: &str| {
        with(cx, item, |app, w, cx| {
            app.terminal_command(&format!("workbench.action.terminal.{name}"), w, cx);
        });
        draw(cx, item, "");
    };

    // There is nothing to join or to separate here.
    command(cx, item, "terminalNew");
    assert_eq!(groups(cx), [1]);
    run(cx, "join");
    assert_eq!(groups(cx), [1]);
    run(cx, "unsplit");
    assert_eq!(groups(cx), [1]);
    run(cx, "split");
    assert_eq!(groups(cx), [2]);
    run(cx, "join");
    assert_eq!(groups(cx), [2]);
    run(cx, "unsplit");
    assert_eq!(groups(cx), [1, 1]);
    run(cx, "join");
    with(cx, item, |app, w, cx| app.choose(0, w, cx));
    settled(cx, "joined terminals", |cx| {
        shells::panel(item.1.read(cx)).len() == 1
    })
    .await;
    assert_eq!(groups(cx), [2]);

    // A profile from the list opens a terminal of its own, or a split with Alt.
    let choose = |cx: &mut AsyncApp, keys: &'static str| {
        command(cx, item, "terminalProfile");
        with(cx, item, |app, _, cx| {
            let row = app.choices.iter().position(|row| row.title == "Other");
            app.selected = row.unwrap();
            cx.notify();
        });
        let key = gpui::Keystroke::parse(keys).unwrap();
        let held = gpui::ModifiersChangedEvent {
            modifiers: key.modifiers,
            ..Default::default()
        };
        let none = gpui::ModifiersChangedEvent::default();
        item.0
            .update(cx, |_, w, cx| {
                w.dispatch_event(PlatformInput::ModifiersChanged(held), cx);
                w.dispatch_keystroke(key, cx);
                w.dispatch_event(PlatformInput::ModifiersChanged(none), cx);
            })
            .unwrap();
        draw(cx, item, "");
    };
    choose(cx, "enter");
    assert_eq!(groups(cx), [2, 1]);
    choose(cx, "alt-enter");
    assert_eq!(groups(cx), [2, 2]);
    draw(cx, item, "scenarios-terminals");
    run(cx, "killAll");
    settled(cx, "no terminal", |cx| shells::count(item.1.read(cx)) == 0).await;

    // The same in the editor area.
    command(cx, item, closing::ALL);
    let shown = |cx: &mut AsyncApp| {
        item.1.read_with(cx, |app, _| {
            let terminals = app
                .tabs
                .iter()
                .filter(|tab| matches!(tab, Tab::Terminal(_)));
            (app.groups.len(), terminals.count())
        })
    };
    command(cx, item, "workbench.action.createTerminalEditor");
    command(cx, item, "workbench.action.createTerminalEditor");
    assert_eq!(shown(cx), (1, 2));
    command(cx, item, "workbench.action.createTerminalEditorSide");
    assert_eq!(shown(cx), (2, 3));
    with(cx, item, |app, w, cx| {
        let name = json!({"name": "Named"});
        app.run_terminal_command("workbench.action.terminal.renameWithArg", &name, w, cx);
        app.run_terminal_command("workbench.action.terminal.changeColor", &Value::Null, w, cx);
        let red = app.choices.iter().position(|row| row.title.contains("Red"));
        app.choose(red.unwrap(), w, cx);
    });
    item.1.read_with(cx, |app, _| {
        assert_eq!(app.tab_name(app.active), "Named");
        let color = shells::face(app, "Named").1;
        assert_eq!(color.as_deref(), Some("terminal.ansiRed"));
    });
    draw(cx, item, "scenarios-terminal-editors");
    run(cx, "split");
    assert_eq!(shown(cx), (3, 4));
    run(cx, "moveToTerminalPanel");
    assert_eq!((shown(cx).1, groups(cx)), (3, vec![1]));
    assert!(
        item.1
            .read_with(cx, |app, _| app.tab_open(Bottom::Terminal))
    );
    run(cx, "killAll");
    set(
        cx,
        json!({
            (format!("terminal.integrated.profiles.{system}")): {"Quiet": quiet},
            (format!("terminal.integrated.defaultProfile.{system}")): "Quiet",
            "terminal.integrated.defaultLocation": "editor",
        }),
    );
    command(cx, item, closing::ALL);
    command(cx, item, "terminalNew");
    assert_eq!((shown(cx).1, groups(cx).len()), (1, 0));
    run(cx, "killAll");
    settled(cx, "no terminal", |cx| shells::count(item.1.read(cx)) == 0).await;
    set(cx, json!({}));
}

/// A window that loads again ends its extensions, whatever they do.
async fn extension_host(cx: &mut AsyncApp, item: Item, scenario: &Path) -> Item {
    let gone = async |cx: &mut AsyncApp, pid: u32| {
        settled(cx, "the end of the old extensions", |_| {
            processes::list(pid, &mut Default::default()).is_err()
        })
        .await;
    };
    let block = async |cx: &mut AsyncApp, item: &Item| {
        _ = fs::remove_file(scenario.join("blocked"));
        ask(cx, item, "scenario.block", json!([]));
        settled(cx, "the block", |_| told(scenario, "blocked").is_some()).await;
        told(scenario, "blocked").unwrap()
    };
    let active = async |cx: &mut AsyncApp, old: u32| {
        settled(cx, "the next extensions", |_| {
            told(scenario, "active").is_some_and(|pid| pid != old)
        })
        .await;
    };
    let old = block(cx, &item).await;
    let item = next(cx, item, |cx, item| command(cx, item, RELOAD)).await;
    active(cx, old).await;
    gone(cx, old).await;

    // An extension has seconds to end.
    ask(cx, &item, "scenario.slow", json!([]));
    settled(cx, "the slow extension", |_| {
        told(scenario, "slow").is_some()
    })
    .await;
    let old = told(scenario, "slow").unwrap();
    let item = next(cx, item, |cx, item| command(cx, item, RELOAD)).await;
    settled(cx, "the last words", |_| {
        told(scenario, "ended") == Some(old)
    })
    .await;
    active(cx, old).await;
    gone(cx, old).await;

    let old = block(cx, &item).await;
    command(cx, &item, RESTART);
    active(cx, old).await;
    gone(cx, old).await;
    item
}

/// Files and text without a file after the app was closed.
async fn editors(cx: &mut AsyncApp, item: Item, shop: &Path, launch: impl Fn() -> Launch) {
    let again = async |cx: &mut AsyncApp, item: Item| {
        command(cx, &item, QUIT);
        drop(item);
        restart(
            cx,
            true,
            Launch {
                project: plain().project,
                ..launch()
            },
        )
        .await;
        count(cx, 1, "the window after a start").await.remove(0)
    };
    command(cx, &item, closing::ALL);
    for name in ["bin/www", "app.js"] {
        show(cx, &item, &shop.join(name));
        command(cx, &item, "group.keep");
    }
    command(cx, &item, "new");
    let clean = |names: &[&str]| -> Vec<_> {
        names
            .iter()
            .map(|name| ((*name).to_owned(), false))
            .collect()
    };
    let three = clean(&["www", "app.js", "Untitled-1"]);
    assert_eq!(item.1.read_with(cx, |app, _| tabs(app)), three);
    let item = again(cx, item).await;
    settled(cx, "three editors", |cx| tabs(item.1.read(cx)) == three).await;

    // Saved text and unsaved text.
    show(cx, &item, &shop.join("app.js"));
    write_text(cx, &item, "Hello, Code");
    command(cx, &item, "save");
    settled(cx, "the saved file", |cx| {
        !tabs(item.1.read(cx)).iter().any(|(_, dirty)| *dirty)
    })
    .await;
    let item = again(cx, item).await;
    let has = |item: &Item, cx: &App, text: &str| {
        texts(item.1.read(cx)).iter().any(|found| found == text)
    };
    settled(cx, "the saved text", |cx| has(&item, cx, "Hello, Code")).await;
    let readme = shop.join("readme.md");
    let mut item = item;
    for (delay, auto) in [(None, false), (Some(2), false), (None, true)] {
        set(
            cx,
            match auto {
                true => json!({"files.autoSave": "afterDelay", "files.autoSaveDelay": 60000}),
                false => json!({}),
            },
        );
        // Without a question about the text of the round before.
        while item.1.read_with(cx, |app, _| !app.tabs.is_empty()) {
            command(cx, &item, "workbench.action.revertAndCloseActiveEditor");
            draw(cx, &item, "");
        }
        fs::write(&readme, "# Shop\n").unwrap();
        command(cx, &item, "new");
        write_text(cx, &item, "Hello from Untitled");
        show(cx, &item, &readme);
        write_text(cx, &item, "Hello, Code");
        if let Some(seconds) = delay {
            let pause = Duration::from_secs(seconds);
            cx.background_executor().timer(pause).await;
        }
        item = again(cx, item).await;
        let expected = [
            ("Untitled-1".to_owned(), true),
            ("readme.md".to_owned(), !auto),
        ];
        settled(cx, "the editors with text", |cx| {
            let app = item.1.read(cx);
            tabs(app) == expected && texts(app) == ["Hello from Untitled", "Hello, Code"]
        })
        .await;
        let disk = fs::read_to_string(&readme).unwrap();
        assert_eq!(disk, if auto { "Hello, Code" } else { "# Shop\n" });
        draw(cx, &item, "scenarios-editors");
    }
}
