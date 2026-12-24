//! A program that prints pictures in all three forms, and one that asks what
//! exactly was pressed. Both talk to the terminal through the real console.
//! That of Windows only lets the form of iTerm through, so the others go
//! straight to the terminal there, as those of extensions do.
use super::{terminals::profiles, *};
use crate::terminal::integration;
use gpui::{AsyncApp, KeyUpEvent, PlatformInput};

/// Prints a red Sixel, a green file as iTerm wants it, and blue dots as Kitty
/// does. They are 100 pixels wide and 40 high.
const PICTURES: &str = r#"
const { deflateSync, crc32 } = require('node:zlib');
const chunk = (name, data) => {
  const out = Buffer.alloc(data.length + 12);
  out.writeUInt32BE(data.length); out.write(name, 4); data.copy(out, 8);
  out.writeUInt32BE(crc32(out.subarray(4, data.length + 8)), data.length + 8);
  return out;
};
const png = (w, h, color) => {
  const head = Buffer.alloc(13);
  head.writeUInt32BE(w); head.writeUInt32BE(h, 4); head.set([8, 2], 8);
  const row = Buffer.concat([Buffer.from([0]), ...Array(w).fill(Buffer.from(color))]);
  const data = deflateSync(Buffer.concat(Array(h).fill(row)));
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk('IHDR', head), chunk('IDAT', data), chunk('IEND', Buffer.alloc(0))]).toString('base64');
};
const say = text => process.stdout.write(text);
const line = `#1!100~-`;
if (process.argv[2] === 'sixel') say(`\x1bPq"1;1;100;40#1;2;100;0;0${line.repeat(6)}#1!100N\x1b\\`);
if (process.argv[2] === 'iterm') say(`\x1b]1337;File=inline=1;width=100px;height=40px:${png(50, 20, [0, 200, 0])}\x07`);
if (process.argv[2] === 'kitty') say(`\x1b_Ga=T,f=100,q=2;${png(100, 40, [0, 0, 255])}\x1b\\`);
say('\r\nshown ' + process.argv[2] + '\r\n');
"#;

