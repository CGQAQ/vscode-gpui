//! How a terminal looks: its cursor, colors and letters, the lines it keeps
//! and the bell.
use super::*;
use gpui::{AsyncApp, px};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("look");
    fs::create_dir_all(&base).unwrap();
    let file = base.join("notes.txt");
    fs::write(&file, "one\n").unwrap();
    let extension = root.with_file_name("terminal-look-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"shells","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { window, EventEmitter } = require('vscode');
exports.activate = context => {
  const written = new EventEmitter();
  context.subscriptions.push(written);
  window.createTerminal({ name: 'Shell',
    pty: { onDidWrite: written.event, open() {}, close() {}, handleInput() {} } }).show();
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        files: vec![file.into()],
        extensions: vec![extension],
        disable_extensions: false,
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            let name = format!("terminal.integrated.{name}");
            app.write_preference(false, &name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    wait_for!(|app: &Workbench, _: &App| app.terminal_names().len() == 1
        && app.bottom_visible
        && app.bottom == Bottom::Terminal);
    draw(cx, "");
    let term = view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    let write = |cx: &mut AsyncApp, text: &str| {
        term.update(cx, |term, cx| term.write_data(text, cx));
        draw(cx, "");
    };
    let focus = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |_, w, cx| w.focus(&term.focus_handle(cx), cx))
            .unwrap();
        draw(cx, "");
    };
    focus(cx);
    write(
        cx,
        "plain \x1b[34mblue \x1b[38;2;60;60;60mgrey \x1b[2mdim \x1b[0;1mbold \x1b[0;3mitalic\r\n\
         \x1b[0;4munder  line\x1b[0m \x1b[44m on blue \x1b[7m inverse \x1b[0m\r\n\
         ┌──────┐ 漢字 e\u{301}a => != 🎯.\r\n│ \x1b[34m█▓▒░\x1b[0m │ ab\r\n└──────┘ iiii.\r\n$ ",
    );
    draw(cx, "terminal-look");

    let cell = |cx: &mut AsyncApp| term.read_with(cx, |term, _| term.cell());
    let usual = cell(cx);
    for (name, value) in [
        ("letterSpacing", json!(3)),
        ("minimumContrastRatio", json!(1)),
        ("cursorStyle", json!("line")),
        ("cursorWidth", json!(3)),
    ] {
        set(cx, name, value);
    }
    assert_eq!(cell(cx).width, usual.width + px(3.));
    draw(cx, "terminal-look-changed");
    set(cx, "letterSpacing", json!(0));
    set(cx, "minimumContrastRatio", json!(7));
    // A program has the last word, but only where someone types.
    write(cx, "\x1b[4 q");
    draw(cx, "terminal-cursor-of-program");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    draw(cx, "terminal-cursor-inactive");
    write(cx, "\x1b[0 q");
    focus(cx);

    set(cx, "cursorBlinking", json!(true));
    wait_for!(|_: &Workbench, cx: &App| term.read(cx).blinked());
    write(cx, "x");
    assert!(!term.read_with(cx, |term, _| term.blinked()));
    wait_for!(|_: &Workbench, cx: &App| term.read(cx).blinked());
    set(cx, "cursorBlinking", json!(false));
    assert!(!term.read_with(cx, |term, _| term.blinked()));

    let lines: String = (0..300).map(|n| format!("line {n}\r\n")).collect();
    write(cx, &lines);
    let kept = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("workbench.action.terminal.scrollToTop"), w, cx)
            })
            .unwrap();
        draw(cx, "");
        term.read_with(cx, |term, _| term.scrolled())
    };
    assert!(kept(cx) > 290);
    set(cx, "scrollback", json!(20));
    assert_eq!(kept(cx), 20);
    set(cx, "scrollback", json!(500));
    assert_eq!(kept(cx), 20, "lines that are gone don't come back");
    write(cx, &lines);
    assert_eq!(kept(cx), 320);

    let bell = |app: &Workbench| app.terminals.rings();
    write(cx, "\x07");
    assert!(!view.read_with(cx, |app, _| bell(app)));
    set(cx, "enableVisualBell", json!(true));
    write(cx, "\x07");
    wait_for!(|app: &Workbench, _: &App| bell(app));
    draw(cx, "terminal-bell");
    wait_for!(|app: &Workbench, _: &App| !bell(app));
    println!(
        "Verified letter spacing, contrast, the shapes and blinking of the cursor, the number of kept lines and the bell of a terminal."
    );
}
