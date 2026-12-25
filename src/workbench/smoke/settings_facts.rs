//! What VS Code says about its settings also counts on the page and in files:
//! numbers of your own, limits, empty numbers, and who may set what.
use super::*;
use gpui::AsyncApp;
use settings::{Page, Scope};

fn folders(root: &Path) -> [PathBuf; 2] {
    ["one", "two"].map(|name| root.with_file_name("facts").join(name))
}

pub(super) fn launch(root: &Path) -> Launch {
    let folders = folders(root);
    for folder in &folders {
        fs::create_dir_all(folder.join(".vscode")).unwrap();
        fs::write(folder.join("a.rs"), "fn main() {}\n").unwrap();
    }
    let own = json!({"editor.tabSize": 3, "workbench.tree.indent": 30, "window.zoomLevel": 2});
    fs::write(folders[0].join(".vscode/settings.json"), own.to_string()).unwrap();
    Launch {
        files: vec![folders[0].join("a.rs").into()],
        project: workspace::Project::open(folders.into()).unwrap(),
        disable_extensions: true,
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    fn page(app: &Workbench) -> &Page {
        let Some(Tab::Settings(page)) = app.tabs.get(app.active) else {
            panic!("no settings: {}", app.active)
        };
        page
    }
    let press = |cx: &mut AsyncApp, keys: &'static str| {
        for name in keys.split(' ') {
            key(cx, name);
            draw(cx, "");
        }
    };
    let search = |cx: &mut AsyncApp, query: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.show_settings(Some(query), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let input = page(app).input.clone();
                input.update(cx, |input, cx| input.replace_all(text, w, cx));
            })
            .unwrap();
        press(cx, "enter");
    };
    let user = |cx: &mut AsyncApp, key: &str| {
        view.read_with(cx, |app, _| app.settings.user.get(key).cloned())
    };
    let rows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| page(app).rows.len());

    // The file of a folder decides about its files, and not about the window.
    view.read_with(cx, |app, _| {
        let at = |folder: &Path, key| app.settings.at(Some(&folder.join("a.rs")), key, "rust");
        let [one, two] = folders(root);
        assert_eq!(at(&one, "editor.tabSize"), &json!(3));
        assert_eq!(at(&two, "editor.tabSize"), &Value::Null);
        assert_eq!(at(&one, "workbench.tree.indent"), &Value::Null);
        assert_eq!(at(&one, "window.zoomLevel"), &Value::Null);
    });

    // A number of your own, within the limits.
    search(cx, "@id:editor.tabSize");
    press(cx, "enter enter");
    write(cx, "0");
    view.read_with(cx, |app, _| {
        assert!(page(app).draft.is_some() && !page(app).notice.is_empty());
    });
    draw(cx, "settings-facts-limit");
    write(cx, "7");
    assert_eq!(user(cx, "editor.tabSize"), Some(json!(7)));

    // An empty one, where VS Code knows it.
    search(cx, "@id:search.maxResults");
    press(cx, "enter enter");
    write(cx, "500");
    assert_eq!(user(cx, "search.maxResults"), Some(json!(500)));
    press(cx, "enter");
    write(cx, "");
    assert_eq!(user(cx, "search.maxResults"), Some(Value::Null));

    // The editor for a kind of files is a text.
    search(cx, "@id:workbench.editorAssociations");
    press(cx, "enter enter a");
    write(cx, "*.svg");
    write(cx, "default");
    draw(cx, "settings-facts-table");
    press(cx, "cmd-enter");
    assert_eq!(
        user(cx, "workbench.editorAssociations"),
        Some(json!({"*.svg": "default"}))
    );

    // The page offers a folder what its file can have.
    search(cx, "@id:workbench.tree.indent");
    assert_eq!(rows(cx), 1);
    press(cx, "alt-right alt-right");
    let first = folders(root)[0].clone();
    view.read_with(cx, |app, _| {
        assert!(page(app).scope == Scope::Folder(first))
    });
    assert_eq!(rows(cx), 0);
    search(cx, "@id:editor.tabSize");
    assert_eq!(rows(cx), 1);

    println!(
        "Verified settings with the limits and scopes of VS Code: numbers of your own, an empty number, the editor for a kind of files, and what a folder can set."
    );
}