/// Writes down what comes from the terminal.
const KEYS: &str = r#"
const { appendFileSync } = require('node:fs');
process.stdin.setRawMode(true);
process.stdin.on('data', data => {
  appendFileSync('keys.txt', JSON.stringify(data.toString()) + '\n');
  if (data.toString() === 'q') { process.stdout.write('\x1b[<u'); process.exit(); }
});
process.stdout.write(`\x1b[>${process.argv[2]}u\x1b[?u\x1b[c` + 'asked\r\n');
"#;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("pictures");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("show.cjs"), PICTURES).unwrap();
    fs::write(base.join("keys.cjs"), KEYS).unwrap();
    let profile = root.with_file_name("terminal-pictures-profile");
    let home = profile.join("home");
    fs::create_dir_all(&home).unwrap();
    integration::SCRIPTS
        .set(terminal_suggest_probe::scripts(&home))
        .unwrap();
    let node = std::env::var_os("CODE_GPUI_NODE").unwrap_or("node".into());
    let env = json!({
        "HOME": home, "HISTFILE": home.join("history"), "NODE": node.to_string_lossy(),
    });
    #[cfg(windows)]
    let shell = json!({
        "path": PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe"),
        "args": ["-NoLogo", "-NoProfile"], "env": env,
    });
    #[cfg(unix)]
    let shell = json!({ "path": "/bin/bash", "env": env });
    let settings = json!({
        (profiles::key("defaultProfile")): "Own",
        (profiles::key("profiles")): { "Own": shell },
        "terminal.integrated.enableImages": true,
    });
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch::from_args(["--disable-extensions".into(), base.into_os_string()]).unwrap()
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
    view.update(cx, |app, cx| {
        app.bottom_height = 420.;
        cx.notify();
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("terminalNew"), w, cx))
        .unwrap();
    draw(cx, "");
    let term = view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    let ready = |cx: &App| {
        let term = term.read(cx);
        term.typed_text().is_some_and(|text| text.is_empty()) && term.running().is_none()
    };
    let run = |cx: &mut AsyncApp, script: &str| {
        let program = if cfg!(windows) {
            "& $env:NODE"
        } else {
            "\"$NODE\""
        };
        let text = format!("{program} {script}");
        term.update(cx, |term, cx| term.run_text(&text, true, false, cx));
    };
    let focus = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |_, w, cx| w.focus(&term.focus_handle(cx), cx))
            .unwrap();
        draw(cx, "");
    };
    wait_for!(|_: &Workbench, cx: &App| ready(cx));
    let folder = view.read_with(cx, |app, _| app.workspace.project.folders[0].path.clone());
    let count = |cx: &mut AsyncApp| term.read_with(cx, |term, _| term.picture_count());
    macro_rules! show {
        ($form:literal) => {
            let had = count(cx);
            run(cx, concat!("show.cjs ", $form));
            wait_for!(|_: &Workbench, cx: &App| {
                let text = concat!("\nshown ", $form);
                term.read(cx).contents().contains(text) && ready(cx)
            });
            assert_eq!(count(cx), had + 1, $form);
        };
    }
    show!("iterm");
    focus(cx);

    // The rows of a picture do not confuse what is typed below it.
    macro_rules! typed {
        ($text:literal) => {
            wait_for!(|_: &Workbench, cx: &App| {
                term.read(cx).typed_text().as_deref() == Some($text)
            })
        };
    }
    for name in ["e", "c", "h", "o", "space", "t", "w", "o"] {
        key(cx, name);
    }
    typed!("echo two");
    for name in ["backspace", "left", "left", "x"] {
        key(cx, name);
    }
    typed!("echo xtw");
    for name in ["end", "backspace", "backspace", "backspace", "1"] {
        key(cx, name);
    }
    typed!("echo 1");
    draw(cx, "terminal-pictures-typed");
    key(cx, "enter");
    wait_for!(|_: &Workbench, cx: &App| {
        term.read(cx).contents().contains("\n1\n") && ready(cx)
    });
    draw(cx, "");
    view.update(cx, |app, cx| {
        app.bottom_height = 380.;
        cx.notify();
    });
    draw(cx, "");
    cx.background_executor().timer(Duration::from_secs(1)).await;
    draw(cx, "terminal-pictures-resized");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("workbench.action.terminal.clear"), w, cx)
        })
        .unwrap();
    assert_eq!(count(cx), 0);
    wait_for!(|_: &Workbench, cx: &App| ready(cx));

    // What a program hears when it asks for more about keys.
    let file = folder.join("keys.txt");
    let heard = || fs::read_to_string(&file).unwrap_or_default();
    let said = |text: &str| heard().contains(text);
    macro_rules! begin {
        ($wishes:literal) => {
            let _ = fs::remove_file(&file);
            run(cx, concat!("keys.cjs ", $wishes));
            wait_for!(|_: &Workbench, _: &App| said(concat!("\\u001b[?", $wishes, "u")));
        };
    }
    begin!(1);
    for name in ["shift-enter", "enter", "ctrl-i", "tab", "a"] {
        key(cx, name);
    }
    wait_for!(|_: &Workbench, _: &App| said("a\""));
    for text in ["\\u001b[13;2u", "\\r", "\\u001b[105;5u", "\\t"] {
        assert!(said(text), "{text}");
    }
    key(cx, "q");
    wait_for!(|_: &Workbench, cx: &App| ready(cx));

    // This one also wants to know when a key comes up.
    begin!(3);
    key(cx, "up");
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            w.defer(cx, |w, cx| {
                let keystroke = Keystroke::parse("up").unwrap();
                w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
            });
        })
        .unwrap();
    draw(cx, "");
    wait_for!(|_: &Workbench, _: &App| said("\\u001b[1;1:3A"));
    key(cx, "q");
    wait_for!(|_: &Workbench, cx: &App| ready(cx));

    // Nobody asks now, so Shift+Enter is Enter again.
    assert_eq!(term.read_with(cx, |term, _| term.key_wishes()), 0);
    // What no console sees any more comes last.
    if cfg!(windows) {
        for form in ["sixel", "kitty"] {
            let node = std::env::var_os("CODE_GPUI_NODE").unwrap_or("node".into());
            let mut program = std::process::Command::new(node);
            let program = program.args(["show.cjs", form]).current_dir(&folder);
            let output = String::from_utf8(program.output().unwrap().stdout).unwrap();
            term.update(cx, |term, _| term.print(&format!("\r\n{output}")));
        }
        assert_eq!(count(cx), 2);
    } else {
        show!("sixel");
        show!("kitty");
    }
    draw(cx, "terminal-pictures-forms");
    println!(
        "Verified pictures of programs in the terminal, and keys that a program can tell apart."
    );
}
