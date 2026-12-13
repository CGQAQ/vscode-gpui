//! Disposable workspace and deterministic registry, real GPUI and host.
use super::*;
use crate::installed::{self, enablement};
use sha2::{Digest, Sha256};
use std::sync::atomic::AtomicUsize;

const FIRST: &str = "code-gpui.workbench-extension";
const SECOND: &str = "local.helper";
const SHARED: &str = "local.shared";
static REQUESTS: AtomicUsize = AtomicUsize::new(0);

fn archive(id: &str, version: &str, deps: &[&str]) -> Vec<u8> {
    let (publisher, name) = id.split_once('.').unwrap();
    let manifest = json!({
        "publisher":publisher,"name":name,"version":version,
        "engines":{"vscode":"*"},"extensionDependencies":deps
    });
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("extension/package.json", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(&serde_json::to_vec(&manifest).unwrap())
        .unwrap();
    zip.finish().unwrap().into_inner()
}

pub(super) fn registry(root: &Path) {
    let dir = installed::for_workspace(root).unwrap();
    let package = root.with_file_name("helper.vsix");
    fs::write(&package, archive(SECOND, "1.0.0", &[])).unwrap();
    installed::stage(&package, &dir).unwrap().install().unwrap();
    enablement::change(&dir, &Default::default(), SECOND, false).unwrap();
    let packages = [
        (FIRST, "0.2.0", archive(FIRST, "0.2.0", &[SHARED])),
        (SECOND, "2.0.0", archive(SECOND, "2.0.0", &[SHARED])),
        (SHARED, "1.0.0", archive(SHARED, "1.0.0", &[])),
    ];
    let corrupt = AtomicBool::new(true);
    crate::registry::mock_requests(move |url| {
        REQUESTS.fetch_add(1, Ordering::Relaxed);
        let params = url
            .query_pairs()
            .collect::<std::collections::HashMap<_, _>>();
        for (id, version, data) in &packages {
            let (namespace, name) = id.split_once('.').unwrap();
            let release = |target: &str| {
                json!({
                    "namespace":namespace,"name":name,"version":version,"engines":{"vscode":"*"},
                    "targetPlatform":target,"files":{
                        "download":format!("https://open-vsx.org/api/{id}.vsix"),
                        "sha256":format!("https://open-vsx.org/api/{id}.sha256")
                    }
                })
            };
            let path = url.path();
            if path == "/api/v2/-/query" && params["extensionId"] == *id {
                let items = if params["targetPlatform"] == "universal" {
                    vec![release("universal")]
                } else {
                    vec![]
                };
                return serde_json::to_vec(
                    &json!({"offset":0,"totalSize":items.len(),"extensions":items}),
                )
                .unwrap();
            }
            if path == format!("/api/{id}.vsix") {
                return data.clone();
            }
            if path == format!("/api/{id}.sha256") {
                if *id == SECOND && corrupt.swap(false, Ordering::Relaxed) {
                    return vec![b'0'; 64];
                }
                return format!("{:x}", Sha256::digest(data)).into_bytes();
            }
            if let Some(rest) = path.strip_prefix(&format!("/api/{namespace}/{name}/")) {
                let target = if rest == "latest" {
                    "universal"
                } else {
                    let (target, actual) = rest.split_once('/').unwrap();
                    assert_eq!(actual, *version);
                    target
                };
                return serde_json::to_vec(&release(target)).unwrap();
            }
        }
        panic!("Unexpected registry URL {url}");
    });
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut gpui::AsyncApp,
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
) {
    wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(FIRST)
        && app.explicitly_disabled(SECOND));
    let before = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_side(Sidebar::Extensions, w, cx);
            app.preview_local(SECOND, w, cx);
            app.installed
                .iter()
                .map(|p| (p.clone(), fs::read(p).unwrap()))
                .collect::<Vec<_>>()
        })
        .unwrap();
    assert_eq!(before.len(), 2);
    for step in ["decline", "corrupt", "cancel", "approve"] {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_commands_filtered(installs::UPDATE_ALL, w, cx);
                assert_eq!(
                    COMMANDS[app.choices[app.selected].index].0,
                    installs::UPDATE_ALL
                );
            })
            .unwrap();
        key(cx, "enter");
        wait_until!(view, cx, |app: &Workbench, _: &App| app.picker.is_none()
            && app.gallery.installing.is_none());
        if step == "decline" {
            assert_eq!(REQUESTS.load(Ordering::Relaxed), 0);
        }
        if step == "corrupt" {
            view.read_with(cx, |app, _| {
                assert!(
                    app.output
                        .iter()
                        .any(|line| line.contains("did not match the Open VSX checksum"))
                )
            });
        }
        if step != "approve" {
            for (path, contents) in &before {
                assert_eq!(fs::read(path).unwrap(), *contents);
            }
            view.read_with(cx, |app, _| {
                assert!(!app.is_installed(SHARED));
                assert_eq!(app.local_info(FIRST).unwrap().version, "0.1.0");
            });
        }
    }
    wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(SHARED)
        && app
            .local_info(FIRST)
            .is_some_and(|ext| ext.version == "0.2.0")
        && app
            .local_info(SECOND)
            .is_some_and(|ext| ext.version == "2.0.0")
        && matches!(&app.tabs[app.active],Tab::Extension(page)
            if page.listing.version=="2.0.0" && matches!(page.state,details::PageState::Ready{..})));
    view.read_with(cx, |app, _| {
        assert_eq!(app.installed.len(), 3);
        assert!(app.explicitly_disabled(SECOND) && !app.is_loaded(SECOND));
    });
    println!(
        "Verified Update All Extensions, cancellation before requests and at final review, failed checksum, a shared dependency and a disabled upgrade."
    );
}
