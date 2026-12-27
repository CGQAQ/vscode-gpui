//! The debugger for scripts that comes along: an open file starts without a
//! configuration, stops at its breakpoint and shows its values. A program that
//! somebody starts in the debug terminal stops there, too.
use super::*;
use gpui::AsyncApp;
use host::debug::Status;

const SCRIPT: &str = "class Tree {
  constructor(kind, apples) {
    Object.assign(this, { kind, apples });
  }
}

function harvest(trees) {
  const basket = new Map();
  for (const { kind, apples } of trees) {
    basket.set(kind, apples.length);
  }
  return basket;
}

const orchard = [new Tree('Boskoop', [82, 75]), new Tree('Gala', [61])];
const basket = await Promise.resolve(orchard).then(harvest);
console.log('picked', basket);
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("orchard");
    let profile = root.with_file_name("orchard-profile");
    fs::create_dir_all(&base).unwrap();
    fs::create_dir(&profile).unwrap();
    let script = base.join("orchard.mjs");
    fs::write(&script, SCRIPT).unwrap();
    // A shell that keeps no history.
    let shell = match cfg!(windows) {
        true => json!({"path": std::env::var("ComSpec").unwrap(), "args": ["/d", "/q"]}),
        false => json!({"path": "/bin/sh"}),
    };
    let key = terminals::profiles::key;
    let settings = json!({
        (key("defaultProfile")): "Plain",
        (key("profiles")): {"Plain": shell},
    });
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    terminals::profiles::probe::PROFILE.set(profile).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![script.into()],
        extensions: vec![],
    }
}

/// The value of a variable in the open scopes.
fn value(app: &Workbench, name: &str) -> Option<String> {
    let rows = app.debug.value_rows(debug::values::Pane::Variables);
    let row = rows.iter().find(|row| row.item.name == name)?;
    Some(row.item.value.clone())
}

fn stopped(line: usize) -> impl Fn(&Workbench, &App) -> bool {
    move |app, _| {
        let top = app.debug.frames.first();
        app.debug.status == Status::Paused && top.is_some_and(|frame| frame.line == line)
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
    let idle = |app: &Workbench, _: &App| app.debug.status == Status::Idle;
    let printed = |text: &'static str| {
        move |app: &Workbench, _: &App| {
            app.repl
                .output()
                .iter()
                .any(|line| line.text.contains(text))
        }
    };

    wait_for!(|app: &Workbench, _: &App| {
        let runs = app.debug.debuggers.as_ref();
        runs.is_some_and(|list| list.iter().any(|language| language == "javascript"))
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            let start = Pos {
                line: 9,
                character: 4,
            };
            app.set_selection(app.active, start, start, cx);
        })
        .unwrap();
    draw(cx, "");
    key(cx, "f9");
    wait_for!(|app: &Workbench, _: &App| app.debug.points.len() == 1);
    key(cx, "f5");
    wait_for!(stopped(10));
    wait_for!(|app: &Workbench, _: &App| value(app, "kind").as_deref() == Some("'Boskoop'"));
    view.read_with(cx, |app, _| {
        assert_eq!(app.debug.points[0].binding.verified, Some(true));
        assert_eq!(app.debug.frames[0].name, "harvest");
        assert!(app.debug.frames.iter().any(|frame| frame.label));
    });
    draw(cx, "js-debug");
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| value(app, "kind").as_deref() == Some("'Gala'"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.evaluate_in_console("[...basket.keys(), apples[0] * 2]", w, cx)
        })
        .unwrap();
    wait_for!(printed("122"));
    draw(cx, "js-debug-console");
    key(cx, "f10");
    wait_for!(stopped(12));
    key(cx, "f5");
    wait_for!(idle);
    wait_for!(printed("picked"));
    draw(cx, "js-debug-printed");

    // The same breakpoint counts for what runs in the terminal of the debugger.
    view.read_with(cx, |app, _| {
        app.execute("extension.js-debug.createDebuggerTerminal")
    });
    wait_for!(|app: &Workbench, cx: &App| {
        let front = app.active_terminal();
        front.is_some_and(|terminal| terminal.read(cx).contents().contains("orchard"))
    });
    draw(cx, "");
    for ch in "node orchard.mjs".chars() {
        let name = match ch {
            ' ' => "space",
            ch => Box::leak(ch.to_string().into_boxed_str()),
        };
        key(cx, name);
    }
    key(cx, "enter");
    wait_for!(stopped(10));
    wait_for!(|app: &Workbench, _: &App| value(app, "kind").as_deref() == Some("'Boskoop'"));
    draw(cx, "js-debug-terminal");
    key(cx, "shift-f5");
    wait_for!(idle);
    println!(
        "Verified a script that is debugged without a configuration, its values, console and stack, and a program in the terminal of the debugger."
    );
}
