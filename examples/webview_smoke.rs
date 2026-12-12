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
                let panel = webview::Panel::new_with_buffers(
                    window, cx, &html, true, vec![root.path().to_owned()],
                    move |msg, buffers| tx.try_send((msg, buffers)).unwrap(),
                ).unwrap();
                // Deliberately post before the webview finishes loading.
                let message = json!({"text": "A </script> 💡", "__proto__": false});
                panel.post_message(&message).unwrap();
                cx.spawn(async move |this, cx| {
                    assert_eq!(rx.recv().await.unwrap().0, message);
                    cx.update(|cx| cx.set_global(webview::WebTheme(json!({
                        "kind":"light", "id":"Paper", "label":"Paper", "colors":{"editor.background":"#fffaf0"}
                    }))));
                    this.update(cx, |this, _| this.0.post_message(&json!("theme")).unwrap()).unwrap();
                    assert_eq!(rx.recv().await.unwrap().0, json!(["Paper", true, "#fffaf0", 1234]));
                    this.update(cx, |this, _| {
                        this.0.set_html(
                            r#"<script>const api = acquireVsCodeApi(); api.postMessage(api.getState());</script>"#,
                        ).unwrap();
                    }).unwrap();
                    assert_eq!(rx.recv().await.unwrap().0, 1234);
                    // Some extension sidebars insert an ES module only from
                    // the window load callback, after their CSS is available.
                    let entry = root.path().join("panel module.js");
                    std::fs::write(root.path().join("panel.css"), ":root { --panel-loaded: yes }").unwrap();
                    std::fs::write(root.path().join("other.mjs"), "export const answer = 42;").unwrap();
                    std::fs::write(&entry, r#"
                        const api = acquireVsCodeApi();
                        const original = window.acquireVsCodeApi;
                        window.acquireVsCodeApi = () => api;
                        let refused = false;
                        try { original(); } catch { refused = true; }
                        let answer;
                        try { answer = (await import(new URL('./other.mjs', import.meta.url))).answer; }
                        catch (error) { answer = String(error) }
                        api.postMessage({
                            module: true, refused, wrapped: window.acquireVsCodeApi() === api,
                            style: getComputedStyle(document.documentElement).getPropertyValue('--panel-loaded').trim(),
                            answer, uuid: typeof crypto.randomUUID, secure: isSecureContext,
                            origin: window.origin,
                        });
                        addEventListener('message', e => {
                            if (typeof e.data === 'string') {
                                api.postMessage({ same: e.origin === window.origin, data: e.data });
                            } else {
                                const { raw, words, chunk } = e.data;
                                api.postMessage({
                                    shared: words.buffer === raw && words instanceof Uint16Array,
                                    raw, words, chunk,
                                });
                            }
                        });
                    "#).unwrap();
                    let path = url::Url::from_file_path(&entry).unwrap();
                    let css = path.join("panel.css").unwrap();
                    let html = format!(r#"<!doctype html><html><head>
                        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-TESTabc123'; style-src vscode-resource: 'unsafe-inline'; font-src vscode-resource:; img-src vscode-resource: data:; worker-src vscode-resource:;">
                        <script nonce="TESTabc123">
                            const report = message => window.ipc.postMessage(JSON.stringify({{message}}));
                            window.addEventListener('error', e => report(['error',e.message,e.target.id]), true);
                            document.addEventListener('securitypolicyviolation', e => report(['csp',e.violatedDirective]));
                        </script>
                        <link href="vscode-resource://local{}" rel="stylesheet">
                        <link href="vscode-resource://local{}" rel="modulepreload" nonce="TESTabc123">
                        </head><body>
                        <script nonce="TESTabc123">
                            window.addEventListener('load', () => document.body.append(
                                document.importNode(document.getElementById('held').content, true)
                            ));
                        </script>
                        <template id="held"><script id="entry" type="module" nonce="TESTabc123"
                            src="vscode-resource://local{}"></script></template>
                        </body></html>"#, css.path(), path.path(), path.path());
                    this.update(cx, |this, _| {
                        this.0.set_html(&html).unwrap();
                        this.0.post_message(&json!("before-module")).unwrap();
                    }).unwrap();
                    let info = rx.recv().await.unwrap().0;
                    assert_eq!(info, json!({
                        "module":true, "refused":true, "wrapped":true, "style":"yes",
                        "answer":42, "uuid":"function", "secure":true, "origin":"vscode-resource://local"
                    }));
                    this.update(cx, |this, _| this.0.post_message(&json!("after-module")).unwrap()).unwrap();
                    for data in ["before-module", "after-module"] {
                        assert_eq!(rx.recv().await.unwrap().0, json!({"same":true, "data":data}));
                    }
                    // Preserve typed-array offsets and shared backing storage,
                    // including an extra buffer larger than a single IPC chunk.
                    let mut data = json!({
                        "raw":{"$$vscode_array_buffer_reference$$":true,"index":0},
                        "words":{"$$vscode_array_buffer_reference$$":true,"index":0,
                            "view":{"type":5,"byteLength":4,"byteOffset":2}},
                        "chunk":{"$$vscode_array_buffer_reference$$":true,"index":1,
                            "view":{"type":2,"byteLength":150000,"byteOffset":0}}
                    });
                    let buffers = vec!["AAECAwQFBgc=".to_owned(), "AQID".repeat(50000)];
                    this.update(cx, |this, _| {
                        this.0.post_message_with_buffers(&data, &buffers).unwrap();
                    }).unwrap();
                    let (received, attachments) = rx.recv().await.unwrap();
                    data["shared"] = json!(true);
                    assert_eq!(received, data);
                    assert!(attachments == buffers, "binary payload changed");
                    drop(root);
                    println!("WKWebView verified CSP, deferred modules, ordered messages, typed arrays, theme and state");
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
