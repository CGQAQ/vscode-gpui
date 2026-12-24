//! Launch the real CLI against a disposable, restricted, extension-free window.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::*;
use gpui::AsyncApp;
use std::{
    fs,
    process::{Child, Command, Stdio},
};

pub(in crate::workbench) fn launch(root: &Path, file: &Path) -> Launch {
    let launch = Launch::from_args([
        "--disable-extensions".into(),
        root.as_os_str().into(),
        file.as_os_str().into(),
    ])
    .unwrap();
    let marker = launch.project.profile().unwrap().with_extension("trust");
    fs::create_dir_all(marker.parent().unwrap()).unwrap();
    fs::write(marker, b"restricted-v1\n").unwrap();
    launch
}

async fn exited(child: &mut Child, cx: &mut AsyncApp) -> bool {
    for _ in 0..400 {
        if let Some(status) = child.try_wait().unwrap() {
            return status.success();
        }
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
    }
    panic!("The routed CLI did not finish");
}

async fn waiting(child: &mut Child, count: usize, view: &Entity<Workbench>, cx: &mut AsyncApp) {
    for _ in 0..400 {
        assert!(
            child.try_wait().unwrap().is_none(),
            "The waiting command returned early"
        );
        if view.read_with(cx, |app, _| app.routes.pending.len() == count) {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
    }
    panic!("The routed editor did not open");
}

pub(in crate::workbench) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    file: &Path,
    cx: &mut AsyncApp,
) {
    let first = root.join("src/first λ.txt");
    let second = root.join("src/second.txt");
    let invalid = root.join("src/binary");
    fs::write(&first, "alpha\nbeta\n").unwrap();
    fs::write(&second, "two\n").unwrap();
    fs::write(&invalid, [0, 1, 0]).unwrap();
    let before = fs::read(file).unwrap();
    let client = || {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.current_dir(root)
            .env("CODE_GPUI_DATA_DIR", root.with_file_name("smoke-state"))
            .stdin(Stdio::null())
            .arg("--reuse-window");
        cmd
    };
    let owner = view.downgrade();
    let editor = owner
        .update_in(cx, |app, w, cx| {
            assert!(app.routes.endpoint.is_some());
            assert!(!app.trust.trusted && app.host.is_none() && app.cli_wait.is_none());
            let editor = app.tabs[app.active].editor().unwrap().clone();
            editor.update(cx, |state, cx| state.replace_all("unchanged draft", w, cx));
            app.changed(app.active, w, cx);
            editor
        })
        .unwrap();
    let mut mismatch = client().arg(file).spawn().unwrap();
    assert!(!exited(&mut mismatch, cx).await);
    let mut rejected = client()
        .arg("--disable-extensions")
        .arg(&first)
        .arg(&invalid)
        .spawn()
        .unwrap();
    assert!(!exited(&mut rejected, cx).await);
    let mut reuse = client()
        .args(["--disable-extensions", "-g", "notes.txt:1:3"])
        .spawn()
        .unwrap();
    assert!(exited(&mut reuse, cx).await);
    view.read_with(cx, |app, cx| {
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[app.active].editor(), Some(&editor));
        assert_eq!(editor.read(cx).selected_range(), 2..2);
        assert_eq!(editor.read(cx).value().as_ref(), "unchanged draft");
    });

    let mut one = client()
        .args(["--disable-extensions", "-w", "-g", "src/first λ.txt:2:2"])
        .spawn()
        .unwrap();
    waiting(&mut one, 1, view, cx).await;
    owner
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.active_path(), Some(first.as_path()));
            let input = app.tabs[app.active].editor().unwrap().read(cx);
            assert_eq!(input.selected_range(), 7..7);
            app.split_editor("split", w, cx);
            app.close(app.active, w, cx);
            assert_eq!(app.routes.pending.len(), 1);
        })
        .unwrap();
    let mut two = client()
        .args(["--disable-extensions", "--wait", "src/second.txt"])
        .spawn()
        .unwrap();
    waiting(&mut two, 2, view, cx).await;
    assert!(one.try_wait().unwrap().is_none());
    owner
        .update_in(cx, |app, w, cx| {
            app.close(app.index(&second).unwrap(), w, cx)
        })
        .unwrap();
    assert!(exited(&mut two, cx).await);
    assert!(one.try_wait().unwrap().is_none());
    owner
        .update_in(cx, |app, w, cx| {
            app.close(app.index(&first).unwrap(), w, cx)
        })
        .unwrap();
    assert!(exited(&mut one, cx).await);
    view.read_with(cx, |app, cx| {
        assert_eq!(app.tabs.len(), 1);
        assert!(app.routes.pending.is_empty());
        assert!(app.tabs[app.active].dirty());
        assert_eq!(editor.read(cx).value().as_ref(), "unchanged draft");
        assert!(!app.trust.trusted && app.host.is_none() && app.disable_extensions);
    });
    assert_eq!(fs::read(file).unwrap(), before);
    eprintln!(
        "Verified independent routed --wait clients, dirty ownership, split tracking, goto, rejection and restricted mode."
    );
}
