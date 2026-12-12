//! Run `cargo run --example webview_smoke` in a macOS desktop session.
//! Exercise the production WKWebView in a hidden window, without an extension host.

#[cfg(target_os = "macos")]
#[path = "../src/webview.rs"]
mod webview;

#[cfg(target_os = "macos")]
fn main() {
    use gpui::{AppContext, Context, IntoElement, Render, TaskExt, Window, WindowOptions};
    use serde_json::json;

    struct TestWindow(webview::Panel);

    impl Render for TestWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0.element()
        }
    }

    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(15));
        eprintln!("Timed out waiting for WKWebView");
        std::process::exit(1);
    });
    gpui_kit::application().run(|cx| {
        let options = WindowOptions {
            show: false,
            focus: false,
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx: &mut Context<TestWindow>| {
                let (tx, rx) = async_channel::unbounded();
                let root = tempfile::tempdir().unwrap();
                let script = root.path().join("echo script.js");
                std::fs::write(
                    &script,
                    r#"const api = acquireVsCodeApi();
                       api.setState(1234);
                       window.addEventListener("message", event => {
                           if (event.data === "theme") api.postMessage([
                               document.body.dataset.vscodeThemeId,
                               document.body.classList.contains("vscode-light"),
                               document.documentElement.style.getPropertyValue("--vscode-editor-background"),
                               api.getState(),
                           ]);
                           else api.postMessage(event.data);
                       });"#,
                ).unwrap();
                let path = url::Url::from_file_path(&script).unwrap();
                let html = format!(
                    r#"<!doctype html><meta http-equiv="Content-Security-Policy"
                        content="default-src 'none'; script-src vscode-resource:">
                       <script src="vscode-resource://local{}"></script>"#,
                    path.path()
                );
                let panel = webview::Panel::new(
                    window, cx, &html, true, vec![root.path().to_owned()],
                    move |msg| tx.try_send(msg).unwrap(),
                ).unwrap();
                // Deliberately post before the webview finishes loading.
                let message = json!({"text": "A </script> 💡", "__proto__": false});
                panel.post_message(&message).unwrap();
                cx.spawn(async move |this, cx| {
                    assert_eq!(rx.recv().await.unwrap(), message);
                    cx.update(|cx| cx.set_global(webview::WebTheme(json!({
                        "kind":"light", "id":"Paper", "label":"Paper", "colors":{"editor.background":"#fffaf0"}
                    }))));
                    this.update(cx, |this, _| this.0.post_message(&json!("theme")).unwrap()).unwrap();
                    assert_eq!(rx.recv().await.unwrap(), json!(["Paper", true, "#fffaf0", 1234]));
                    this.update(cx, |this, _| {
                        this.0.set_html(
                            r#"<script>const api = acquireVsCodeApi(); api.postMessage(api.getState());</script>"#,
                        ).unwrap();
                    }).unwrap();
                    assert_eq!(rx.recv().await.unwrap(), 1234);
                    drop(root);
                    println!("WKWebView loaded a local script, echoed JSON, applied a live color theme, and restored panel state");
                    cx.update(|cx| cx.quit());
                }).detach();
                TestWindow(panel)
            })
        }).detach_and_log_err(cx);
    });
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("The WKWebView smoke test requires macOS.");
}
