//! Real cached archives, native picker and host. Any registry request is a bug.
use super::*;
use crate::installed::{self, plan::Plan};

const ID: &str = "code-gpui.workbench-extension";

pub(super) fn setup(root: &Path) {
    crate::registry::mock_requests(|url| panic!("Unexpected offline registry request {url}"));
    let dir = installed::for_workspace(root).unwrap();
    for version in ["0.2.0", "0.3.0"] {
        let path = root.with_file_name("fixture.vsix");
        sample_archive_version(&path, Some(version));
        let staged = installed::stage(&path, &dir).unwrap();
        fs::remove_file(&path).unwrap();
        let plan = Plan::new(
            &dir,
            &installed::list(&dir).unwrap(),
            Default::default(),
            staged,
            "local".into(),
            None,
        )
        .unwrap();
        plan.commit(|id, v| id == ID && v == version).unwrap();
    }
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
    let original = fs::read(&path).unwrap();
    for (step, expected) in [
        ("dismiss", "0.3.0"),
        ("cancel", "0.3.0"),
        ("accept", "0.2.0"),
        ("forward", "0.3.0"),
    ] {
        wait_until!(
            view,
            cx,
            |app: &Workbench, _: &App| matches!(&app.tabs[app.active], Tab::Extension(page)
                if matches!(page.state, details::PageState::Ready{..}))
        );
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.rollback_extension(ID, true, w, cx);
            })
            .unwrap();
        wait_until!(view, cx, |app: &Workbench, _: &App| matches!(
            app.picker,
            Some(Picker::Rollback(_))
        ) && app.choices.len()
            == 2);
        view.read_with(cx, |app, _| {
            let first = &app.choices[0];
            assert!(first.detail.contains("Offline · SHA-256"));
            assert_eq!(
                first.title,
                if step == "forward" { "0.3.0" } else { "0.2.0" }
            );
            assert_eq!(app.choices[1].title, "0.1.0");
        });
        if step == "dismiss" {
            draw(cx, "extension-offline-versions");
            key(cx, "escape");
        } else {
            key(cx, "enter");
        }
        wait_until!(view, cx, |app: &Workbench, _: &App| app.picker.is_none()
            && app.gallery.installing.is_none()
            && app.local_info(ID).is_some_and(|e| e.version == expected)
            && matches!(&app.tabs[app.active],Tab::Extension(page) if page.listing.version == expected));
        assert_eq!(fs::read(&path).unwrap() == original, expected == "0.3.0");
    }
    println!(
        "Verified offline extension rollback cancellation, reviewed downgrade and forward restore with no registry requests."
    );
}
