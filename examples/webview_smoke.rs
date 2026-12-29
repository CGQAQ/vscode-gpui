//! Run `cargo run --example webview_smoke` in a desktop session.
//! Exercise WKWebView, WebView2 or a browser that draws pages in a hidden window,
//! without an extension host. With `--features smoke` and the variable
//! `CODE_GPUI_DRAWN_PAGES`, Microsoft Edge draws the pages on Windows.

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
#[allow(dead_code)]
#[path = "../src/long_path.rs"]
mod long_path;
// All that a page here needs from the themes of the app.
#[cfg(target_os = "macos")]
mod theme {
    pub struct Palette {
        pub editor: u32,
    }

    pub fn palette(_: &gpui::App) -> Palette {
        Palette { editor: 0x1f1f1f }
    }
}
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[allow(dead_code)]
#[path = "../src/system.rs"]
mod system;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
#[path = "../src/webview.rs"]
mod webview;

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
fn main() {
    use gpui::{AppContext, Context, IntoElement, Render, TaskExt, Window, WindowOptions};
    use serde_json::json;

    const ORIGIN: &str = if cfg!(target_os = "macos") {
        "vscode-resource://local"
    } else {
        "https://vscode-resource.local"
    };
    const CSP: &str = if cfg!(target_os = "macos") {
        "vscode-resource:"
    } else {
        ORIGIN
    };

    fn resource(path: &std::path::Path) -> String {
        let url = url::Url::from_file_path(path).unwrap();
        // Code - OSS encodes the drive separator in asWebviewUri().toString().
        format!("{ORIGIN}{}", url.path().replace(':', "%3A"))
    }

    struct TestWindow(webview::Panel);

    impl Render for TestWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0.element()
        }
    }

    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(15));
        eprintln!("Timed out waiting for the native webview");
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
                let temp = tempfile::tempdir().unwrap();
                let root = temp.path().join("assets");
                std::fs::create_dir(&root).unwrap();
                let outside = temp.path().join("private.js");
                std::fs::write(&outside, "window.outsideRoot = true;").unwrap();
                let script = root.join("echo script.js");
                std::fs::write(
                    &script,
                    r#"const api = acquireVsCodeApi();
                       if (window.outsideRoot) api.postMessage("Executed a script outside localResourceRoots");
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
                let html = format!(
                    r#"<!doctype html><meta http-equiv="Content-Security-Policy"
                        content="default-src 'none'; script-src {CSP}">
                       <script src="{}"></script>
                       <script src="{}"></script>"#,
                    resource(&outside), resource(&script)
                );
                let panel = webview::Panel::new_with_buffers(
                    window, cx, &html, true, vec![root.clone()],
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
                    let entry = root.join("panel module.js");
                    let css = root.join("panel.css");
                    std::fs::write(&css, ":root { --panel-loaded: yes }").unwrap();
                    std::fs::write(root.join("other.mjs"), "export const answer = 42;").unwrap();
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
                    let entry = resource(&entry);
                    let css = resource(&css);
                    let html = format!(r#"<!doctype html><html><head>
                        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-TESTabc123'; style-src {CSP} 'unsafe-inline'; font-src {CSP}; img-src {CSP} data:; worker-src {CSP};">
                        <script nonce="TESTabc123">
                            const report = message => window.ipc.postMessage(JSON.stringify({{url: location.href, message}}));
                            window.addEventListener('error', e => report(['error',e.message,e.target.id]), true);
                            document.addEventListener('securitypolicyviolation', e => report(['csp',e.violatedDirective]));
                        </script>
                        <link href="{css}" rel="stylesheet">
                        <link href="{entry}" rel="modulepreload" nonce="TESTabc123">
                        </head><body>
                        <script nonce="TESTabc123">
                            window.addEventListener('load', () => document.body.append(
                                document.importNode(document.getElementById('held').content, true)
                            ));
                        </script>
                        <template id="held"><script id="entry" type="module" nonce="TESTabc123"
                            src="{entry}"></script></template>
                        </body></html>"#);
                    this.update(cx, |this, _| {
                        this.0.set_html(&html).unwrap();
                        this.0.post_message(&json!("before-module")).unwrap();
                    }).unwrap();
                    let info = rx.recv().await.unwrap().0;
                    assert_eq!(info, json!({
                        "module":true, "refused":true, "wrapped":true, "style":"yes",
                        "answer":42, "uuid":"function", "secure":true, "origin":ORIGIN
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
                    drop(temp);
                    println!("Native webview verified resource roots, CSP, deferred modules, ordered messages, typed arrays, theme and state");
                    cx.update(|cx| cx.quit());
                }).detach();
                TestWindow(panel)
            })
        }).detach_and_log_err(cx);
    });
    #[cfg(windows)]
    webview::cleanup_profiles();
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn main() {
    eprintln!("The native webview smoke test requires macOS, Windows or Linux.");
}
