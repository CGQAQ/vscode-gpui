//! The built-in extension for JavaScript and TypeScript: problems, hints,
//! lenses, whole calls, formatting and imports with their settings, and the
//! question about imports after a file moved.
use super::*;
use crate::host::StatusPart;
use gpui::AsyncApp;

const MATH: &str = "/** Adds two numbers. */
export function add(left: number, right: number) {
    return left + right;
}
";
const SHAPES: &str = "import { add } from './math';

export interface Shape {
    area(): number;
}
export class Box implements Shape {
    area() {
        return add(2, 3);
    }
}
export const total = add(1, 2);
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("shapes");
    fs::create_dir_all(&base).unwrap();
    let config = r#"{ "compilerOptions": { "strict": true, "jsx": "preserve" } }"#;
    fs::write(base.join("tsconfig.json"), config).unwrap();
    fs::write(base.join("math.ts"), MATH).unwrap();
    fs::write(base.join("shapes.ts"), SHAPES).unwrap();
    fs::write(base.join("draft.ts"), "").unwrap();
    Launch {
        files: vec![base.join("shapes.ts").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![],
    }
}

fn text(app: &Workbench) -> &str {
    app.tabs[app.active].doc().map_or("", |doc| &doc.text)
}

fn hints(app: &Workbench) -> Vec<String> {
    let editor = app.tabs[app.active].doc().unwrap().editor.entity_id();
    let shown = app.layers.shown_inlays.get(&editor);
    let label = |hint: &lsp_types::InlayHint| match &hint.label {
        lsp_types::InlayHintLabel::String(text) => text.clone(),
        lsp_types::InlayHintLabel::LabelParts(parts) => {
            parts.iter().map(|part| part.value.as_str()).collect()
        }
    };
    shown.map_or(vec![], |hints| hints.iter().map(label).collect())
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("shapes");
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, name: &str, source: &'static str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&path, None, w, cx));
                app.focus_editor(w, cx);
                let editor = app.tabs[app.active].doc().unwrap().editor.clone();
                editor.update(cx, |editor, cx| {
                    let end = editor.text().len();
                    editor.set_selected_range(0..end, cx);
                    editor.replace(source, w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };

    // The project is known as soon as its server has read it.
    wait_for!(|app: &Workbench, _: &App| {
        let items = app.language_status.items.iter();
        items
            .flat_map(|item| &item.parts)
            .any(|part| matches!(part, StatusPart::Text { text } if text == "tsconfig.json"))
    });
    assert!(view.read_with(cx, |app, _| hints(app).is_empty()));
    // The hints below show that the extension host has read all of these. An
    // old name of a setting works too.
    for (name, value) in [
        ("typescript.suggest.completeFunctionCalls", json!(true)),
        ("js/ts.format.semicolons", json!("insert")),
        ("js/ts.preferences.quoteStyle", json!("single")),
        ("js/ts.implementationsCodeLens.enabled", json!(true)),
        ("js/ts.referencesCodeLens.enabled", json!(true)),
        (
            "js/ts.inlayHints.functionLikeReturnTypes.enabled",
            json!(true),
        ),
        ("js/ts.inlayHints.parameterNames.enabled", json!("all")),
    ] {
        set(cx, name, value);
    }
    wait_for!(|app: &Workbench, _: &App| hints(app).len() == 5);
    wait_for!(|app: &Workbench, _: &App| app.lenses.has_title("1 implementation"));
    draw(cx, "typescript-hints");

    write(
        cx,
        "draft.ts",
        "function scale(size: number, by: number) { return size * by }\nsca",
    );
    key(cx, "ctrl-space");
    wait_for!(|app: &Workbench, _: &App| suggested(app).contains(&"scale"));
    draw(cx, "typescript-call");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| text(app).ends_with("\nscale(size, by)"));

    run(cx, "format");
    wait_for!(
        |app: &Workbench, _: &App| text(app).ends_with("{ return size * by; }\nscale(size, by);")
    );

    write(cx, "draft.ts", "export {};\nadd");
    wait_for!(|app: &Workbench, _: &App| (app.problems.iter())
        .any(|problem| problem.message.starts_with("Cannot find name 'add'")));
    draw(cx, "typescript-problem");
    run(cx, "editor.action.autoFix");
    wait_for!(|app: &Workbench, _: &App| text(app).starts_with("import { add } from './math';"));

    // Explorer moves a file. Imports follow after one question.
    let rename = |cx: &mut AsyncApp, from: &str, keys: &[&'static str]| {
        let from = base.join(from);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.edit_entry(from, false, true, w, cx))
            .unwrap();
        draw(cx, "");
        for name in keys {
            key(cx, name);
        }
    };
    cx.update(|cx| answers::expect(cx, "Update imports for 'sums.ts'?", "Always"));
    rename(cx, "math.ts", &["s", "u", "m", "s", "enter"]);
    wait_for!(|app: &Workbench, _: &App| text(app).starts_with("import { add } from './sums';"));
    assert!(cx.update(|cx| answers::done(cx)));
    wait_for!(|app: &Workbench, _: &App| app
        .settings
        .get("js/ts.updateImportsOnFileMove.enabled", "")
        == "always");
    draw(cx, "typescript-moved");
    rename(cx, "sums.ts", &["p", "l", "u", "s", "enter"]);
    wait_for!(|app: &Workbench, _: &App| text(app).starts_with("import { add } from './plus';"));
    let other = base.join("shapes.ts");
    wait_for!(|app: &Workbench, _: &App| (app.index(&other))
        .and_then(|ix| app.tabs[ix].doc())
        .is_some_and(|doc| doc.text.starts_with("import { add } from './plus';")));
    // The files that had no other changes are saved.
    wait_for!(|_: &Workbench, _: &App| fs::read_to_string(&other)
        .is_ok_and(|text| text == SHAPES.replace("./math", "./plus")));

    // Replaced settings are only listed where they are set.
    key(cx, "cmd-,");
    let list = |cx: &mut AsyncApp, query: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let Tab::Settings(page) = &app.tabs[app.active] else {
                    panic!("Settings did not open")
                };
                page.filter.update(cx, |s, cx| s.set_value(query, w, cx));
            })
            .unwrap();
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let Tab::Settings(page) = &app.tabs[app.active] else {
                panic!()
            };
            page.rows
                .iter()
                .map(|row| row.key.to_string())
                .collect::<Vec<_>>()
        })
    };
    let calls = list(cx, "completeFunctionCalls");
    assert_eq!(
        calls,
        [
            "js/ts.suggest.completeFunctionCalls",
            "typescript.suggest.completeFunctionCalls"
        ]
    );
    draw(cx, "typescript-settings");
    let paths = list(cx, "@ext:vscode.typescript-language-features suggest.paths");
    assert_eq!(paths, ["js/ts.suggest.paths"]);
    println!(
        "Verified hints, lenses, whole calls, formatting, quotes, moved imports and settings of the built-in TypeScript extension."
    );
}
