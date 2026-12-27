//! More of debugging on "another computer": several programs at once, one that
//! already runs, tasks before and after, debuggers that are reached in other
//! ways, one of this computer, loaded scripts, bytes, a page that is ready, and
//! a test that is debugged.
use super::*;
use crate::{
    remote,
    workbench::{
        debug::{memory, scripts},
        distant::Reach,
    },
};
use gpui::AsyncApp;
use host::debug::Status;
use std::{net::TcpListener, sync::OnceLock};

/// The program over there has this port, so it needs another one here.
static SITE: OnceLock<TcpListener> = OnceLock::new();

fn site() -> String {
    let site = SITE.get_or_init(|| TcpListener::bind("127.0.0.1:0").unwrap());
    format!("http://{}/a?b=c", site.local_addr().unwrap())
}

/// The folder as the window knows it, and the other side.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let path = there.join("files").to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), there)
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy(&entry.path(), &to),
            false => drop(fs::copy(entry.path(), to).unwrap()),
        }
    }
}

pub(super) fn launch(root: &Path, cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install_all(cx);
    answers::expect(cx, question, "Trust Workspace");
    let (folder, there) = folder();
    let home = Path::new(env!("CARGO_MANIFEST_DIR"));
    let boxed = home.join("host/test/remote-debug");
    copy(&boxed, &there.join("server/extensions/test.boxed-1.0.0"));
    // VS Code's server brings this one along.
    let ready = "debug-server-ready";
    let own = home.join("host/dist/extensions").join(ready);
    copy(&own, &there.join("server/builtin").join(ready));
    // The same debugger once more, for this computer only.
    let near = root.join("near");
    copy(&boxed, &near);
    let manifest = json!({
        "publisher":"test", "name":"near", "version":"1.0.0", "main":"./extension.cjs",
        "engines":{"vscode":"^1.90.0"}, "extensionKind":["ui"], "activationEvents":["onDebug"],
        "capabilities":{"untrustedWorkspaces":{"supported":true}},
        "contributes":{"debuggers":[{"type":"near", "label":"Near"}]}
    });
    fs::write(near.join("package.json"), manifest.to_string()).unwrap();

    let config = |name: &str, more: Value| {
        let mut all = json!({
            "type":"boxed", "request":"launch", "name":name, "program":"${workspaceFolder}/app.js"
        });
        let fields = all.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        all
    };
    let files = there.join("files");
    fs::create_dir_all(files.join(".vscode")).unwrap();
    fs::create_dir_all(files.join("lib")).unwrap();
    fs::write(files.join("app.js"), "// over there\nadd(1, 2);\n").unwrap();
    fs::write(files.join("lib/part.js"), "// a part\n").unwrap();
    let write =
        "require('fs').writeFileSync(process.argv[2], process.env.CODE_GPUI_SIDE ?? 'here')";
    fs::write(files.join("write.cjs"), write).unwrap();
    let ready = json!({"pattern":"Listening on (.*)", "uriFormat":"%s"});
    let all = json!({"version":"0.2.0", "configurations":[
        config("Server", json!({"with":"server"})),
        config("Pipe", json!({"with":"pipe"})),
        config("Inline", json!({"with":"extension"})),
        config("Near", json!({"with":"extension", "type":"near"})),
        config("Attach", json!({"request":"attach", "processId":"${command:PickProcess}"})),
        config("Prepared", json!({"preLaunchTask":"Before", "postDebugTask":"After"})),
        config("Ready", json!({"url":site(), "serverReadyAction":ready})),
    ], "compounds":[{"name":"Both", "configurations":["Server", "Inline"], "stopAll":true}]});
    fs::write(files.join(".vscode/launch.json"), all.to_string()).unwrap();
    let node = std::env::var("CODE_GPUI_NODE").expect("a program that both sides have");
    let task = |label: &str, file: &str| {
        json!({"label":label, "type":"process", "command":node, "problemMatcher":[],
            "args":["${workspaceFolder}/write.cjs", format!("${{workspaceFolder}}/{file}")]})
    };
    let tasks = json!({"version":"2.0.0", "tasks":[
        task("Before", "before.txt"), task("After", "after.txt"),
    ]});
    fs::write(files.join(".vscode/tasks.json"), tasks.to_string()).unwrap();
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![home.join("host/test/remote-fixture"), near],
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
    let (folder, there) = &folder();
    let app_file = &folder.join("app.js");
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let said = |text: &'static str| {
        move |app: &Workbench, _: &App| {
            let lines = app.repl.output();
            lines.iter().any(|line| line.text.contains(text))
        }
    };
    let idle = |app: &Workbench, _: &App| app.debug.status == Status::Idle;
    let paused = |app: &Workbench, _: &App| app.debug.status == Status::Paused;
    macro_rules! begin {
        ($title:literal) => {
            command(cx, "debug.selectAndStart");
            wait_for!(|app: &Workbench, _: &App| {
                app.picker.is_some() && app.choices.iter().any(|row| row.title == $title)
            });
            view.update(cx, |app, _| {
                let at = app.choices.iter().position(|row| row.title == $title);
                app.selected = at.unwrap();
            });
            key(cx, "enter");
        };
    }
    macro_rules! end {
        () => {
            command(cx, "debug.stopAll");
            wait_for!(idle);
        };
    }
    // What is started for a program needs the user's review.
    macro_rules! agree {
        ($picture:literal) => {
            wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
            draw(cx, $picture);
            view.update(cx, |app, cx| {
                app.answer_task(app.tasks.reviewing().unwrap(), true, cx)
            });
        };
    }

    wait_for!(|app: &Workbench, cx: &App| {
        let loaded = app.is_loaded("test.boxed") && app.is_loaded("test.near");
        app.distant.reach() == Reach::Here && answers::done(cx) && loaded && app.is_settled()
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.bottom_height = 300.;
            app.open_file(app_file, None, w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(app_file));
    view.update(cx, |app, cx| app.toggle_point(app_file.clone(), 2, cx));
    command(cx, "debug.console");

    // Two programs with one start. Their debuggers are reached in two ways.
    begin!("Both");
    wait_for!(|app: &Workbench, _: &App| {
        let all = &app.debug.sessions;
        all.len() == 2 && all.iter().all(|one| one.status == Status::Paused)
    });
    // The text makes room for a place in the line a moment later.
    wait_for!(|app: &Workbench, cx: &App| {
        let editor = app.tabs[app.active].editor().unwrap().read(cx);
        let start = |offset: usize| {
            let bounds = editor.range_to_bounds(&(offset..offset)).unwrap();
            bounds.left()
        };
        start(16) - start(15) > (start(15) - start(14)) * 1.5
    });
    draw(cx, "remote-debuggers-both");
    command(cx, "debug.stop");
    wait_for!(idle);
    begin!("Pipe");
    wait_for!(said("The pipe runs there."));
    wait_for!(paused);

    // Its scripts are files over there. The editor takes the keyboard when the
    // call stack arrives.
    wait_for!(|app: &Workbench, _: &App| !app.debug.frames.is_empty());
    command(cx, scripts::FOCUS);
    wait_for!(|app: &Workbench, _: &App| {
        let rows = app.debug.scripts.rows();
        ["app.js", "lib"].map(|name| rows.iter().any(|row| row.label == name)) == [true; 2]
    });
    let chosen = |app: &Workbench| {
        let rows = app.debug.scripts.rows();
        let chosen = app.debug.scripts.list.chosen.clone()?;
        Some(rows.iter().find(|row| row.key == chosen)?.label.clone())
    };
    for (name, then) in [("lib", "right"), ("part.js", "enter")] {
        for _ in 0..20 {
            if view.read_with(cx, |app, _| chosen(app).as_deref() == Some(name)) {
                break;
            }
            key(cx, "down");
            draw(cx, "");
        }
        view.read_with(cx, |app, _| assert_eq!(chosen(app).as_deref(), Some(name)));
        key(cx, then);
        draw(cx, "");
    }
    let part = &folder.join("lib/part.js".split('/').collect::<PathBuf>());
    wait_for!(|app: &Workbench, cx: &App| {
        app.active_path() == Some(part) && app.line_text(part, 0, cx) == Ok("// a part".into())
    });
    draw(cx, "remote-debuggers-scripts");

    // The bytes of a value.
    let side = |app: &Workbench, _: &App| {
        let mut all = app.debug.variables.values().flatten();
        all.any(|value| value.name == "side" && value.value == "there")
    };
    wait_for!(side);
    command(cx, "workbench.debug.action.focusVariablesView");
    key(cx, "down");
    draw(cx, "");
    command(cx, memory::VIEW);
    wait_for!(|app: &Workbench, _: &App| {
        let bytes: Vec<_> = app.debug.memory.bytes.iter().flatten().copied().collect();
        bytes == *b"there"
    });
    draw(cx, "");
    draw(cx, "remote-debuggers-memory");
    end!();

    // One that this computer brings along stays here.
    begin!("Near");
    wait_for!(said("The extension runs here."));
    end!();

    // A program that already runs. A command over there finds it.
    begin!("Attach");
    agree!("remote-debuggers-attach");
    wait_for!(said("Attached to a process there"));
    wait_for!(paused);
    end!();

    // Tasks before and after it.
    let wrote = |name: &str| {
        let path = there.join("files").join(name);
        move |_: &Workbench, _: &App| fs::read_to_string(&path).is_ok_and(|text| text == "there")
    };
    begin!("Prepared");
    agree!("remote-debuggers-before");
    wait_for!(paused);
    wait_for!(wrote("before.txt"));
    assert!(!there.join("files/after.txt").exists());
    command(cx, "debug.stopAll");
    agree!("");
    wait_for!(wrote("after.txt"));
    wait_for!(idle);

    // Its page gets an address of this computer.
    begin!("Ready");
    let site = &site();
    wait_for!(|app: &Workbench, _: &App| {
        let lines = app.repl.output();
        lines.iter().any(|line| line.text.contains(site))
    });
    wait_for!(|app: &Workbench, _: &App| {
        let mut all = app.notices.list.items().iter();
        all.any(|note| {
            let text = &note.text.raw;
            text.starts_with("Open link: http://")
                && text.ends_with("/a?b=c")
                && !text.contains(site)
        })
    });
    draw(cx, "remote-debuggers-page");
    end!();

    // A test stops at the same line.
    command(cx, "testing.debugAll");
    // The extension starts it, so the app asks first.
    wait_for!(|app: &Workbench, _: &App| {
        app.picker.is_some() && app.choices.iter().any(|row| row.title == "Test")
    });
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        let frame = app.debug.frames.first();
        app.debug.status == Status::Paused
            && frame.is_some_and(|frame| frame.path.as_ref() == Some(app_file) && frame.line == 2)
    });
    wait_for!(|app: &Workbench, _: &App| app.testing.running);
    draw(cx, "remote-debuggers-test");
    end!();
    wait_for!(|app: &Workbench, _: &App| !app.testing.running);
    println!(
        "Verified more of debugging on another computer: several programs, tasks before and after one, one that runs already, debuggers behind a port, a pipe and here, scripts, bytes, a page that is ready, and a test."
    );
}
