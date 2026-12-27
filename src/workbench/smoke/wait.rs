//! Real launcher and GUI processes. Keep stdin open until the CLI has received
//! its result and confirmed the workbench process is still alive.
use super::*;
use crate::cli::wait::{Client, Reply};
use anyhow::{Result, ensure};
use std::{ffi::OsString, io::Read};

pub(crate) fn client() -> Result<()> {
    let merge = std::env::var_os("CODE_GPUI_MERGE_CLI_PROBE").is_some();
    let cases: &[&str] = if merge {
        &[
            "merge",
            "merge-save",
            "merge-abort",
            "merge-close",
            "merge-stale",
            "merge-binary",
        ]
    } else {
        &["files", "diff", "folder", "failed"]
    };
    for &case in cases {
        let profile = tempfile::tempdir()?;
        let args = ["--smoke-test".into(), case.into()];
        let mut connection = Client::fixture(&args, profile.path())?;
        let result = connection.receive();
        ensure!(
            connection.child.try_wait()?.is_none(),
            "GUI exited before the {case} wait was released"
        );
        drop(connection.child.stdin.take());
        ensure!(
            connection.child.wait()?.success(),
            "GUI {case} assertions failed"
        );
        if matches!(case, "failed" | "merge-binary") {
            ensure!(result.unwrap_err().to_string().contains("could not open"));
        } else if matches!(case, "merge-close" | "merge-abort" | "merge-stale") {
            ensure!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("merge did not complete")
            );
        } else {
            result?;
        }
    }
    if merge {
        println!(
            "Verified --merge draft review, completion, saving at close, cancellation, stale disk protection and binary refusal with --wait."
        );
        return Ok(());
    }
    println!(
        "Verified --wait file, linked split, goto, diff, window close and failure using private launcher pipes."
    );
    Ok(())
}

/// What a merge asks when it closes. The first time the answer is Cancel.
pub(super) fn answer(n: usize, text: &str, detail: &str, buttons: &[gpui::PromptButton]) -> usize {
    let (button, answer) = match text {
        "Do you want to close the merge editor for merge result.txt?" => {
            assert_eq!(detail, "The file contains unhandled conflicts.");
            ("Close with Conflicts", usize::from(n < 2))
        }
        "Do you want to save the changes you made to merge result.txt?" => ("Save", 0),
        _ => panic!("Unexpected question: {text}"),
    };
    assert_eq!(buttons[0], gpui::PromptButton::new(button));
    answer
}

