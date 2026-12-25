//! Two sounds or videos side by side: changes of a repository, two files, and
//! versions of an extension.
use super::*;
use crate::workbench::media::{
    Kind,
    decode::Trouble,
    pair::{Pair, Sides},
    player::{Event, Player},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gpui::{AsyncApp, PlatformInput, point};
use players_probe::{STATE, ask_page, picture_of, silence};
use serde_json::{Value, json};
use source_control::git_fixture::run as git;

const POINTER: &str = "version https://git-lfs.github.com/spec/v1
oid sha256:4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393
size 12345
";

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("player-diffs")
}

fn clip() -> Vec<u8> {
    let clip = include_str!("clip.txt").replace('\n', "");
    STANDARD.decode(clip).unwrap()
}

pub(super) fn launch(root: &Path) -> Launch {
    let extension = root.with_file_name("player-diffs-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"versions","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(extension.join("old.wav"), silence(7)).unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, Uri, workspace, EventEmitter } = require('vscode');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
exports.activate = context => context.subscriptions.push(
  workspace.registerFileSystemProvider('versions', {
    onDidChangeFile: new EventEmitter().event, watch() {}, readDirectory: () => [],
    stat: () => ({ type: 1, ctime: 0, mtime: 0, size: 1 }),
    readFile: () => readFileSync(join(__dirname, 'old.wav')),
    writeFile() {}, createDirectory() {}, delete() {}, rename() {},
  }, { isReadonly: true }),
  commands.registerCommand('versions.compare', path => commands.executeCommand('vscode.diff',
    Uri.parse('versions:/old.wav'), Uri.file(path), 'Old and New')));
",
    )
    .unwrap();

    let base = folder(root);
    fs::create_dir(&base).unwrap();
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["config", "core.autocrlf", "false"]);
    let save = |name: &str, contents: &[u8]| fs::write(base.join(name), contents).unwrap();
    save("song.wav", &silence(3));
    save("clip.webm", &clip());
    save("gone.wav", &silence(4));
    save("stored.webm", POINTER.as_bytes());
    git(&base, &["add", "--all"]);
    git(&base, &["commit", "-m", "first"]);
    save("song.wav", &silence(5));
    // Players skip what follows the end of a clip.
    save("clip.webm", &[clip(), vec![0xec, 0x80]].concat());
    save("added.wav", &silence(6));
    save("stored.webm", &clip());
    fs::remove_file(base.join("gone.wav")).unwrap();
    let mut launch = Launch::from_args([base.into_os_string()]).unwrap();
    launch.extensions = vec![extension];
    launch
}

fn pair(app: &Workbench) -> Option<&Pair> {
    match app.tabs.get(app.active)? {
        Tab::Images(pair) => Some(pair),
        _ => None,
    }
}

fn sides<'a>(app: &'a Workbench, cx: &'a App) -> Option<&'a Sides> {
    Some(pair(app)?.sides.read(cx))
}

