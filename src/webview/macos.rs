use super::*;
use gpui::{IntoElement, NativeView, rgb};
use percent_encoding::percent_decode_str;
use std::{
    cell::{OnceCell, RefCell},
    fs,
    path::Path,
    ptr::NonNull,
    rc::{Rc, Weak},
    sync::Arc,
};
use wry::{
    NewWindowResponse, PageLoadEvent, WebView, WebViewBuilder, WebViewExtMacOS,
    http::{Method, Response, Uri},
};

pub struct Panel {
    native: NativeView,
    browser: Rc<WebView>,
    page: Rc<RefCell<Page>>,
    scripts: bool,
    _theme: gpui::Subscription,
}

#[derive(Default)]
struct Page {
    revision: u64,
    url: String,
    html: String,
    ready: bool,
    pending: Vec<String>,
    theme: Option<String>,
}

fn theme_script(cx: &App) -> Option<String> {
    let data = &cx.try_global::<WebTheme>()?.0;
    let payload = serde_json::to_string(&data.to_string()).ok()?;
    Some(format!("window.__gpuiColorTheme(JSON.parse({payload}))"))
}

impl Panel {
    pub fn new(
        window: &mut Window,
        cx: &mut App,
        html: &str,
        enable_scripts: bool,
        roots: Vec<PathBuf>,
        on_message: impl Fn(Value) + 'static,
    ) -> Result<Self> {
        let roots: Arc<[PathBuf]> = roots
            .iter()
            .filter_map(|root| root.canonicalize().ok())
            .collect();
        let page = Rc::new(RefCell::new(Page::default()));
        let weak_browser = Rc::new(OnceCell::<Weak<WebView>>::new());
        let executor = cx.background_executor().clone();
        let mut builder = WebViewBuilder::new()
            .with_incognito(true)
            .with_background_color((31, 31, 31, 255))
            .with_initialization_script(format!(
                "{}\n{}",
                include_str!("theme.js"),
                theme_script(cx).unwrap_or_default()
            ))
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_navigation_handler({
                let page = page.clone();
                move |url| page.borrow().url == url
            })
            .with_asynchronous_custom_protocol("vscode-resource".into(), {
                let page = page.clone();
                move |_, request, responder| {
                    if request.method() != Method::GET {
                        responder.respond(missing());
                    } else if request.uri() == page.borrow().url.as_str() {
                        let html = page.borrow().html.as_bytes().to_vec();
                        responder.respond(content("text/html; charset=utf-8", html));
                    } else {
                        let roots = roots.clone();
                        executor
                            .spawn(async move {
                                responder.respond(
                                    resource(request.uri(), &roots).unwrap_or_else(missing),
                                );
                            })
                            .detach();
                    }
                }
            });

        if enable_scripts {
            builder = builder
                .with_initialization_script(include_str!("bridge.js"))
                .with_ipc_handler({
                    let page = page.clone();
                    move |request| {
                        if request.uri() == page.borrow().url.as_str()
                            && let Ok(message) = serde_json::from_str(request.body())
                        {
                            on_message(message);
                        }
                    }
                })
                .with_on_page_load_handler({
                    let page = page.clone();
                    let browser = weak_browser.clone();
                    move |event, url| {
                        if !matches!(event, PageLoadEvent::Finished) || url != page.borrow().url {
                            return;
                        }
                        // WebKit can commit a page before its scripts have installed
                        // their message listeners. Flush only on the matching load.
                        let pending = {
                            let mut page = page.borrow_mut();
                            page.ready = true;
                            let mut pending = std::mem::take(&mut page.pending);
                            if let Some(theme) = &page.theme {
                                pending.insert(0, theme.clone());
                            }
                            pending
                        };
                        if let Some(browser) = browser.get().and_then(Weak::upgrade) {
                            for script in pending {
                                if let Err(error) = browser.evaluate_script(&script) {
                                    eprintln!("Webview message failed: {error}");
                                }
                            }
                        }
                    }
                });
        } else {
            builder = builder.with_javascript_disabled();
        }
        let browser = Rc::new(builder.build_as_child(window)?);
        weak_browser.set(Rc::downgrade(&browser)).unwrap();
        let view = browser.webview();
        view.removeFromSuperview();
        // SAFETY: Wry retains this WKWebView. It has just been detached from
        // the initial parent on the UI thread. GPUI now owns its placement.
        let native = unsafe { NativeView::new(NonNull::from(&*view).cast(), window, cx)? };
        native.set_background(rgb(0x1f1f1f), cx);
        // Update already open pages without navigation, including their JS
        // state. Reapply the newest colors after a subsequent HTML replacement.
        let theme_subscription = cx.observe_global::<WebTheme>({
            let browser = Rc::downgrade(&browser);
            let page = page.clone();
            move |cx| {
                if let Some(script) = theme_script(cx)
                    && let Some(browser) = browser.upgrade()
                {
                    page.borrow_mut().theme = Some(script.clone());
                    if page.borrow().ready
                        && let Err(error) = browser.evaluate_script(&script)
                    {
                        eprintln!("Webview theme update failed: {error}");
                    }
                }
            }
        });
        let mut panel = Self {
            _theme: theme_subscription,
            native,
            browser,
            page,
            scripts: enable_scripts,
        };
        panel.set_html(html)?;
        Ok(panel)
    }