pub(crate) fn window(args: &[OsString], reply: Reply, cx: &mut App) {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(35));
        eprintln!("--wait smoke timed out");
        std::process::exit(1);
    });
    let case = args[0].to_str().unwrap().to_owned();
    let project = tempfile::tempdir().unwrap();
    let root = workspace::canonicalize(project.path()).unwrap();
    cx.set_global(recent::SmokeProfile(root.join("recent")));
    let left = root.join("first file.txt");
    let right = root.join("second λ.txt");
    fs::write(&left, "first\n").unwrap();
    fs::write(&right, "last\n").unwrap();
    let base = root.join("base.txt");
    let output = root.join("merge result.txt");
    let existing = "\u{feff}previous\r\n";
    let mut flags = vec![OsString::from("--disable-extensions")];
    match case.as_str() {
        "files" => flags.extend([
            "-w".into(),
            "--goto".into(),
            left.clone().into_os_string(),
            format!("{}:1:3", right.display()).into(),
        ]),
        "diff" | "failed" => {
            if case == "failed" {
                fs::write(&right, b"\x00").unwrap();
            }
            flags.extend([
                "--diff".into(),
                left.clone().into_os_string(),
                right.clone().into_os_string(),
                "--wait".into(),
            ]);
        }
        case if case.starts_with("merge") => {
            modal::install(cx);
            fs::write(
                &base,
                if case == "merge-binary" {
                    "\0"
                } else {
                    "base\n"
                },
            )
            .unwrap();
            fs::write(&output, existing).unwrap();
            flags.extend([
                "-m".into(),
                left.clone().into_os_string(),
                right.clone().into_os_string(),
                base.clone().into_os_string(),
                output.clone().into_os_string(),
                "-w".into(),
            ]);
        }
        "folder" => flags.extend(["--wait".into(), root.clone().into_os_string()]),
        _ => panic!("Unexpected fixture"),
    }
    let (launch, wait) = Launch::parse(flags).unwrap();
    assert!(wait && launch.disable_extensions);
    let marker = launch.project.profile().unwrap().with_extension("trust");
    fs::create_dir_all(marker.parent().unwrap()).unwrap();
    fs::write(marker, b"restricted-v1\n").unwrap();
    let opened = gpui_kit::open_window(
        WindowOptions {
            show: cfg!(windows),
            focus: false,
            ..Default::default()
        },
        cx,
        move |w, cx| cx.new(|cx| Workbench::new_with_wait(launch, Some(reply), w, cx)),
    );
    cx.spawn(async move |cx| {
        let run = async {
            let (handle, view) = opened.await.unwrap();
            let key = |cx: &mut gpui::AsyncApp, k| {
                handle
                    .update(cx, |_, w, cx| {
                        w.draw(cx).clear(cx);
                        w.dispatch_keystroke(keystroke(k, cx), cx);
                    })
                    .unwrap();
            };
            let focus = |path: &Path, cx: &mut gpui::AsyncApp| {
                view.downgrade()
                    .update_in(cx, |app, w, cx| {
                        app.activate(app.index(path).unwrap(), w, cx)
                    })
                    .unwrap();
            };
            view.read_with(cx, |app, _| {
                assert!(!app.trust.trusted && app.host.is_none())
            });
            match case.as_str() {
                "files" => {
                    view.read_with(cx, |app, cx| {
                        assert!(app.cli_wait.is_some());
                        assert_eq!(
                            app.tabs[app.active]
                                .editor()
                                .unwrap()
                                .read(cx)
                                .selected_range(),
                            2..2
                        );
                    });
                    // The unrelated untitled editor must remain open.
                    key(cx, "cmd-n");
                    focus(&left, cx);
                    key(cx, "cmd-w");
                    focus(&right, cx);
                    key(cx, "cmd-\\");
                    view.read_with(cx, |app, _| {
                        assert!(app.cli_wait.is_some() && app.sibling_view(app.active).is_some())
                    });
                    key(cx, "cmd-w");
                    view.read_with(cx, |app, _| {
                        assert!(app.cli_wait.is_some() && app.index(&right).is_some())
                    });
                    focus(&right, cx);
                    key(cx, "cmd-w");
                    view.read_with(cx, |app, _| {
                        assert_eq!(app.tabs.len(), 1);
                        assert!(app.tabs[0].path().is_none());
                    });
                }
                "diff" => {
                    wait_until!(view, cx, |app: &Workbench, _: &App| app
                        .diff_uri()
                        .is_some());
                    key(cx, "cmd-n");
                    view.downgrade()
                        .update_in(cx, |app, w, cx| {
                            assert!(app.cli_wait.is_some());
                            let index = app
                                .tabs
                                .iter()
                                .position(|tab| matches!(tab, Tab::Diff(..)))
                                .unwrap();
                            app.activate(index, w, cx);
                        })
                        .unwrap();
                    key(cx, "cmd-w");
                    view.read_with(cx, |app, _| assert_eq!(app.tabs.len(), 1));
                }
                "folder" => {
                    key(cx, "cmd-n");
                    key(cx, "cmd-w");
                    view.downgrade()
                        .update_in(cx, |app, w, cx| {
                            assert!(app.cli_wait.is_some() && app.tabs.is_empty());
                            assert!(app.should_close(w, cx));
                        })
                        .unwrap();
                }
                "merge" | "merge-save" | "merge-abort" | "merge-close" | "merge-stale" => {
                    use source_control::merge;
                    wait_until!(view, cx, |app: &Workbench, _: &App| app
                        .active_merge()
                        .is_some());
                    let command = |cx: &mut gpui::AsyncApp, id| {
                        view.downgrade()
                            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
                            .unwrap();
                    };
                    for action in [
                        merge::OPEN,
                        merge::DELETE,
                        merge::KEEP,
                        merge::CURRENT_MODE,
                        merge::INCOMING_MODE,
                    ] {
                        view.read_with(cx, |app, _| assert!(!app.merge_available(action)));
                        command(cx, action);
                        view.read_with(cx, |app, _| {
                            assert!(app.active_merge().is_some_and(|m| m.is_local()));
                            assert!(app.git_update.is_none());
                        });
                    }
                    // The conflict is still open, so this asks and is canceled.
                    key(cx, "cmd-s");
                    wait_until!(view, cx, |app: &Workbench, _: &App| app
                        .git_update
                        .is_none());
                    view.read_with(cx, |app, _| assert!(app.cli_wait.is_some()));
                    assert_eq!(fs::read_to_string(&output).unwrap(), existing);
                    if case == "merge-close" {
                        // The first question is canceled.
                        key(cx, "cmd-w");
                        wait_until!(view, cx, |_: &Workbench, cx: &App| modal::prompt_count(cx)
                            == 2);
                        view.read_with(cx, |app, _| {
                            assert!(app.cli_wait.is_some() && app.active_merge().is_some())
                        });
                        key(cx, "cmd-w");
                    } else if case == "merge-save" {
                        key(cx, "f7");
                        command(cx, merge::INCOMING);
                        key(cx, "cmd-w");
                    } else {
                        key(cx, "f7");
                        command(cx, merge::INCOMING);
                        view.read_with(cx, |app, _| {
                            assert_eq!(app.tabs[app.active].doc().unwrap().text.as_ref(), "last\n");
                        });
                        if case == "merge-stale" {
                            fs::write(&output, "external edit").unwrap();
                        }
                        for first in [true, false] {
                            if case == "merge-abort" {
                                command(cx, merge::ABORT);
                            } else {
                                key(cx, "cmd-s");
                            }
                            wait_until!(view, cx, |app: &Workbench, _: &App| app
                                .git_update
                                .is_none());
                            if first {
                                view.read_with(cx, |app, _| {
                                    assert!(app.cli_wait.is_some() && app.active_merge().is_some())
                                });
                            }
                        }
                        if case == "merge-stale" {
                            view.read_with(cx, |app, _| {
                                assert!(app.cli_wait.is_some() && app.active_merge().is_some())
                            });
                            command(cx, merge::ABORT);
                        }
                    }
                    wait_until!(view, cx, |app: &Workbench, _: &App| app.cli_wait.is_none()
                        && app.active_merge().is_none());
                    let expected = match case.as_str() {
                        "merge" | "merge-save" => "\u{feff}last\r\n",
                        "merge-stale" => "external edit",
                        _ => existing,
                    };
                    assert_eq!(fs::read_to_string(&output).unwrap(), expected);
                    assert_eq!(fs::read_to_string(&base).unwrap(), "base\n");
                }
                "failed" | "merge-binary" => {
                    wait_until!(view, cx, |app: &Workbench, _: &App| app.cli_wait.is_none()
                        && app.tabs.is_empty())
                }
                _ => unreachable!(),
            }
            view.read_with(cx, |app, _| {
                assert!(app.cli_wait.is_none());
                if case != "folder" {
                    app.finish_session(true).unwrap();
                }
            });
            assert_eq!(fs::read_to_string(&left).unwrap(), "first\n");
            if case != "failed" {
                assert_eq!(fs::read_to_string(&right).unwrap(), "last\n");
            }
            // The calling process has observed the completion while the UI
            // still exists. Its acknowledgement is EOF on the private input.
            assert_eq!(std::io::stdin().read(&mut [0u8; 1]).unwrap(), 0);
        };
        if std::panic::AssertUnwindSafe(run)
            .catch_unwind()
            .await
            .is_err()
        {
            drop(project);
            std::process::exit(1);
        }
        drop(project);
        cx.update(crate::windows::end);
    })
    .detach();
}