fn player<'a>(app: &'a Workbench, side: usize, cx: &'a App) -> Option<&'a Entity<Player>> {
    sides(app, cx)?.players()[side]
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    // Wait until the page of a side is as wanted.
    macro_rules! wait_page {
        ($side:expr, $wanted:expr) => {{
            let wanted = $wanted;
            let mut state = Value::Null;
            for _ in 0..300 {
                state = ask_page(view, cx, STATE, |app, cx| player(app, $side, cx)).await;
                if !state.is_null() && wanted(&state) {
                    break;
                }
                let wait = Duration::from_millis(40);
                cx.background_executor().timer(wait).await;
                draw(cx, "");
            }
            assert!(!state.is_null() && wanted(&state), "{state:#}");
            state
        }};
    }
    macro_rules! lasts {
        ($side:expr, $length:expr) => {
            wait_page!($side, |s: &Value| s["length"] == $length
                && s["ready"].as_u64() >= Some(1))
        };
    }
    macro_rules! titled {
        ($title:expr) => {
            wait_for!(|app: &Workbench, _: &App| pair(app).is_some_and(|p| p.title == $title))
        };
    }
    let compare = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let path = base.join(name);
                let change = app.git.changes.iter().find(|change| change.path == path);
                let change = change.unwrap().clone();
                app.compare_change(change, false, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let shown = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let sides = sides(app, cx).unwrap();
            let players = sides.players().map(|side| side.is_some());
            (players, sides.viewers().map(|side| side.is_some()))
        })
    };
    let bytes = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| app.played_bytes(cx));
    let size = |seconds: usize| Some(silence(seconds as u32).len() as u64);
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 5);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.versions"));

    // The version of Git is on the left, the file on the right.
    compare(cx, "song.wav");
    titled!("song.wav (Working Tree)");
    let left = lasts!(0, 3);
    let right = lasts!(1, 5);
    for state in [&left, &right] {
        assert_eq!(state["attributes"], "controls controlslist");
        assert_eq!(
            (&state["failure"], &state["warning"]),
            (&json!(false), &json!(""))
        );
    }
    draw(cx, "player-diffs-sounds");
    // The status bar is about the side that was used last, at first the right one.
    assert_eq!(bytes(cx), size(5));
    let focus = |cx: &mut AsyncApp, side: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let player = player(app, side, cx).unwrap().clone();
                w.focus(&player.focus_handle(cx), cx);
                // The window of a check is in the background, where the focus
                // tells nothing.
                player.update(cx, |_, cx| cx.emit(Event::Used));
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    focus(cx, 0);
    assert_eq!(bytes(cx), size(3));
    focus(cx, 1);
    assert_eq!(bytes(cx), size(5));

    // Each side plays on its own. The file is followed, and the other side goes on.
    let at = "document.querySelector('audio').currentTime = 2";
    ask_page(view, cx, at, |app, cx| player(app, 0, cx)).await;
    fs::write(base.join("song.wav"), silence(8)).unwrap();
    lasts!(1, 8);
    assert_eq!(lasts!(0, 3)["at"], 2);
    // The same comparison stays in its tab.
    let count = view.read_with(cx, |app, _| app.tabs.len());
    compare(cx, "song.wav");
    draw(cx, "");
    assert_eq!(view.read_with(cx, |app, _| app.tabs.len()), count);
    assert_eq!(lasts!(0, 3)["at"], 2);

    // The line between the pages moves, and both take their new room.
    let places = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let sides = sides(app, cx).unwrap();
            let room = sides.room();
            (sides.share(), room)
        })
    };
    let (share, room) = places(cx);
    assert_eq!(share, 0.5);
    let from = point(room.center().x, room.center().y);
    let to = point(from.x + px(120.), from.y);
    let mouse = |cx: &mut AsyncApp, inputs: Vec<PlatformInput>| {
        for input in inputs {
            view.downgrade()
                .update_in(cx, |_, w, cx| {
                    w.defer(cx, move |w, cx| {
                        w.dispatch_event(input, cx);
                    });
                })
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        }
    };
    let button = gpui::MouseButton::Left;
    let press = |position, click_count| {
        PlatformInput::MouseDown(gpui::MouseDownEvent {
            button,
            position,
            click_count,
            ..Default::default()
        })
    };
    let lift = |position, click_count| {
        PlatformInput::MouseUp(gpui::MouseUpEvent {
            button,
            position,
            click_count,
            ..Default::default()
        })
    };
    let drag = PlatformInput::MouseMove(gpui::MouseMoveEvent {
        position: to,
        pressed_button: Some(button),
        ..Default::default()
    });
    mouse(cx, vec![press(from, 1), drag, lift(to, 1)]);
    let (share, _) = places(cx);
    assert!(share > 0.55, "{share}");
    draw(cx, "player-diffs-line");
    mouse(cx, vec![press(to, 2), lift(to, 2)]);
    assert_eq!(places(cx).0, 0.5);

    // Videos, new and deleted files, and a version that Git does not have.
    compare(cx, "clip.webm");
    titled!("clip.webm (Working Tree)");
    for side in [0, 1] {
        let state = wait_page!(side, |s: &Value| s["ready"].as_u64() >= Some(1));
        assert_eq!(
            (&state["kind"], &state["size"]),
            (&json!("video"), &json!([64, 48]))
        );
        // Only a tab of one video can be shown large.
        assert_eq!(state["attributes"], "controls controlslist playsinline");
    }
    draw(cx, "player-diffs-videos");
    for (side, name) in ["player-diffs-old", "player-diffs-new"].iter().enumerate() {
        picture_of(view, cx, name, |app, cx| player(app, side, cx)).await;
    }
    compare(cx, "added.wav");
    titled!("added.wav (Working Tree)");
    lasts!(1, 6);
    assert_eq!(shown(cx), ([false, true], [false; 2]));
    assert_eq!(bytes(cx), size(6));
    compare(cx, "gone.wav");
    titled!("gone.wav (Working Tree)");
    lasts!(0, 4);
    assert_eq!(shown(cx), ([true, false], [false; 2]));
    assert_eq!(bytes(cx), size(4));
    compare(cx, "stored.webm");
    titled!("stored.webm (Working Tree)");
    wait_page!(1, |s: &Value| s["ready"].as_u64() >= Some(1));
    assert_eq!(shown(cx), ([false, true], [true, false]));
    wait_for!(|app: &Workbench, cx: &App| {
        let viewer = sides(app, cx).unwrap().viewers()[0].unwrap();
        viewer.read(cx).trouble() == Some(Trouble::Stored)
    });
    draw(cx, "player-diffs-stored");

    // Two files, and a version of an extension beside a file.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.compare_files(base.join("added.wav"), base.join("song.wav"), w, cx);
        })
        .unwrap();
    titled!("added.wav ↔ song.wav");
    lasts!(0, 6);
    lasts!(1, 8);
    view.read_with(cx, |app, _| {
        let path = base.join("added.wav");
        app.send(json!({"type":"command","id":"versions.compare","args":[path]}));
    });
    titled!("Old and New");
    lasts!(0, 7);
    lasts!(1, 6);

    // The copies of old versions go with their tabs.
    let copy = view.read_with(cx, |app, cx| {
        player(app, 0, cx).unwrap().read(cx).path().to_owned()
    });
    assert!(copy.is_file() && !copy.starts_with(&base));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("close"), w, cx))
        .unwrap();
    draw(cx, "");
    for _ in 0..200 {
        if !copy.exists() {
            break;
        }
        let wait = Duration::from_millis(40);
        cx.background_executor().timer(wait).await;
        draw(cx, "");
    }
    assert!(!copy.exists() && !copy.parent().unwrap().exists());

    // The settings can ask for something else.
    view.update(cx, |app, cx| {
        assert!(app.compares_images(&base.join("song.wav")));
        assert!(!app.compares_images(&base.join("notes.pdf")));
        app.settings.user["workbench.diffEditorAssociations"] =
            json!({"*.wav": "default", "*.ogx": Kind::Audio.id()});
        app.apply_settings(cx);
        assert!(!app.compares_images(&base.join("song.wav")));
        assert!(app.compares_images(&base.join("song.ogx")));
    });
    println!(
        "Verified sounds and videos side by side: changes in Git, the side for the status bar, changes on disk, the line between them, two files, versions of an extension, and the setting for texts."
    );
}
