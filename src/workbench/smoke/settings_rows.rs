//! Settings that only the file had once, and what they do when they are set
//! on the page.
use super::*;
use gpui::AsyncApp;
use settings::Page;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("rows");
    fs::create_dir_all(&base).unwrap();
    let file = base.join("a.token");
    fs::write(&file, "fn main() {}\n").unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: true,
        files: vec![file.into()],
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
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
    // Open the only setting that is found.
    let edit = |cx: &mut AsyncApp, query: &'static str| {
        search(cx, query);
        press(cx, "enter enter");
        view.read_with(cx, |app, _| {
            let page = page(app);
            assert_eq!(page.rows.len(), 1, "{query}");
            assert!(page.draft.is_some(), "{query}: {}", page.notice);
        });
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
    let language = |cx: &mut AsyncApp, ix: usize| {
        view.read_with(cx, |app, _| {
            app.tabs[ix].text().map(|doc| doc.language().to_owned())
        })
    };
    let title = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.tab_name(0));

    // A table: a pattern for file names, and their language.
    assert_eq!(language(cx, 0).as_deref(), Some("plaintext"));
    edit(cx, "@id:files.associations");
    press(cx, "a");
    write(cx, "*.token");
    write(cx, "rust");
    draw(cx, "settings-rows-table");
    press(cx, "cmd-enter");
    assert_eq!(
        user(cx, "files.associations"),
        Some(json!({"*.token": "rust"}))
    );
    wait_for!(|app: &Workbench, _: &App| app.tabs[0]
        .text()
        .is_some_and(|doc| doc.language() == "rust"));

    // Names for tabs.
    assert_eq!(title(cx), "a.token");
    edit(cx, "@id:workbench.editor.customLabels.patterns");
    press(cx, "a");
    write(cx, "**/*.token");
    write(cx, "Key ${filename}");
    press(cx, "cmd-enter");
    assert_eq!(title(cx), "Key a");

    // A list.
    edit(cx, "@id:http.noProxy");
    press(cx, "a");
    write(cx, "localhost");
    press(cx, "cmd-enter");
    assert_eq!(user(cx, "http.noProxy"), Some(json!(["localhost"])));

    // New files have the language of the editor in front.
    edit(cx, "@id:files.defaultLanguage");
    write(cx, "${activeEditorLanguage}");
    let new_file = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.activate(0, w, cx);
                app.new_file(w, cx);
                app.active
            })
            .unwrap()
    };
    let ix = new_file(cx);
    assert_eq!(language(cx, ix).as_deref(), Some("rust"));
    edit(cx, "@id:files.defaultLanguage");
    write(cx, "no-such-language");
    let ix = new_file(cx);
    assert_eq!(language(cx, ix).as_deref(), Some("plaintext"));

    // A choice says what each of its values does.
    edit(cx, "@id:editor.occurrencesHighlight");
    press(cx, "down");
    draw(cx, "settings-rows-choice");
    press(cx, "enter");
    assert_eq!(
        user(cx, "editor.occurrencesHighlight"),
        Some(json!("multiFile"))
    );
    search(cx, "http");
    draw(cx, "settings-rows-http");

    println!(
        "Verified settings that only the file had: tables for languages and names of tabs, a list, the language of new files, and choices with their explanations."
    );
}
