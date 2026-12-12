//! Interactive output uses the same native child webviews as extension panels.
//! A single output owns its panel, its live token, and its IPC subscription.
use super::*;
use crate::host::notebook::{Preview, Renderer};
use base64::prelude::*;
use sha2::{Digest, Sha256};

fn html() -> String {
    let script = include_str!("renderer.js");
    let hash = BASE64_STANDARD.encode(Sha256::digest(script.as_bytes()));
    let origin = if cfg!(windows) {
        "https://vscode-resource.local"
    } else {
        "vscode-resource:"
    };
    format!(
        r#"<!doctype html><html><head><meta charset="UTF-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'sha256-{hash}' {origin}; style-src 'unsafe-inline' {origin}; img-src {origin} data: blob:; font-src {origin} data:; connect-src {origin}; base-uri 'none'; form-action 'none'">
<style>
body {{ margin:0; background:var(--vscode-editor-background); color:var(--vscode-editor-foreground); font:var(--vscode-font-size) var(--vscode-font-family); }}
#output {{ display:flow-root; overflow-wrap:anywhere; }}
</style></head><body><div id="output"></div><script>{script}</script></body></html>"#
    )
}

pub(super) struct Browser {
    pub panel: Panel,
    pub height: f32,
    token: String,
    _receive: Task<()>,
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.panel.post_message(&json!({"op":"dispose"}));
    }
}

impl Browser {
    pub(super) fn new(
        info: Renderer,
        item: &Preview,
        book: String,
        window: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> anyhow::Result<Self> {
        let (send, events) = async_channel::bounded(128);
        let panel = Panel::new(window, cx, &html(), true, vec![info.root], move |event| {
            let _ = send.try_send(event);
        })?;
        #[cfg(target_os = "macos")]
        panel.native().reserve_action::<Cmd>();
        #[cfg(windows)]
        panel.reserve_history();
        panel.post_message(&json!({
            "op":"render","src":info.src,"renderer":info.id,"output":info.output,
            "mime":item.mime,"data":item.data,"metadata":info.metadata,
            "messaging":info.messaging,
        }))?;
        let token = info.token.clone();
        let receive = cx.spawn(async move |this, cx| {
            while let Ok(data) = events.recv().await {
                let result = this.update(cx, |app, cx| {
                    let Some(ix) = app.notebook_by_id(&book) else { return false };
                    let Tab::Notebook(doc) = &mut app.tabs[ix] else { return false };
                    let Some(browser) = doc.browser_mut(&token) else { return false };
                    match data["op"].as_str() {
                        Some("resize") => {
                            if let Some(height) = data["height"].as_u64() {
                                browser.height = height.clamp(24,280) as f32;
                                cx.notify();
                            }
                        }
                        Some("message" | "ready") if info.messaging => {
                            let op = if data["op"]=="ready" {"rendererReady"} else {"rendererMessage"};
                            app.send(json!({"type":"notebook","op":op,"id":book,"token":token,"message":data["message"]}));
                        }
                        Some("failed") => {
                            for cell in &mut doc.cells {
                                cell.browsers.retain(|_, b| b.token != token);
                            }
                            app.send(json!({"type":"notebook","op":"rendererFailed","id":book,"token":token}));
                            let reason = data["reason"].as_str().unwrap_or("Renderer failed");
                            app.message("warn",format!("Showing fallback output for {}. {reason}",info.id),cx);
                            cx.notify();
                            return false;
                        }
                        _ => {}
                    }
                    true
                });
                if !matches!(result,Ok(true)) {break}
            }
        });
        Ok(Self {
            panel,
            height: 96.,
            token: info.token,
            _receive: receive,
        })
    }
}

impl Notebook {
    fn browser_mut(&mut self, token: &str) -> Option<&mut Browser> {
        self.cells
            .iter_mut()
            .flat_map(|cell| cell.browsers.values_mut())
            .find(|b| b.token == token)
    }

    pub(super) fn post_renderer_message(&mut self, token: &str, message: &Value) {
        if let Some(browser) = self.browser_mut(token)
            && let Err(error) = browser
                .panel
                .post_message(&json!({"op":"message","message":message}))
        {
            eprintln!("Notebook renderer message failed: {error}");
        }
    }

    #[cfg(windows)]
    pub(in crate::workbench) fn exclude_overlay(&self, bounds: gpui::Bounds<gpui::Pixels>) {
        for browser in self.cells.iter().flat_map(|cell| cell.browsers.values()) {
            browser.panel.exclude_overlay(bounds);
        }
    }
}
