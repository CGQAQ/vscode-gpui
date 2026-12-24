//! The name of the editor beside the breadcrumbs, and what it offers.
use super::*;
use crate::workbench::editor_types::ChooseEditor;
use gpui::AsyncApp;

const NOTES: &str = "kinds.notes";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("kinds");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("list.notes"), "one\ntwo\n").unwrap();
    fs::write(base.join("other.notes"), "three\n").unwrap();
    fs::write(base.join("plain.txt"), "text\n").unwrap();
    fs::write(
        base.join("drawing.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="90" height="60"><rect width="90" height="60" fill="#c33"/></svg>"##,
    )
    .unwrap();
    let extension = root.with_file_name("kinds-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"kinds","displayName":"Note Tools","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs",
        "contributes":{"customEditors":[{"viewType":"kinds.notes","displayName":"Note View",
            "selector":[{"filenamePattern":"*.notes"}],"priority":"option"}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { window } = require('vscode');
exports.activate = context => context.subscriptions.push(window.registerCustomEditorProvider('kinds.notes', {
  resolveCustomTextEditor(document, panel) { panel.webview.html = '<p>' + document.getText() + '</p>'; },
}));
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("list.notes").into()],
        extensions: vec![extension],
    }
}

/// What the name says, and the kind of the active tab.
fn shown(app: &Workbench) -> (Option<String>, &'static str) {
    let kind = match app.tabs.get(app.active) {
        Some(Tab::Doc(_)) => "text",
        Some(Tab::Image(_)) => "picture",
        Some(Tab::Custom(_)) => "custom",
        _ => "other",
    };
    let choice = app.editor_choice(app.active);
    (choice.map(|choice| choice.label().to_owned()), kind)
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = workspace::canonicalize(root.with_file_name("kinds")).unwrap();
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let choose = |cx: &mut AsyncApp, id: &str, always: bool| {
        let id = id.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.choose_editor_type(&ChooseEditor { id, always }, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let is = |name: &'static str, kind: &'static str| {
        move |app: &Workbench, _: &App| shown(app) == (Some(name.to_owned()), kind)
    };

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.kinds"));
    open(cx, "list.notes");
    wait_for!(is("Text Editor", "text"));
    draw(cx, "editor-kind-text");
    // Files with one editor don't show it.
    open(cx, "plain.txt");
    view.read_with(cx, |app, _| assert_eq!(shown(app), (None, "text")));

    // Another editor for this file only.
    open(cx, "list.notes");
    choose(cx, NOTES, false);
    wait_for!(is("Note View - Note Tools", "custom"));
    draw(cx, "editor-kind-custom");
    choose(cx, "default", false);
    wait_for!(is("Text Editor", "text"));

    // For all files like this one.
    choose(cx, NOTES, true);
    wait_for!(is("Note View - Note Tools", "custom"));
    view.read_with(cx, |app, _| {
        assert_eq!(
            app.settings.user["workbench.editorAssociations"],
            json!({"*.notes": NOTES})
        );
    });
    open(cx, "other.notes");
    wait_for!(is("Note View - Note Tools", "custom"));
    choose(cx, "default", true);
    wait_for!(is("Text Editor", "text"));

    // A picture that is also a text.
    open(cx, "drawing.svg");
    wait_for!(is("Image Preview", "picture"));
    draw(cx, "editor-kind-picture");
    choose(cx, "default", false);
    wait_for!(is("Text Editor", "text"));

    // Settings hide an editor, or the name.
    open(cx, "other.notes");
    set(cx, "workbench.editor.hiddenEditorTypes", json!([NOTES]));
    view.read_with(cx, |app, _| assert_eq!(shown(app), (None, "text")));
    set(cx, "workbench.editor.hiddenEditorTypes", json!([]));
    wait_for!(is("Text Editor", "text"));
    set(cx, "breadcrumbs.showEditorType", json!(false));
    view.read_with(cx, |app, _| assert_eq!(shown(app), (None, "text")));

    println!(
        "Verified the name of the editor beside the breadcrumbs: other editors for a file, for all files like it, pictures, and hidden editors."
    );
}
