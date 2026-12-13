//! The registry transport is local to this disposable smoke process.
//! Resolution, checksum, manifest and host registration all use production code.
use super::*;
use sha2::{Digest, Sha256};

const ID: &str = "code-gpui.workbench-extension";

pub(super) fn registry(root: &Path) {
    let file = root.with_file_name("rollback.vsix");
    sample_archive_version(&file, Some("0.0.8"));
    let data = fs::read(file).unwrap();
    let checksum = format!("{:x}", Sha256::digest(&data));
    crate::registry::mock_requests(move |url| {
        let release = |version: &str, engine: &str| {
            json!({
                "namespace":"code-gpui", "name":"workbench-extension", "version":version,
                "engines":{"vscode":engine}, "targetPlatform":"universal",
                "files":{
                    "download":"https://open-vsx.org/api/fixture.vsix",
                    "sha256":format!("https://open-vsx.org/api/{version}.sha256")
                }
            })
        };
        match url.path() {
            "/api/v2/-/query" => {
                let params = url
                    .query_pairs()
                    .collect::<std::collections::HashMap<_, _>>();
                assert_eq!(params["extensionId"], ID);
                let entries = if params["targetPlatform"] == "universal" {
                    vec![
                        release("0.2.0", "^2.0.0"),
                        release("0.1.0", "*"),
                        release("0.0.9", "*"),
                        release("0.0.8", "*"),
                    ]
                } else {
                    vec![]
                };
                serde_json::to_vec(
                    &json!({"offset":0,"totalSize":entries.len(),"extensions":entries}),
                )
                .unwrap()
            }
            "/api/code-gpui/workbench-extension/universal/0.0.9" => {
                serde_json::to_vec(&release("0.0.9", "*")).unwrap()
            }
            "/api/code-gpui/workbench-extension/universal/0.0.8" => {
                serde_json::to_vec(&release("0.0.8", "*")).unwrap()
            }
            "/api/0.0.8.sha256" => checksum.as_bytes().to_vec(),
            "/api/0.0.9.sha256" => vec![b'0'; 64],
            "/api/fixture.vsix" => data.clone(),
            _ => panic!("Unexpected registry request {url}"),
        }
    });
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut gpui::AsyncApp,
    draw: impl Fn(&mut gpui::AsyncApp, &str),
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
) {
    wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(ID));
    let path = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_side(Sidebar::Extensions, w, cx);
            app.preview_local(ID, w, cx);
            app.installed_package(ID).unwrap().clone()
        })
        .unwrap();
    let bytes = fs::read(&path).unwrap();
    wait_until!(
        view,
        cx,
        |app: &Workbench, _: &App| matches!(&app.tabs[app.active], Tab::Extension(page)
        if matches!(page.state, details::PageState::Ready{..}))
    );
    draw(cx, "extension-versions");
    for step in ["dismiss", "invalid", "cancel", "accept"] {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let Tab::Extension(page) = &app.tabs[app.active] else {
                    panic!()
                };
                app.extension_versions(page.listing.clone(), page.local, w, cx);
            })
            .unwrap();
        wait_until!(view, cx, |app: &Workbench, _: &App| matches!(
            app.picker,
            Some(Picker::Versions(_))
        ) && app.choices.len()
            == 2);
        view.read_with(cx, |app, _| {
            assert_eq!(app.choices[0].title, "0.0.9");
            assert_eq!(app.choices[1].title, "0.0.8");
            assert!(app.choices[1].detail.contains("Downgrade"));
        });
        if step == "dismiss" {
            draw(cx, "extension-versions-picker");
            key(cx, "escape");
        } else {
            if step != "invalid" {
                key(cx, "down");
            }
            key(cx, "enter");
        }
        wait_until!(view, cx, |app: &Workbench, _: &App| app.picker.is_none()
            && app.gallery.installing.is_none());
        if step == "invalid" {
            view.read_with(cx, |app, _| {
                assert!(
                    app.output
                        .iter()
                        .any(|line| line.contains("did not match the Open VSX checksum"))
                )
            });
        }
        if step != "accept" {
            assert_eq!(fs::read(&path).unwrap(), bytes);
            view.read_with(cx, |app, _| {
                assert_eq!(app.local_info(ID).unwrap().version, "0.1.0")
            });
        }
    }
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .local_info(ID)
        .is_some_and(|e| e.version == "0.0.8")
        && matches!(&app.tabs[app.active],Tab::Extension(page)
            if page.listing.version=="0.0.8" && matches!(page.state, details::PageState::Ready{..})));
    assert_ne!(fs::read(path).unwrap(), bytes);
    println!(
        "Verified offline Open VSX version selection, cancellation, checksum failure, confirmed downgrade and host registration."
    );
}
