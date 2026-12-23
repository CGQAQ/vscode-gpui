//! Exercise the native Git rows and index buttons in the disposable smoke project.
use super::*;
use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, point};
use std::process::{Command, Stdio};

const HEAD: &str = r#"# Local development
[server]
host = "localhost"
port = 3000

[logging]
level = "info"

[cache]
enabled = true
max_entries = 256
"#;

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut gpui::AsyncApp,
) {
    // Refuse to initialize an existing repository, a link or a real workspace.
    let temp = workspace::canonicalize(std::env::temp_dir()).unwrap();
    let sandbox = root.parent().unwrap();
    assert_eq!(workspace::canonicalize(root).unwrap(), root);
    assert_eq!(sandbox.parent(), Some(temp.as_path()));
    assert!(
        sandbox
            .file_name()
            .unwrap()
            .as_encoded_bytes()
            .starts_with(b".tmp")
    );
    assert_eq!(root.file_name().unwrap(), "hello-world");
    assert_eq!(
        root.join(".git").symlink_metadata().unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    view.read_with(cx, |app, _| {
        assert_eq!(app.workspace.root, root);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.active_path(), Some(root.join("src/main.rs").as_path()));
    });
    let git = |args: &[&str]| {
        let mut command = Command::new(if cfg!(windows) {
            "git.exe"
        } else {
            "/usr/bin/git"
        });
        command.env_clear();
        #[cfg(windows)]
        for name in ["PATH", "SystemRoot", "ComSpec"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        #[cfg(not(windows))]
        command.env("PATH", "/usr/bin:/bin");
        let output = command
            .current_dir(root)
            .stdin(Stdio::null())
            .env("HOME", sandbox)
            .env("TMPDIR", sandbox)
            .env("GIT_CEILING_DIRECTORIES", sandbox)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ALLOW_PROTOCOL", "")
            .args([
                "--no-pager",
                "--literal-pathspecs",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "commit.gpgSign=false",
                "-c",
                "user.name=Smoke",
                "-c",
                "user.email=smoke@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    };
    git(&["init", "--template=", "-b", "main"]);
    // Hide unrelated untracked fixtures only for this exercise. The temporary
    // exclude file is dropped before the workspace search and Quick Open tests.
    let info = root.join(".git/info");
    fs::create_dir_all(&info).unwrap();
    let mut exclude = tempfile::Builder::new()
        .prefix("exclude")
        .rand_bytes(0)
        .tempfile_in(info)
        .unwrap();
    exclude.write_all(b"/*\n!/server.toml\n").unwrap();
    let file = root.join("server.toml");
    let indexed = HEAD.replace("3000", "8080");
    let working = indexed
        .replace("\"info\"", "\"debug\"\ncolor = true")
        .replace("256", "1024");
    fs::File::create_new(&file)
        .unwrap()
        .write_all(HEAD.as_bytes())
        .unwrap();
    git(&["add", "--", "server.toml"]);
    git(&["commit", "-m", "Initial server settings"]);
    git(&["branch", "feature/sample"]);
    fs::write(&file, &indexed).unwrap();
    git(&["add", "--", "server.toml"]);
    fs::write(&file, &working).unwrap();
    let stamp = document::Stamp::read(&file).unwrap();
    let verify = |expected: &str| {
        assert_eq!(
            git(&["cat-file", "blob", ":server.toml"]),
            expected.as_bytes()
        );
        assert_eq!(fs::read(&file).unwrap(), working.as_bytes());
        assert_eq!(document::Stamp::read(&file), Some(stamp));
    };

    let key = |cx: &mut gpui::AsyncApp, key: &'static str| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(keystroke(key, cx), cx)
            })
            .unwrap();
    };
    let click = |cx: &mut gpui::AsyncApp, x, y| {
        let position = point(px(x), px(y));
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
            })
            .unwrap();
    };
    // Its button shows in the row that is selected.
    let click_row = |cx: &mut gpui::AsyncApp, row: usize, on_button: bool| {
        let (left, right, top) = view.read_with(cx, |a, _| {
            let area = a.changes.scroll.0.borrow().base_handle.bounds();
            (area.left(), area.right(), area.top())
        });
        let x = if on_button {
            right - px(38.)
        } else {
            left + px(60.)
        };
        click(cx, x.into(), f32::from(top) + row as f32 * 22. + 11.);
    };
    macro_rules! wait {
        ($condition:expr) => {{
            for _ in 0..100 {
                if view.read_with(cx, |a, _| ($condition)(a)) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(20))
                    .await;
            }
            view.read_with(cx, |a, _| {
                assert!(
                    ($condition)(a),
                    "{}: {:?}, active {:?}, output {:?}",
                    stringify!($condition),
                    a.git,
                    a.tabs.get(a.active).map(Tab::title),
                    a.output
                )
            });
        }};
    }
    let rows = |a: &Workbench, staged: &[bool]| {
        a.sidebar == Sidebar::Git
            && a.git_update.is_none()
            && a.git.changes.len() == staged.len()
            && a.git
                .changes
                .iter()
                .zip(staged)
                .all(|(c, &flag)| c.path == file && c.status == "M" && c.staged == flag)
    };
    let comparison = |a: &Workbench, label: &str| {
        matches!(a.tabs.get(a.active), Some(Tab::Diff(editor, _))
            if editor.title.contains("server.toml") && editor.title.contains(label))
    };
    key(cx, "ctrl-shift-g");
    wait!(|a: &Workbench| rows(a, &[true, false]));
    // The disk has a staged port change and two unstaged changes. The
    // editor must compare with the index, not with HEAD or the disk file.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&file, Some(Pos::default()), w, cx))
        })
        .unwrap();
    handle.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    wait!(|a: &Workbench| a.gutters.git_changes(&file, &[6, 11]));
    key(cx, "cmd-w");
    wait!(|a: &Workbench| a.tabs.len() == 2 && a.active == 1);
    click_row(cx, 1, false);
    wait!(|a: &Workbench| comparison(a, "Index"));
    click_row(cx, 3, false);
    wait!(|a: &Workbench| a.tabs.len() == 4 && comparison(a, "Working Tree"));
    handle
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.render_to_image()
                .unwrap()
                .save("target/smoke/source-control.png")
                .unwrap();
        })
        .unwrap();
    verify(&indexed);

    click_row(cx, 1, false);
    click_row(cx, 1, true); // Unstage from the first staged row.
    wait!(|a: &Workbench| rows(a, &[false]));
    verify(HEAD);
    click_row(cx, 1, false); // The first working row now occupies the same position.
    click_row(cx, 1, true);
    wait!(|a: &Workbench| rows(a, &[true]));
    verify(&working);
    assert_eq!(
        git(&["cat-file", "blob", "HEAD:server.toml"]),
        HEAD.as_bytes()
    );

    key(cx, "cmd-w");
    wait!(|a: &Workbench| a.tabs.len() == 3 && comparison(a, "Index"));
    key(cx, "cmd-w");
    wait!(|a: &Workbench| a.tabs.len() == 2 && a.active == 1);
    key(cx, "cmd-shift-e");
    key(cx, "cmd-1");
    handle
        .update(cx, |_, w, cx| {
            let a = view.read(cx);
            assert_eq!(a.active_path(), Some(root.join("src/main.rs").as_path()));
            assert!(
                a.tabs[1]
                    .doc()
                    .unwrap()
                    .editor
                    .focus_handle(cx)
                    .is_focused(w)
            );
        })
        .unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("git.checkout"), w, cx))
        .unwrap();
    wait!(
        |a: &Workbench| a.choices.iter().any(|c| c.title == "feature/sample")
            && a.choices
                .iter()
                .any(|c| c.title == "main" && c.detail.starts_with('✓'))
    );
    handle
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.render_to_image()
                .unwrap()
                .save("target/smoke/git-branches.png")
                .unwrap();
        })
        .unwrap();
    key(cx, "escape");
    wait!(|a: &Workbench| a.picker.is_none());
    verify(&working);
    println!(
        "Verified Git index markers, comparisons, stage, unstage and local branch selection without changing the working file."
    );
}
