//! Exercise argument parsing, real editor selection and a local diff without
//! activating extensions or accepting workspace trust.
use super::*;

fn restricted(launch: &Launch) {
    let marker = launch.project.profile().unwrap().with_extension("trust");
    fs::create_dir_all(marker.parent().unwrap()).unwrap();
    fs::write(marker, b"restricted-v1\n").unwrap();
}

pub(super) fn navigation(root: &Path, file: &Path) -> Launch {
    let target = root.join("jump here.rs");
    fs::write(&target, "first\r\nλ😀!\r\n").unwrap();
    let launch = Launch::from_args([
        "--disable-extensions".into(),
        "-g".into(),
        file.as_os_str().to_owned(),
        format!("{}:2:4", target.display()).into(),
    ])
    .unwrap();
    restricted(&launch);
    launch
}

pub(super) async fn exercise(view: &Entity<Workbench>, root: &Path, cx: &mut gpui::AsyncApp) {
    view.read_with(cx, |app, cx| {
        assert!(app.host.is_none() && !app.trust.trusted && app.disable_extensions);
        assert_eq!(app.tabs.len(), 2);
        assert!((0..2).all(|ix| !app.groups.is_preview(ix) && !app.tabs[ix].dirty()));
        assert_eq!(app.active_path(), Some(root.join("jump here.rs").as_path()));
        let editor = app.tabs[app.active].editor().unwrap().read(cx);
        let cursor = "first\nλ😀".len();
        assert_eq!(editor.selected_range(), cursor..cursor);
    });

    let folder = root.join("comparison");
    fs::create_dir(&folder).unwrap();
    let left = folder.join("old #1.txt");
    let right = root.join("new #2.txt");
    let before = b"before\n";
    let after = "\u{feff}after λ\r\n";
    fs::write(&left, before).unwrap();
    fs::write(&right, after).unwrap();
    let launch = Launch::from_args([
        "--diff".into(),
        left.clone().into_os_string(),
        right.clone().into_os_string(),
        "--disable-extensions".into(),
    ])
    .unwrap();
    restricted(&launch);
    let opened = cx.update(|cx| {
        let options = WindowOptions {
            show: cfg!(windows),
            focus: false,
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |w, cx| {
            cx.new(|cx| Workbench::new(launch, w, cx))
        })
    });
    let (_, comparison) = opened.await.unwrap();
    wait_until!(comparison, cx, |app: &Workbench, _: &App| app
        .diff_uri()
        .is_some());
    comparison.read_with(cx, |app, _| {
        assert!(app.host.is_none() && !app.trust.trusted && app.disable_extensions);
        assert_eq!(app.groups.indices(0).len(), 1);
        assert!(!app.groups.is_preview(app.active) && !app.tabs[app.active].dirty());
        let Some(Tab::Diff(editor, _)) = app.front_tab() else {
            panic!("Expected a native comparison");
        };
        assert_eq!(
            editor.original,
            url::Url::from_file_path(&left).unwrap().as_str()
        );
        assert_eq!(
            editor.modified,
            url::Url::from_file_path(&right).unwrap().as_str()
        );
        assert!(editor.encoding.bom);
        let text = editor.local_document().unwrap();
        assert_eq!(text.replace("\r\n", "\n"), "after λ\n");
        app.finish_session(true).unwrap();
    });
    assert_eq!(fs::read(left).unwrap(), before);
    assert_eq!(fs::read(right).unwrap(), after.as_bytes());
    println!("Verified CLI navigation and local comparison in Restricted Mode.");
}
