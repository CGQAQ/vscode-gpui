//! Two disposable workspace identities and one named package set.
//! Exercise both native choices and host restarts without registry traffic.
use super::*;
use crate::installed::{
    self,
    profiles::{Review, Selection, Source},
};

const ORIGINAL: &str = "code-gpui.workbench-extension";
const NAMED: &str = "local.profile-test";

fn package(dir: &Path, body: &str) {
    let mut archive =
        ZipWriter::new(fs::File::create(dir.join("local.profile-test.vsix")).unwrap());
    archive
        .start_file("extension/package.json", SimpleFileOptions::default())
        .unwrap();
    serde_json::to_writer(
        &mut archive,
        &json!({
            "publisher":"local","name":"profile-test","version":"1.0.0","engines":{"vscode":"*"}
        }),
    )
    .unwrap();
    archive
        .start_file("extension/README.md", SimpleFileOptions::default())
        .unwrap();
    archive.write_all(body.as_bytes()).unwrap();
    archive.finish().unwrap();
}

pub(super) fn setup(root: &Path) {
    let second = root.with_file_name("other-project");
    fs::create_dir(&second).unwrap();
    let dir = installed::for_workspace(&second).unwrap();
    fs::create_dir_all(&dir).unwrap();
    package(&dir, "Original");
    let original = Selection::default();
    let mut review = Review::prepare(
        &dir,
        &original,
        Source::Create {
            name: "Review".into(),
            copy: true,
        },
    )
    .unwrap();
    let _guard = original.lock(&dir).unwrap();
    review.publish(&dir).unwrap();
    original.replace(&dir, &review.next).unwrap();
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut gpui::AsyncApp,
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
) {
    wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(ORIGINAL));
    let workspace = installed::for_workspace(root).unwrap();
    let original = installed::list(&workspace).unwrap();
    assert_eq!(original.len(), 1);
    let bytes = fs::read(&original[0]).unwrap();
    let switch = |named: bool, cx: &mut gpui::AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_commands_filtered(installs::PROFILES, w, cx);
                assert_eq!(
                    COMMANDS[app.choices[app.selected].index].0,
                    installs::PROFILES
                );
            })
            .unwrap();
        key(cx, "enter");
        view.read_with(cx, |app, _| {
            assert!(matches!(app.picker, Some(Picker::ExtensionProfiles(_))));
            assert_eq!(app.choices[3].title, "Review");
        });
        if named {
            for _ in 0..3 {
                key(cx, "down");
            }
        }
        key(cx, "enter");
    };
    switch(true, cx);
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .gallery
        .installing
        .is_none()
        && app.picker.is_none());
    assert!(Selection::read(&workspace).unwrap().name().is_none());
    view.read_with(cx, |app, _| assert!(app.is_loaded(ORIGINAL)));
    switch(true, cx);
    wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(NAMED)
        && !app.is_loaded(ORIGINAL));
    let active = Selection::read(&workspace).unwrap();
    assert_eq!(active.name(), Some("Review"));
    let profile = active.checked_dir(&workspace).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| app.request_enablement(NAMED, w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .explicitly_disabled(NAMED)
        && app.local_info(NAMED).is_some()
        && !app.is_loaded(NAMED));
    assert!(installed::enablement::read(&workspace).unwrap().is_empty());
    assert!(
        installed::enablement::read(&profile)
            .unwrap()
            .contains(NAMED)
    );
    let second = installed::for_workspace(&root.with_file_name("other-project")).unwrap();
    assert!(
        Selection::read(&second)
            .unwrap()
            .inventory(&second)
            .is_err()
    );
    switch(false, cx);
    wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(ORIGINAL)
        && !app.explicitly_disabled(NAMED));
    switch(true, cx);
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .explicitly_disabled(NAMED)
        && app.local_info(NAMED).is_some()
        && !app.is_loaded(NAMED));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.request_enablement(NAMED, w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(NAMED));
    package(&profile, "Different bytes but the same version");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(!app.start_host(w, cx));
            assert!(app.gallery.review_profile);
        })
        .unwrap();
    switch(true, cx);
    wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(NAMED)
        && !app.gallery.review_profile
        && app.gallery.installing.is_none());
    switch(false, cx);
    wait_until!(view, cx, |app: &Workbench, _: &App| app.is_loaded(ORIGINAL)
        && !app.is_loaded(NAMED));
    assert_eq!(installed::list(&workspace).unwrap(), original);
    assert_eq!(fs::read(&original[0]).unwrap(), bytes);
    assert!(Selection::read(&workspace).unwrap().name().is_none());
    println!(
        "Verified profile cancellation, isolated disablement, exact-byte reapproval and switching back to workspace-only extensions."
    );
}
