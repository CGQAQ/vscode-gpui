//! The card of a commit in the graph and in the Timeline, with what an
//! extension adds: a picture of the author, links and commands.
use super::*;
use crate::workbench::view::CommitCard;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use gpui::{AnyWindowHandle, AsyncApp, MouseMoveEvent, Pixels, PlatformInput, Point, point};
use source_control::git_fixture::{put, run};

const MESSAGE: &str = "Fix #1 for Vec<T>\n\nThe list was *too long*.\nSee <https://example.invalid/why>.\n\n```\nlet one = <T>();\n```\n\nCo-authored-by: Bo <bo@example.invalid>";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("cards");
    fs::create_dir(&base).unwrap();
    let git = |args: &[&str]| run(&base, args);
    git(&["init", "--template=", "-b", "main"]);
    for (key, value) in [("core.autocrlf", "false"), ("commit.gpgsign", "false")] {
        git(&["config", key, value]);
    }
    put(&base, "a.txt", "one\ntwo\n");
    git(&["add", "--all"]);
    git(&["commit", "-m", "Start"]);
    git(&["tag", "v1"]);
    put(&base, "a.txt", "one\nthree\nfour\n");
    put(&base, "b.txt", "one\n");
    git(&["add", "--all"]);
    git(&["commit", "-m", MESSAGE]);
    git(&["branch", "topic"]);
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/git-api-fixture"),
        ],
    }
}

