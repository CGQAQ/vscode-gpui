//! A shell that takes its time for every key, as one behind a slow line does.
//! What somebody types shows before it answers.
use super::{terminals::profiles, *};
use gpui::AsyncApp;

/// Answers each key after a while. `quick` ends that, and
/// `secret` asks for something that nobody may see.
const SHELL: &str = r#"
let wait = 600, line = '', at = 0, secret = false;
const say = text => process.stdout.write(text);
const enter = () => {
  const was = line;
  [line, at] = ['', 0];
  if (secret) say(`\r\ngot ${was.length} letters`);
  secret = was === 'secret' && !secret;
  if (was === 'quick') wait = 0;
  say(secret ? '\r\nPassword: ' : '\r\n$ ');
};
const press = key => {
  if (key === '\r') return enter();
  if (key === '\x1b[D') return at && (at--, say('\b'));
  if (key === '\x7f' || key === '\b') {
    if (!at) return;
    line = line.slice(0, --at) + line.slice(at + 1);
    return secret || say(`\b\x1b[K${line.slice(at)}${'\b'.repeat(line.length - at)}`);
  }
  if (key < ' ' || key.length > 1) return;
  line = line.slice(0, at) + key + line.slice(at++);
  if (!secret) say(key + line.slice(at) + '\b'.repeat(line.length - at));
};
process.stdin.setRawMode(true);
process.stdin.on('data', data => {
  for (const [key] of data.toString().matchAll(/\x1b\[.|./gs)) setTimeout(press, wait, key);
});
say('$ ');
"#;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("echo");
    fs::create_dir_all(&base).unwrap();
    let script = base.join("shell.cjs");
    fs::write(&script, SHELL).unwrap();
    let node = std::env::var_os("CODE_GPUI_NODE").unwrap_or("node".into());
    let profile = root.with_file_name("terminal-echo-profile");
    fs::create_dir_all(&profile).unwrap();
    let settings = json!({
        (profiles::key("defaultProfile")): "Slow",
        (profiles::key("profiles")): {
            "Slow": { "path": node.to_string_lossy(), "args": [script] },
        },
        "terminal.integrated.localEchoEnabled": "on",
        "terminal.integrated.localEchoLatencyThreshold": 200,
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
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("terminalNew"), w, cx))
        .unwrap();
    draw(cx, "");
    let term = view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    view.downgrade()
        .update_in(cx, |_, w, cx| w.focus(&term.focus_handle(cx), cx))
        .unwrap();
    draw(cx, "");
    let last = |cx: &App| {
        let text = term.read(cx).contents();
        text.lines()
            .last()
            .unwrap_or_default()
            .trim_end()
            .to_owned()
    };
    let guess = |cx: &mut AsyncApp| {
        draw(cx, "");
        term.read_with(cx, |term, _| term.guessed())
    };
    macro_rules! shows {
        ($line:expr) => {
            wait_for!(|_: &Workbench, cx: &App| {
                last(cx) == $line && term.read(cx).guessed().is_none()
            })
        };
    }
    shows!("$");

    // Nobody knows yet that this program is slow. After some keys it is clear.
    for (letter, line) in [
        ("a", "$ a"),
        ("b", "$ ab"),
        ("c", "$ abc"),
        ("d", "$ abcd"),
        ("e", "$ abcde"),
        ("f", "$ abcdef"),
    ] {
        key(cx, letter);
        assert_eq!(guess(cx), None);
        shows!(line);
    }
    key(cx, "g");
    assert_eq!(guess(cx), Some(("g".into(), 9)));
    key(cx, "h");
    key(cx, "i");
    assert_eq!(guess(cx), Some(("ghi".into(), 11)));
    assert_eq!(cx.update(|cx| last(cx)), "$ abcdef");
    draw(cx, "terminal-echo");
    shows!("$ abcdefghi");

    // Other keys that somebody edits a line with.
    for letter in ["backspace", "backspace", "left", "x"] {
        key(cx, letter);
    }
    assert_eq!(guess(cx), Some(("x  ".into(), 9)));
    shows!("$ abcdefxg");

    // The next line begins with a letter that waits, so a password is safe.
    key(cx, "enter");
    shows!("$");
    for letter in ["s", "e", "c", "r", "e", "t"] {
        key(cx, letter);
    }
    assert_eq!(guess(cx), None);
    shows!("$ secret");
    key(cx, "enter");
    shows!("Password:");
    for letter in ["o", "p", "e", "n"] {
        key(cx, letter);
        assert_eq!(guess(cx), None);
    }
    wait_for!(|_: &Workbench, cx: &App| !term.read(cx).awaits_echo());
    assert_eq!(cx.update(|cx| last(cx)), "Password:");
    key(cx, "enter");
    shows!("$");
    let text = term.read_with(cx, |term, _| term.contents());
    assert!(text.contains("got 4 letters") && !text.contains("open"));

    // They can look different.
    view.update(cx, |app, cx| {
        let key = "terminal.integrated.localEchoStyle";
        app.write_preference(false, key, json!("#ff8800"), cx)
            .unwrap();
    });
    key(cx, "q");
    shows!("$ q");
    for letter in ["u", "i", "c", "k"] {
        key(cx, letter);
    }
    assert_eq!(guess(cx), Some(("uick".into(), 7)));
    draw(cx, "terminal-echo-color");
    key(cx, "enter");
    shows!("$");

    // Nothing is needed any more when the program answers soon. While other
    // workflows run, some answers can be late.
    let mut line = "$ ".to_owned();
    for round in 0.. {
        for _ in 0..20 {
            key(cx, "z");
            line.push('z');
            shows!(line);
        }
        key(cx, "z");
        line.push('z');
        if guess(cx).is_none() {
            break;
        }
        assert!(round < 3);
        shows!(line);
    }
    shows!(line);
    println!(
        "Verified letters that show before a slow program prints them, other keys, a password, looks of their own and programs that answer soon."
    );
}
