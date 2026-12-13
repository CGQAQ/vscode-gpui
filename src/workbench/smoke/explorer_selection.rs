//! Real tree clicks, keystrokes and extension file participants in two roots.
use super::*;
use gpui::{AsyncApp, Modifiers};

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let target = root.with_file_name("Second root");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("notes.txt"), "keep").unwrap();
    fs::write(root.join("other.txt"), "other").unwrap();
    let extension = root.with_file_name("selection-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"selection","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"]
    }"#,
    )
    .unwrap();
    fs::write(extension.join("extension.cjs"), r#"
const { workspace, window, WorkspaceEdit, Position } = require('vscode');
exports.activate = context => {
  const report = text => window.showInformationMessage(text);
  const name = uri => uri.path.split('/').pop();
  context.subscriptions.push(
    workspace.onWillCreateFiles(e => report('will create ' + e.files.map(name).join(','))),
    workspace.onDidCreateFiles(e => report('did create ' + e.files.map(name).join(','))),
    workspace.onWillRenameFiles(e => {
      const edit = new WorkspaceEdit();
      edit.insert(e.files[0].oldUri, new Position(0, 0), 'participant ');
      e.waitUntil(Promise.resolve(edit));
    }),
    workspace.onDidRenameFiles(e => {
      const pairs = e.files.map(f => name(f.oldUri) + '>' + name(f.newUri));
      report('did move ' + pairs.join(',') + ' tab ' + name(window.tabGroups.activeTabGroup.activeTab.input.uri));
    }),
  );
  report('selection ready');
};
"#).unwrap();
    Launch {
        project: workspace::Project::open(vec![root.to_owned(), target]).unwrap(),
        disable_extensions: false,
        files: vec![file.to_owned().into()],
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
) {
    let notes = root.join("notes.txt");
    let other = root.join("other.txt");
    let target = root.with_file_name("Second root");
    let original = fs::read(&notes).unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|s| s == "selection ready"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let ix = app.index(&notes).unwrap();
            app.tabs[ix]
                .editor()
                .unwrap()
                .update(cx, |editor, cx| editor.replace_all("unsaved", w, cx));
            app.changed(ix, w, cx);
        })
        .unwrap();
    key(cx, "cmd-shift-e");
    draw(cx, "");
    let row = |cx: &mut AsyncApp, path: &Path| {
        view.read_with(cx, |app, _| {
            let ix = app
                .workspace
                .rows()
                .iter()
                .position(|entry| entry.path == path)
                .unwrap();
            let scroll = app.tree_scroll.0.borrow();
            let origin = scroll.base_handle.bounds().origin;
            (
                f32::from(origin.x) + 65.,
                f32::from(origin.y + scroll.base_handle.offset().y) + ix as f32 * 22. + 11.,
            )
        })
    };
    let select = |cx: &mut AsyncApp, path: &Path, mods| {
        let (x, y) = row(cx, path);
        click(cx, x, y, 1, mods);
    };
    let selected = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| app.explorer.selection.visible(&app.workspace))
    };
    let toggle = Modifiers {
        platform: cfg!(target_os = "macos"),
        control: !cfg!(target_os = "macos"),
        ..Default::default()
    };
    select(cx, &notes, Modifiers::none());
    select(cx, &other, toggle);
    assert_eq!(selected(cx), [notes.clone(), other.clone()]);
    select(cx, &other, toggle);
    assert_eq!(selected(cx), std::slice::from_ref(&notes));
    key(cx, "up");
    key(cx, "shift-down");
    assert_eq!(selected(cx), [notes.clone(), other.clone()]);
    key(cx, "cmd-c");
    key(cx, "end"); // on Second root/notes.txt, paste into its parent
    key(cx, "cmd-v");
    draw(cx, "explorer-selection-review");
    view.read_with(cx, |app, _| {
        assert!(matches!(app.picker, Some(Picker::Transfer(_))));
        assert!(app.choices[0].title.starts_with("Copy 2 items"));
        assert!(
            app.choices
                .iter()
                .any(|choice| choice.title == "Keep both · notes copy.txt")
        );
    });
    key(cx, "escape");
    assert_eq!(target.read_dir().unwrap().count(), 1);
    key(cx, "cmd-v");
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|s| s == "did create notes copy.txt,other.txt"));
    view.read_with(cx, |app, _| {
        assert_eq!(
            app.output
                .iter()
                .filter(|s| s.starts_with("will create "))
                .count(),
            1
        );
        assert!(app.tabs[app.index(&notes).unwrap()].dirty());
    });
    assert_eq!(fs::read(target.join("notes copy.txt")).unwrap(), original);
    assert_eq!(
        fs::read_to_string(target.join("other.txt")).unwrap(),
        "other"
    );
    draw(cx, "");
    select(cx, &notes, Modifiers::none());
    select(
        cx,
        &other,
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(selected(cx), [notes.clone(), other.clone()]);
    key(cx, "cmd-x");
    key(cx, "end");
    let move_files = |cx: &mut AsyncApp| {
        key(cx, "cmd-v");
        view.read_with(cx, |app, _| {
            assert!(app.choices[0].title.starts_with("Move 2 items"))
        });
        key(cx, "enter");
    };
    let reviewing = |app: &Workbench, _: &App| {
        matches!(app.picker, Some(Picker::Extension { .. }))
            && app
                .choices
                .iter()
                .any(|choice| choice.title == "Apply Additional Edits")
    };
    move_files(cx);
    wait_until!(view, cx, reviewing);
    key(cx, "escape");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.explorer.busy());
    assert!(notes.exists() && other.exists());
    assert_eq!(target.read_dir().unwrap().count(), 3);
    key(cx, "cmd-shift-e");
    key(cx, "end");
    move_files(cx);
    wait_until!(view, cx, reviewing);
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.output.iter().any(|s| {
            s == "did move notes.txt>notes copy 2.txt,other.txt>other copy.txt tab notes copy 2.txt"
        })
    });
    assert!(!notes.exists() && !other.exists());
    let moved = target.join("notes copy 2.txt");
    assert_eq!(fs::read(&moved).unwrap(), original);
    assert_eq!(
        fs::read_to_string(target.join("notes.txt")).unwrap(),
        "keep"
    );
    assert_eq!(
        fs::read_to_string(target.join("other copy.txt")).unwrap(),
        "other"
    );
    view.read_with(cx, |app, _| {
        let doc = app.tabs[app.index(&moved).unwrap()].doc().unwrap();
        assert!(doc.dirty() && doc.text.as_ref() == "participant unsaved");
        assert!(app.index(&notes).is_none() && app.explorer.clipboard.is_none());
    });
    assert_eq!(selected(cx), [moved.clone(), target.join("other copy.txt")]);
    draw(cx, "explorer-selection-moved");
    let (x, y) = row(cx, &moved);
    let (tx, ty) = row(cx, root);
    drag(cx, x, y, tx, ty);
    view.read_with(cx, |app, _| {
        assert!(matches!(app.picker, Some(Picker::Transfer(_))));
        assert!(app.choices[0].title.starts_with("Move 2 items"));
    });
    key(cx, "escape");
    assert!(!root.join("notes copy 2.txt").exists());
    println!(
        "Verified Explorer multi-selection, collision review, cancellation, staged copies, moves, dirty editors, batch events and folder drops."
    );
}
