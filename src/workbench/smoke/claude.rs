//! Opt-in check using the unmodified VSIX in a disposable project. Observe
//! rendered UI only. No sign-in or workspace trust action. Messages only go to
//! a server on this computer that ANTHROPIC_BASE_URL names.
use super::*;
use anyhow::{Context as _, Result};
use gpui::AsyncApp;

// The native browser serializes the probe result as a JSON object.
const CHECK: &str = r#"(() => {
    const login = /sign in|log in|connect your account/i.test(document.body.innerText)
        && document.querySelectorAll('button').length > 1;
    const composer = document.querySelector('textarea,[role=textbox][contenteditable]');
    const ready = window.innerWidth >= 240 && window.innerHeight >= 80
        && window.CLAUDE_PANEL_STARTED && window.IS_SIDEBAR
        && document.querySelector('#root > *')
        && !document.querySelector('#claude-error')?.textContent
        && !document.querySelector('#claude-load-failure > *')
        && (login || composer);
    return { ready: !!ready, login, width: window.innerWidth, height: window.innerHeight };
})()"#;

/// Types a message as somebody would, and sends it.
const SEND: &str = r#"(() => {
    const box = document.querySelector('[role=textbox][contenteditable]');
    if (!box) return { state: 'no box' };
    box.focus();
    document.execCommand('insertText', false, TEXT);
    setTimeout(() => document.querySelector('button[type=submit]').click(), 300);
    return { state: 'sent' };
})()"#;

/// What the page shows of the conversation.
const LOOK: &str = r#"(() => ({
    text: document.body.innerText.slice(0, 4000),
    button: document.querySelector('button[type=submit]')?.getAttribute('aria-label'),
}))()"#;

const STOP: &str = r#"(() => {
    document.querySelector('button[aria-label=Stop]')?.click();
    return {};
})()"#;

async fn ask(
    view: &Entity<Workbench>,
    script: &str,
    cx: &mut AsyncApp,
) -> Result<serde_json::Value> {
    let (tx, rx) = async_channel::bounded(1);
    view.read_with(cx, |app, _| {
        let pane = app.secondary_pane().context("The page is gone")?;
        pane.panel.probe(script, move |result| {
            let _ = tx.try_send(result);
        })
    })?;
    Ok(serde_json::from_str(&rx.recv().await?)?)
}

/// Waits until the page shows a state of the conversation.
async fn shows(
    view: &Entity<Workbench>,
    what: &str,
    is_right: impl Fn(&str, &str) -> bool,
    cx: &mut AsyncApp,
) -> Result<()> {
    let mut last = serde_json::Value::Null;
    for _ in 0..300 {
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
        last = ask(view, LOOK, cx).await?;
        let part = |name: &str| last[name].as_str().unwrap_or_default();
        if is_right(part("text"), part("button")) {
            println!("Claude Code: {what}");
            return Ok(());
        }
    }
    let output = view.read_with(cx, |app, _| {
        let log = app.output.iter().map(|line| line.to_string());
        log.collect::<Vec<_>>().join("\n")
    });
    anyhow::bail!("Claude Code does not get to: {what}\n{last:#}\n{output}")
}

/// A message gets its answer, and one that takes for ever can be stopped.
async fn talk(view: &Entity<Workbench>, cx: &mut AsyncApp) -> Result<()> {
    ask(view, &SEND.replace("TEXT", "'ping'"), cx).await?;
    let answered = |text: &str, button: &str| text.contains("Pong from") && button != "Stop";
    shows(view, "the first answer", answered, cx).await?;
    ask(view, &SEND.replace("TEXT", "'please wait'"), cx).await?;
    let busy = |text: &str, button: &str| text.contains("Still going") && button == "Stop";
    shows(view, "an answer that never ends", busy, cx).await?;
    ask(view, STOP, cx).await?;
    let stopped = |_: &str, button: &str| button != "Stop";
    shows(view, "the answer was stopped", stopped, cx).await
}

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
        for _ in 0..600 {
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
        let own = std::env::var("ANTHROPIC_BASE_URL").unwrap_or_default();
        if own.starts_with("http://127.0.0.1:")
            && let Err(error) = talk(&view, cx).await
        {
            println!("{error:#}");
            cx.update(crate::windows::end);
            return Err(error);
        }
        println!("Verified the real Claude Code sidebar and interactive login or composer.");
        drop(project);
        cx.update(crate::windows::end);
        anyhow::Ok(())
    })
    .detach_and_log_err(cx);
}
