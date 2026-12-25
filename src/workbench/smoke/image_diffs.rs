//! Two pictures side by side: changes of a repository, versions of a file,
//! two files, and pictures of an extension.
use super::*;
use crate::workbench::media::{self, decode::Trouble, viewer::Viewer, zoom::Scale};
use gpui::{AsyncApp, Modifiers, MouseMoveEvent, PlatformInput, point};
use image::{Rgba, RgbaImage};
use source_control::git_fixture::run as git;

const POINTER: &str = "version https://git-lfs.github.com/spec/v1
oid sha256:4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393
size 12345
";
const RED: [u8; 3] = [200, 40, 40];
const GREEN: [u8; 3] = [40, 160, 60];
const BLUE: [u8; 3] = [40, 80, 200];

fn plain(width: u32, height: u32, [r, g, b]: [u8; 3]) -> RgbaImage {
    RgbaImage::from_pixel(width, height, Rgba([r, g, b, 255]))
}

fn drawing(color: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80"><rect width="80" height="80" fill="{color}"/></svg>"#
    )
}

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("image-diffs")
}

pub(super) fn launch(root: &Path) -> Launch {
    let extension = root.with_file_name("image-diffs-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"versions","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    plain(120, 60, BLUE)
        .save(extension.join("old.png"))
        .unwrap();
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
    readFile: () => readFileSync(join(__dirname, 'old.png')),
    writeFile() {}, createDirectory() {}, delete() {}, rename() {},
  }, { isReadonly: true }),
  commands.registerCommand('versions.compare', path => commands.executeCommand('vscode.diff',
    Uri.parse('versions:/old.png'), Uri.file(path), 'Old and New')));
