//! Projects of the built-in extension for JavaScript and TypeScript: its
//! states, its commands, a TypeScript of the workspace and its tasks.
use super::*;
use crate::host::StatusPart;
use gpui::AsyncApp;

const VIEW: &str = "import { size } from './size';\nexport const count: number = size;\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("parts");
    let modules = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/node_modules/typescript");
    let lib = modules.join("lib").to_string_lossy().replace('\\', "/");
    let write = |name: &str, text: String| {
        let path = base.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let config = r#"{
    "compilerOptions": { "strict": true, "noEmit": true, "types": [] },
    "files": ["view.ts", "closed.ts"]
}
"#;
    write("tsconfig.json", config.into());
    write("view.ts", VIEW.into());
    write("closed.ts", VIEW.into());
    write("size.ts", "export const size = 'large';\n".into());
    write("tag.tsx", "const view = <main".into());
    // A TypeScript of the workspace with a version of its own.
    let package = json!({"name":"typescript","version":"5.8.2"});
    write("node_modules/typescript/package.json", package.to_string());
    write(
        "node_modules/typescript/lib/tsserver.js",
        format!("require('{lib}/tsserver.js');"),
    );
    write(
        "node_modules/.bin/tsc.cmd",
        format!("@node \"{lib}/tsc.js\" %*\r\n"),
    );
    write(
        "node_modules/.bin/tsc",
        format!("#!/bin/sh\nexec node \"{lib}/tsc.js\" \"$@\"\n"),
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let path = base.join("node_modules/.bin/tsc");
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    // The one with the view of references isn't there, only its setting.
    let setting =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/references-setting-fixture");
    Launch {
        files: vec![base.join("view.ts").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![setting],
    }
}

fn status(app: &Workbench, wanted: &str) -> bool {
    let mut parts = app
        .language_told()
        .items
        .iter()
        .flat_map(|item| &item.parts);
    parts.any(|part| matches!(part, StatusPart::Text { text } if text == wanted))
}

/// The files that use a text as a number.
fn wrong(app: &Workbench) -> Vec<String> {
    let text = "not assignable to type 'number'";
    let problems = app.problems.iter().filter(|p| p.message.contains(text));
    let mut names: Vec<_> = problems.map(|p| name(&p.path)).collect();
    names.sort();
    names
}

/// The entries of a question of the extension.
fn entries(app: &Workbench) -> Vec<&host::PickItem> {
    match &app.picker {
        Some(Picker::Extension { items, .. }) => items.iter().flatten().collect(),
        _ => vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("parts");
    let run = |cx: &mut AsyncApp, id: &str| {
        view.read_with(cx, |app, _| app.execute(id));
    };
    // Choose an entry of a list by its name.
    let choose = |cx: &mut AsyncApp, name: &'static str, picture: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.query
                    .update(cx, |input, cx| input.set_value(name, w, cx));
                app.filter(cx);
            })
            .unwrap();
        draw(cx, picture);
        key(cx, "enter");
    };

    wait_for!(|app: &Workbench, _: &App| status(app, "tsconfig.json") && status(app, "5.9.3"));
    wait_for!(|app: &Workbench, _: &App| wrong(app) == ["view.ts"]);
    draw(cx, "");
    let at = view.read_with(cx, |app, _| app.language_told().indicator.unwrap());
    click(cx, at.x.into(), at.y.into());
    draw(cx, "typescript-status");
    key(cx, "escape");

    // Code of the workspace runs after someone chose it.
    run(cx, "typescript.selectTypeScriptVersion");
    wait_for!(|app: &Workbench, _: &App| entries(app).len() > 1);
    draw(cx, "typescript-version");
    choose(cx, "Use Workspace Version", "");
    wait_for!(|app: &Workbench, _: &App| status(app, "5.8.2") && wrong(app) == ["view.ts"]);
    key(cx, "cmd-shift-p");
    wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Commands)));
    choose(cx, "TypeScript: Restart TS Server", "typescript-commands");
    // The old server takes its problems with it.
    wait_for!(|app: &Workbench, _: &App| wrong(app).is_empty());
    wait_for!(|app: &Workbench, _: &App| wrong(app) == ["view.ts"]);

    // The places that use a file, in the same view as references.
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&path, None, w, cx));
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    open(cx, "size.ts");
    run(cx, "typescript.findAllFileReferences");
    wait_for!(|app: &Workbench, _: &App| {
        let mut trees = app.trees.iter();
        trees.any(|(tree, _)| app.tree_message_text(&tree.id) == "2 results in 2 files")
    });
    draw(cx, "");
    draw(cx, "typescript-file-references");

    // A tag closes as soon as its first half is complete.
    open(cx, "tag.tsx");
    key(cx, "ctrl-end");
    key(cx, ">");
    wait_for!(|app: &Workbench, _: &App| app.tabs[app.active]
        .doc()
        .is_some_and(|doc| doc.text == "const view = <main></main>"));

    open(cx, "view.ts");
    run(cx, "typescript.goToProjectConfig");
    let config = base.join("tsconfig.json");
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(config.as_path()));

    // The project can be built with a task that nobody had to write.
    run(cx, "workbench.action.tasks.runTask");
    wait_for!(|app: &Workbench, _: &App| entries(app).len() > 1);
    choose(cx, "typescript", "");
    let build = "tsc: build - tsconfig.json";
    wait_for!(|app: &Workbench, _: &App| entries(app).iter().any(|item| item.label == build));
    draw(cx, "typescript-tasks");
    choose(cx, build, "");
    wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
    view.update(cx, |app, cx| {
        app.answer_task(app.tasks.reviewing().unwrap(), true, cx)
    });
    // The compiler tells about the closed file, and the server about the other.
    wait_for!(
        |app: &Workbench, _: &App| !app.tasks.busy() && wrong(app) == ["closed.ts", "view.ts"]
    );
    draw(cx, "typescript-build");
    println!(
        "Verified the project, version, references, tags, configuration and build task of the built-in TypeScript extension."
    );
}
