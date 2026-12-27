//! Opt-in check using the unmodified VSIX in a disposable project. Observe
//! rendered UI only. No sign-in, workspace trust action or chat submission.
use super::*;

// The native browser serializes the probe result as a JSON object.
const CHECK: &str = r#"(() => {
    const login = /sign in|log in|connect your account/i.test(document.body.innerText)
        && document.querySelectorAll('button').length > 1;
    const composer = document.querySelector('textarea,[contenteditable=true]');
    const ready = window.innerWidth >= 240 && window.innerHeight >= 80
        && window.CLAUDE_PANEL_STARTED && window.IS_SIDEBAR
        && document.querySelector('#root > *')
        && !document.querySelector('#claude-error')?.textContent
        && !document.querySelector('#claude-load-failure > *')
        && (login || composer);
    return { ready: !!ready, login, width: window.innerWidth, height: window.innerHeight };
})()"#;

pub(super) fn run(project: tempfile::TempDir, root: PathBuf, vsix: PathBuf, cx: &mut App) {
    let launch = Launch {
        disable_extensions: false,
        project: crate::workspace::Project::single(root.clone()),
        files: vec![],
        extensions: vec![vsix],
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1260.), px(820.)),
            cx,
        ))),
        // GPUI places the native view when presenting a frame. A hidden
        // window leaves WebKit at its initial 200 × 200 size.
        show: true,
        focus: false,
        ..Default::default()
    };
    let opened = gpui_kit::open_window(options, cx, |w, cx| {
        cx.new(|cx| Workbench::new(launch, w, cx))
    });
    cx.spawn(async move |cx| {
        let (handle, view) = opened.await?;
        let mut opened = false;
        let mut stable_frames = 0;
        for _ in 0..180 {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            if !opened
                && view.read_with(cx, |a, _| {
                    a.secondary
                        .views
                        .iter()
                        .any(|v| v.view_id == "claudeVSCodeSidebarSecondary")
                })
            {
                opened = true;
                view.downgrade()
                    .update_in(cx, |a, w, cx| a.set_secondary(true, w, cx))?;
            }
            handle.update(cx, |_, w, _| w.refresh())?;
            let (tx, rx) = async_channel::bounded(1);
            let found = view.read_with(cx, |app, _| {
                let Some(pane) = app.secondary_pane() else {
                    return false;
                };
                pane.panel
                    .probe(CHECK, move |result| {
                        let _ = tx.try_send(result);
                    })
                    .unwrap();
                true
            });
            if !found {
                stable_frames = 0;
                continue;
            }
            let status: serde_json::Value = serde_json::from_str(&rx.recv().await?)?;
            if status["ready"] == true {
                stable_frames += 1;
                if stable_frames >= 10 {
                    println!("Claude Code sidebar {status}");
                    break;
                }
            } else {
                stable_frames = 0;
            }
        }
        assert!(
            stable_frames >= 10,
            "Claude Code did not render a login screen or composer"
        );
        view.read_with(cx, |app, _| {
            assert!(app.secondary.visible && app.sidebar_visible && app.tabs.is_empty());
            assert!(
                !app.output
                    .iter()
                    .any(|line| line.contains("Host protocol error"))
            );
        });
        println!("Verified the real Claude Code sidebar and interactive login or composer.");
        drop(project);
        cx.update(crate::windows::end);
        Ok::<_, anyhow::Error>(())
    })
    .detach_and_log_err(cx);
}