",
    )
    .unwrap();

    let base = folder(root);
    fs::create_dir(&base).unwrap();
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["config", "core.autocrlf", "false"]);
    let save = |name: &str, picture: RgbaImage| picture.save(base.join(name)).unwrap();
    save("edited.png", plain(120, 80, RED));
    save("staged.png", plain(100, 100, RED));
    save("gone.png", plain(60, 60, RED));
    fs::write(base.join("stored.png"), POINTER).unwrap();
    fs::write(base.join("shape.svg"), drawing("#c82828")).unwrap();
    git(&base, &["add", "--all"]);
    git(&base, &["commit", "-m", "first"]);
    save("edited.png", plain(120, 80, BLUE));
    git(&base, &["add", "--all"]);
    git(&base, &["commit", "-m", "second"]);
    save("staged.png", plain(100, 100, GREEN));
    git(&base, &["add", "--all"]);
    save("edited.png", plain(200, 80, GREEN));
    save("stored.png", plain(90, 90, GREEN));
    save("added.png", plain(70, 70, GREEN));
    fs::remove_file(base.join("gone.png")).unwrap();
    fs::write(base.join("shape.svg"), drawing("#28a03c")).unwrap();
    let mut launch = Launch::from_args([base.into_os_string()]).unwrap();
    launch.extensions = vec![extension];
    launch
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[name] = value;
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let compare = |cx: &mut AsyncApp, name: &str, staged: bool| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let path = base.join(name);
                let change = (app.git.changes.iter())
                    .find(|change| change.path == path && change.staged == staged)
                    .unwrap()
                    .clone();
                app.compare_change(change, false, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    fn pair(app: &Workbench) -> Option<&media::pair::Pair> {
        match app.tabs.get(app.active)? {
            Tab::Images(pair) => Some(pair),
            _ => None,
        }
    }
    fn side<'a>(app: &'a Workbench, side: usize, cx: &'a App) -> Option<&'a Viewer> {
        Some(pair(app)?.sides.read(cx).viewers()[side]?.read(cx))
    }
    fn sizes(app: &Workbench, cx: &App) -> [Option<(u32, u32)>; 2] {
        [0, 1].map(|at| side(app, at, cx)?.size())
    }
    let title = |app: &Workbench| app.tabs.get(app.active).map(|tab| tab.title().to_owned());
    macro_rules! shows {
        ($title:expr, $sizes:expr) => {
            wait_for!(|app: &Workbench, cx: &App| {
                title(app).as_deref() == Some($title) && sizes(app, cx) == $sizes
            });
        };
    }
    // The color in the middle of a side.
    let color = |cx: &mut AsyncApp, name: &str, at: usize| {
        draw(cx, name);
        let middle = view.read_with(cx, |app, cx| {
            let place = side(app, at, cx).unwrap().place().unwrap();
            [place.center().x, place.center().y].map(f32::from)
        });
        let factor = view
            .downgrade()
            .update_in(cx, |_, w, _| w.scale_factor())
            .unwrap();
        let shot = image::open(format!("target/smoke/{name}.png"))
            .unwrap()
            .into_rgb8();
        let [x, y] = middle.map(|v| (v * factor) as u32);
        shot.get_pixel(x, y).0
    };
    let near = |color: [u8; 3], wanted: [u8; 3]| {
        let far = (0..3).any(|i| color[i].abs_diff(wanted[i]) > 6);
        assert!(!far, "{color:?} instead of {wanted:?}");
    };
    let middle = |cx: &mut AsyncApp, at: usize| {
        view.read_with(cx, |app, cx| {
            let room = side(app, at, cx).unwrap().room();
            [room.center().x, room.center().y].map(f32::from)
        })
    };
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 6);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.versions"));

    // A changed file: the version of Git on the left, the file on the right.
    compare(cx, "edited.png", false);
    shows!(
        "edited.png (Working Tree)",
        [Some((120, 80)), Some((200, 80))]
    );
    near(color(cx, "image-diffs-changed", 0), BLUE);
    near(color(cx, "image-diffs-changed", 1), GREEN);

    // Commands are about the side that was used last, at first the right one.
    let used = |app: &Workbench, cx: &App| app.active_viewer(cx).unwrap().read(cx).size();
    let scales = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            [0, 1].map(|at| side(app, at, cx).unwrap().scale())
        })
    };
    assert_eq!(view.read_with(cx, used), Some((200, 80)));
    assert_eq!(scales(cx), [Scale::Fit; 2]);
    run(cx, media::ZOOM_IN);
    let zoomed = scales(cx);
    assert!(zoomed[0] == Scale::Fit && zoomed[1] != Scale::Fit);
    let [x, y] = middle(cx, 0);
    click(cx, x, y, 1, Modifiers::default());
    draw(cx, "");
    draw(cx, "");
    assert_eq!(view.read_with(cx, used), Some((120, 80)));
    // This click took the focus, the next one makes the picture larger.
    assert_eq!(scales(cx), zoomed);
    click(cx, x, y, 1, Modifiers::default());
    draw(cx, "");
    let zoomed = scales(cx);
    assert!(zoomed[0] != Scale::Fit);
    draw(cx, "image-diffs-left");

    // The line between the sides moves, and a double click puts it back.
    let share =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| pair(app).unwrap().sides.read(cx).share());
    let line = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let room = side(app, 1, cx).unwrap().room();
            [f32::from(room.left()) - 1., f32::from(room.center().y)]
        })
    };
    let drag = |cx: &mut AsyncApp, by: f32| {
        let [x, y] = line(cx);
        let position = point(px(x), px(y));
        let to = point(px(x + by), px(y));
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    let button = gpui::MouseButton::Left;
                    let down = gpui::MouseDownEvent {
                        button,
                        position,
                        click_count: 1,
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::MouseDown(down), cx);
                    w.draw(cx).clear(cx);
                    let moved = MouseMoveEvent {
                        position: to,
                        pressed_button: Some(button),
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::MouseMove(moved), cx);
                    let up = gpui::MouseUpEvent {
                        button,
                        position: to,
                        click_count: 1,
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::MouseUp(up), cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    drag(cx, 90.);
    assert!(share(cx) > 0.55, "{}", share(cx));
    drag(cx, 5000.);
    let width = view.read_with(cx, |app, cx| {
        f32::from(side(app, 1, cx).unwrap().room().size.width)
    });
    assert!((width - 220.).abs() < 3., "{width}");
    let [x, y] = line(cx);
    click(cx, x, y, 2, Modifiers::default());
    draw(cx, "");
    assert_eq!(share(cx), 0.5);

    // The file is followed. The same comparison stays in its tab and place.
    plain(140, 90, RED).save(base.join("edited.png")).unwrap();
    shows!(
        "edited.png (Working Tree)",
        [Some((120, 80)), Some((140, 90))]
    );
    assert_eq!(scales(cx), zoomed);
    let count = view.read_with(cx, |app, _| app.tabs.len());
    compare(cx, "edited.png", false);
    draw(cx, "");
    assert_eq!(view.read_with(cx, |app, _| app.tabs.len()), count);
    assert_eq!(scales(cx), zoomed);

    // Staged, added, deleted, and stored elsewhere.
    compare(cx, "staged.png", true);
    shows!("staged.png (Index)", [Some((100, 100)); 2]);
    near(color(cx, "image-diffs-staged", 0), RED);
    near(color(cx, "image-diffs-staged", 1), GREEN);
    compare(cx, "added.png", false);
    shows!("added.png (Working Tree)", [None, Some((70, 70))]);
    near(color(cx, "image-diffs-added", 1), GREEN);
    compare(cx, "gone.png", false);
    shows!("gone.png (Working Tree)", [Some((60, 60)), None]);
    near(color(cx, "image-diffs-gone", 0), RED);
    view.read_with(cx, |app, cx| assert_eq!(used(app, cx), Some((60, 60))));
    compare(cx, "stored.png", false);
    shows!("stored.png (Working Tree)", [None, Some((90, 90))]);
    draw(cx, "image-diffs-stored");
    view.read_with(cx, |app, cx| {
        assert_eq!(side(app, 0, cx).unwrap().trouble(), Some(Trouble::Stored));
    });
    let viewer = view.read_with(cx, |app, cx| {
        let sides = pair(app).unwrap().sides.read(cx);
        sides.viewers()[0].unwrap().clone()
    });
    viewer.update(cx, |_, cx| cx.emit(media::viewer::Event::OpenAsText));
    wait_for!(
        |app: &Workbench, _: &App| matches!(app.tabs.get(app.active), Some(Tab::Virtual(doc))
        if &*doc.text == POINTER && !doc.writable)
    );

    // Drawings are pictures here too, unless a setting wants their text.
    compare(cx, "shape.svg", false);
    shows!("shape.svg (Working Tree)", [Some((80, 80)); 2]);
    // A drawing has a size before it is drawn.
    wait_for!(|app: &Workbench, cx: &App| {
        side(app, 1, cx).is_some_and(|side| side.shown().is_some())
    });
    near(color(cx, "image-diffs-drawing", 1), GREEN);
    run(cx, "close");
    set(
        cx,
        "workbench.diffEditorAssociations",
        json!({"*.svg": "default"}),
    );
    compare(cx, "shape.svg", false);
    wait_for!(|app: &Workbench, _: &App| app.diff_uri().is_some());
    draw(cx, "image-diffs-text");

    // Two files, and versions from the history of one.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.compare_files(base.join("staged.png"), base.join("added.png"), w, cx);
        })
        .unwrap();
    shows!("staged.png ↔ added.png", [Some((100, 100)), Some((70, 70))]);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&base.join("edited.png"), None, w, cx);
        })
        .unwrap();
    run(cx, "timeline.focus");
    wait_for!(|app: &Workbench, _: &App| !app.timeline.loading() && app.timeline.rows.len() == 2);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_timeline_item(app.timeline.version, 0, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, cx: &App| {
        pair(app).is_some_and(|pair| pair.title.starts_with("edited.png ("))
            && sizes(app, cx) == [Some((120, 80)); 2]
    });
    near(color(cx, "image-diffs-commit", 0), RED);
    near(color(cx, "image-diffs-commit", 1), BLUE);
    view.update(cx, |app, cx| {
        app.timeline.selection.select(0, false, false);
        app.timeline.selection.select(1, false, true);
        assert!(app.timeline.comparable());
        cx.notify();
    });
    run(cx, timeline::COMPARE);
    shows!(
        "edited.png (first) ↔ edited.png (second)",
        [Some((120, 80)); 2]
    );
    near(color(cx, "image-diffs-versions", 0), RED);
    near(color(cx, "image-diffs-versions", 1), BLUE);

    // They come back after a restart, also if nobody has looked at them since
    // the one before. What only an extension knows does not.
    let titles = |app: &Workbench| {
        let titles = app.tabs.iter().filter_map(|tab| match tab {
            Tab::Images(pair) => Some(pair.title.clone()),
            Tab::Diff(diff, _) if diff.kept_pictures().is_some() => Some(diff.title.clone()),
            _ => None,
        });
        titles.collect::<Vec<_>>()
    };
    let before = view.read_with(cx, |app, _| titles(app));
    assert!(before.len() > 2, "{before:?}");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.restart_editors(w, cx);
            app.restart_editors(w, cx);
        })
        .unwrap();
    shows!(
        "edited.png (first) ↔ edited.png (second)",
        [Some((120, 80)); 2]
    );
    near(color(cx, "image-diffs-restart", 0), RED);
    near(color(cx, "image-diffs-restart", 1), BLUE);
    let mut after = view.read_with(cx, |app, _| titles(app));
    after.sort();
    let mut before = before;
    before.sort();
    assert_eq!(after, before);

    // An extension compares its own version with a file.
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command","id":"versions.compare","args":[base.join("added.png")]}));
    });
    shows!("Old and New", [Some((120, 60)), Some((70, 70))]);
    near(color(cx, "image-diffs-extension", 0), BLUE);
    near(color(cx, "image-diffs-extension", 1), GREEN);
    println!(
        "Verified pictures side by side: changes in Git, commits, two files and versions of an extension, the side for commands, the line between them, a restart, and the setting for texts."
    );
}