/// The card that is on screen.
fn card<'a>(app: &Workbench, cx: &'a App) -> Option<&'a CommitCard> {
    let card = app.git_api.cards.shown.as_ref()?;
    Some(card.upgrade()?.read(cx))
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let base = workspace::canonicalize(root.with_file_name("cards")).unwrap();
    let id = |name: &str| run(&base, &["rev-parse", name]);
    let (first, second) = (id("v1"), id("main"));
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let mut count = 0;
    // Run this in the extension, and say what comes out.
    macro_rules! js {
        ($source:expr, $args:expr) => {{
            count += 1;
            let file = root.with_file_name(format!("answer-{count}.json"));
            let args = json!([$source, $args, file]);
            view.read_with(cx, |app, _| {
                app.send(json!({"type": "command", "id": "fixture.git.run", "args": args}));
            });
            let mut left = 400;
            while !file.is_file() {
                left -= 1;
                assert!(left > 0, "The extension does not answer: {}", $source);
                draw(cx, "");
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            let value: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            assert!(value.get("failed").is_none(), "{value}");
            value
        }};
    }
    let command = |cx: &mut AsyncApp, id: &'static str| {
        handle
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[name] = value;
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let point_at = |cx: &mut AsyncApp, position: Point<Pixels>| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let moved = MouseMoveEvent {
                    position,
                    ..Default::default()
                };
                w.dispatch_event(PlatformInput::MouseMove(moved), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let place_of = |cx: &mut AsyncApp, row: usize| {
        view.read_with(cx, |app, _| {
            let scroll = app.graph.scroll.0.borrow();
            let area = scroll.base_handle.bounds();
            let top = area.top() + scroll.base_handle.offset().y;
            point(area.left() + px(90.), top + px(row as f32 * 22. + 11.))
        })
    };
    // Rest on a row until its card is there.
    macro_rules! rest {
        ($list:ident, $row:expr) => {{
            point_at(cx, point(px(2.), px(2.)));
            wait_for!(|app: &Workbench, cx: &App| card(app, cx).is_none());
            let place = view.read_with(cx, |app, _| {
                let scroll = app.$list.scroll.0.borrow();
                let area = scroll.base_handle.bounds();
                let top = area.top() + scroll.base_handle.offset().y;
                point(area.left() + px(90.), top + px($row as f32 * 22. + 11.))
            });
            point_at(cx, place);
            wait_for!(|app: &Workbench, cx: &App| card(app, cx).is_some());
        }};
    }
    // The middle of a command in the card: open, copy, a line, and those of the
    // extension.
    let command_at = |cx: &mut AsyncApp, ix: usize| {
        let place = view.read_with(cx, |app, cx| card(app, cx).unwrap().places.borrow()[ix]);
        let place = place.center();
        point_at(cx, place);
        (f32::from(place.x), f32::from(place.y))
    };

    // Without an extension the card has what Git knows.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.git-api"));
    set(cx, "workbench.hover.delay", json!(1));
    view.update(cx, |app, _| app.graph.memory.height = Some(300.));
    key(cx, "ctrl-shift-g");
    wait_for!(|app: &Workbench, _: &App| app.graph.nodes.len() == 2);
    rest!(graph, 0);
    wait_for!(|app: &Workbench, cx: &App| card(app, cx).unwrap().facts.counts.is_some());
    draw(cx, "git-card");
    view.read_with(cx, |app, cx| {
        let card = card(app, cx).unwrap();
        assert_eq!(card.facts.counts, Some([2, 3, 1]));
        assert_eq!(card.facts.email, "test@example.invalid");
        assert!(card.shown.starts_with("Fix #1 for Vec&lt;T>\n\n&nbsp;\n\n"));
        assert!(card.extra.is_none() && card.face.is_none());
    });
    let (x, y) = command_at(cx, 1);
    click(cx, x, y);
    draw(cx, "");
    let copied = cx.update(|cx| crate::workbench::clipboard::get(cx)?.text());
    assert_eq!(copied.as_deref(), Some(&*second));

    // An extension knows the author, and what the numbers mean.
    let mut face = std::io::Cursor::new(vec![]);
    let color = image::Rgba([200, 60, 160, 255]);
    image::RgbaImage::from_pixel(40, 40, color)
        .write_to(&mut face, image::ImageFormat::Png)
        .unwrap();
    let face = format!("data:image/png;base64,{}", BASE64.encode(face.into_inner()));
    js!(
        "async ({ api, uri, vscode, kept, args: [root, face] }) => {
            await api.openRepository(uri(root));
            kept.calls = [];
            vscode.commands.registerCommand('fixture.open', (...args) => { kept.calls.push(['open', ...args]); });
            api.registerSourceControlHistoryItemDetailsProvider({
                async provideAvatar(repository, { commits }) {
                    kept.calls.push(['faces', ...commits.map(({ authorEmail }) => authorEmail)]);
                    return new Map(commits.map(({ hash }) => [hash, face]));
                },
                provideHoverCommands: () => [{ title: '$(globe) Open on the Web', command: 'fixture.open', arguments: ['page'] }],
                provideMessageLinks: async (repository, message) => message.replace('#1', '[#1](https://example.invalid/1)'),
            });
        }",
        json!([base, face])
    );
    wait_for!(|app: &Workbench, _: &App| app.git_api.offer.details);
    rest!(graph, 0);
    wait_for!(|app: &Workbench, cx: &App| card(app, cx).unwrap().face.is_some());
    draw(cx, "git-card-extension");
    view.read_with(cx, |app, cx| {
        let card = card(app, cx).unwrap();
        let start = "Fix [#1](https://example.invalid/1) for Vec&lt;T>";
        assert!(card.shown.starts_with(start), "{}", card.shown);
        let extra = card.extra.as_ref().unwrap();
        assert_eq!(extra.commands[0].text, "Open on the Web");
    });
    let (x, y) = command_at(cx, 3);
    click(cx, x, y);

    // The pictures of all authors came with one question.
    rest!(graph, 1);
    // The next card needs no pause. It stays while the pointer is in it.
    let place = place_of(cx, 0);
    point_at(cx, place);
    wait_for!(
        |app: &Workbench, cx: &App| card(app, cx).is_some_and(|card| card.facts.message == MESSAGE)
    );
    let place = place_of(cx, 1);
    point_at(cx, place);
    wait_for!(
        |app: &Workbench, cx: &App| card(app, cx).is_some_and(|card| card.facts.message == "Start")
    );
    command_at(cx, 0);
    cx.background_executor()
        .timer(Duration::from_millis(700))
        .await;
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        let card = card(app, cx).unwrap();
        assert!(card.face.is_some() && card.facts.message == "Start");
    });
    wait_for!(|app: &Workbench, cx: &App| card(app, cx).unwrap().extra.is_some());
    draw(cx, "git-card-first");
    let calls = js!(
        "async ({ kept }) => {
            for (let left = 200; left > 0 && kept.calls.length < 2; left--) await new Promise(go => setTimeout(go, 40));
            return kept.calls;
        }",
        ()
    );
    let mail = "test@example.invalid";
    let expected = json!([["faces", mail, mail], ["open", "page", second]]);
    assert_eq!(calls, expected);

    // The card opens its commit.
    let (x, y) = command_at(cx, 0);
    click(cx, x, y);
    wait_for!(|app: &Workbench, _: &App| app.active_multi_diff().is_some());

    // The Timeline has the same card.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&base.join("a.txt"), None, w, cx)
        })
        .unwrap();
    draw(cx, "");
    command(cx, "timeline.focus");
    wait_for!(|app: &Workbench, _: &App| {
        let rows = app.timeline.rows.iter();
        rows.filter(|row| matches!(row, timeline::Row::Commit(_)))
            .count()
            == 2
    });
    let row = view.read_with(cx, |app, _| {
        let mut rows = app.timeline.rows.iter();
        rows.position(|row| matches!(row, timeline::Row::Commit(commit) if commit.hash == first))
    });
    rest!(timeline, row.unwrap());
    wait_for!(|app: &Workbench, cx: &App| {
        let card = card(app, cx).unwrap();
        card.facts.counts == Some([1, 2, 0]) && card.face.is_some()
    });
    draw(cx, "git-card-timeline");

    // So has the line with the cursor, in the status bar.
    wait_for!(|app: &Workbench, _: &App| app.blame.committed() && app.blame.bounds.is_some());
    point_at(cx, point(px(2.), px(2.)));
    wait_for!(|app: &Workbench, cx: &App| card(app, cx).is_none());
    let place = view.read_with(cx, |app, _| app.blame.bounds.unwrap().center());
    point_at(cx, place);
    wait_for!(|app: &Workbench, cx: &App| card(app, cx).is_some_and(|card| card.face.is_some()));
    draw(cx, "git-card-line");

    println!(
        "Verified the card of a commit in the graph, the Timeline and the status bar, and the picture, links and commands of an extension."
    );
}