    pub fn native(&self) -> &NativeView {
        &self.native
    }

    pub fn element(&self) -> AnyElement {
        self.native().clone().into_any_element()
    }

    pub fn set_html(&mut self, html: &str) -> Result<()> {
        let url = {
            let mut page = self.page.borrow_mut();
            page.revision += 1;
            page.url = format!("vscode-resource://local/.gpui-webview/{}", page.revision);
            page.ready = false;
            page.pending.clear();
            html.clone_into(&mut page.html);
            page.url.clone()
        };
        self.browser.load_url(&url)?;
        Ok(())
    }

    pub fn post_message(&self, message: &Value) -> Result<()> {
        anyhow::ensure!(self.scripts, "Scripts are disabled for this webview");
        // Parse JSON as data, even for objects containing a "__proto__" key.
        let payload = serde_json::to_string(&message.to_string())?;
        let script = format!("window.postMessage(JSON.parse({payload}), '*')");
        if self.page.borrow().ready {
            self.browser.evaluate_script(&script)?;
        } else {
            self.page.borrow_mut().pending.push(script);
        }
        Ok(())
    }
}

fn resource(uri: &Uri, roots: &[PathBuf]) -> Option<Response<Vec<u8>>> {
    if uri.scheme_str()? != "vscode-resource" || uri.authority()?.as_str() != "local" {
        return None;
    }
    let path = percent_decode_str(uri.path()).decode_utf8().ok()?;
    let path = Path::new(path.as_ref()).canonicalize().ok()?;
    // Both sides must be canonical before the component-wise comparison so
    // neither encoded traversal nor links to files outside a root are served.
    if !roots.iter().any(|root| path.starts_with(root)) || !path.is_file() {
        return None;
    }
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    Some(content(mime.as_ref(), fs::read(path).ok()?))
}

fn content(mime: &str, bytes: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(bytes)
        .unwrap()
}

fn missing() -> Response<Vec<u8>> {
    Response::builder().status(404).body(Vec::new()).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn local_resources_require_an_allowed_canonical_path() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("assets");
        let other = tmp.path().join("assets-other");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&other).unwrap();
        let file = root.join("img 你好.svg");
        fs::write(&file, "<svg/>").unwrap();
        fs::write(other.join("secret"), "private").unwrap();
        symlink(&other, root.join("linked")).unwrap();

        let roots = [root.canonicalize().unwrap()];
        let uri = |path: &Path| -> Uri {
            let url = url::Url::from_file_path(path).unwrap();
            format!("vscode-resource://local{}?v=1", url.path())
                .parse()
                .unwrap()
        };
        let response = resource(&uri(&file), &roots).unwrap();
        assert_eq!(response.headers()["content-type"], "image/svg+xml");
        assert_eq!(response.body(), b"<svg/>");
        assert!(resource(&uri(&file), &[]).is_none());
        assert!(resource(&uri(&root), &roots).is_none());
        assert!(resource(&uri(&other.join("secret")), &roots).is_none());
        assert!(resource(&uri(&root.join("linked/secret")), &roots).is_none());

        let traversal = format!(
            "vscode-resource://local{}/%2e%2e/assets-other/secret",
            root.display()
        );
        assert!(resource(&traversal.parse().unwrap(), &roots).is_none());
        let remote = uri(&file).to_string().replace("://local/", "://remote/");
        assert!(resource(&remote.parse().unwrap(), &roots).is_none());
    }
}
