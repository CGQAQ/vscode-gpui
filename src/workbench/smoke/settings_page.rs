//! The Settings page with nothing but the keyboard.
use super::*;
use gpui::AsyncApp;
use settings::{Page, Scope};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("preferences");
    fs::create_dir_all(&base).unwrap();
    let file = base.join("a.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: true,
        files: vec![file.into()],
        extensions: vec![],
    }
}

fn page(app: &Workbench) -> &Page {
    let Some(Tab::Settings(page)) = app.tabs.get(app.active) else {
        panic!("no settings: {}", app.active)
    };
    page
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
    let press = |cx: &mut AsyncApp, keys: &'static str| {
        for name in keys.split(' ') {
            key(cx, name);
            draw(cx, "");
        }
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let query = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| page(app).filter.read(cx).value().to_string())
    };
    let offer = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let (items, at) = page(app).offers.as_ref()?.shown();
            Some(items[at].clone())
        })
    };
    // The part of the page that has the keyboard, and the selected setting.
    let place = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let page = page(app);
                let part = match () {
                    () if page.draft.is_some() => "value",
                    () if page.filter.focus_handle(cx).is_focused(w) => "search",
                    () if page.contents_focus.is_focused(w) => "categories",
                    () if page.focus.is_focused(w) => "list",
                    () => "nothing",
                };
                format!("{part} {}", page.selected)
            })
            .unwrap()
    };
    let chosen = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let page = page(app);
            page.rows[page.selected].key.clone()
        })
    };
    let user = |cx: &mut AsyncApp, key: &str| {
        view.read_with(cx, |app, _| app.settings.user.get(key).cloned())
    };

    press(cx, "cmd-,");
    assert_eq!(place(cx), "search 0");
    // The list, its first row, and the way back.
    press(cx, "down");
    assert_eq!(place(cx), "list 0");
    press(cx, "down down up up");
    assert_eq!(place(cx), "list 0");
    press(cx, "up");
    assert_eq!(place(cx), "search 0");
    press(cx, "enter pagedown");
    assert_eq!(place(cx), "list 5");
    press(cx, "left");
    assert_eq!(place(cx), "categories 5");
    press(cx, "enter escape escape");
    assert_eq!(place(cx), "search 5");
    press(cx, "tab cmd-f");
    assert_eq!(place(cx), "search 5");

    // Filters are offered while one is typed.
    press(cx, "@ f e t e r");
    assert_eq!(offer(cx).as_deref(), Some("@feature:terminal "));
    draw(cx, "settings-page-filters");
    press(cx, "enter");
    assert_eq!((query(cx), offer(cx)), ("@feature:terminal ".into(), None));
    assert!(chosen(cx).starts_with("terminal."), "{}", chosen(cx));
    press(cx, "escape");
    assert_eq!(query(cx), "");
    press(cx, "@ l a n g tab");
    assert_eq!(query(cx), "@lang:");
    press(cx, "r u s enter");
    assert_eq!(query(cx), "@lang:rust ");
    press(cx, "ctrl-space");
    assert_eq!(offer(cx).as_deref(), Some("@modified "));
    press(cx, "escape");
    assert_eq!((query(cx), offer(cx)), ("@lang:rust ".into(), None));
    press(cx, "escape");

    // One value, from the search to the file and back.
    press(cx, "@ i d enter e d i t o r . t a b s i z e");
    assert_eq!(query(cx), "@id:editor.tabsize");
    press(cx, "enter enter");
    assert_eq!(place(cx), "value 0");
    press(cx, "cmd-a 2 enter");
    assert_eq!(place(cx), "list 0");
    assert_eq!(user(cx, "editor.tabSize"), Some(json!(2)));
    // Its menu.
    press(cx, "shift-f9");
    let menus = menu_key_probe::opened();
    assert!(
        menus.iter().any(|(about, _)| about == "setting"),
        "{menus:?}"
    );
    draw(cx, "settings-page-menu");
    let copied = |cx: &mut AsyncApp| view.update(cx, |app, cx| app.clipboard_text(cx));
    run(cx, "settings.copySettingId");
    assert_eq!(copied(cx).as_deref(), Some("editor.tabSize"));
    run(cx, "settings.copySettingAsJSON");
    assert_eq!(copied(cx).as_deref(), Some("\"editor.tabSize\": 2"));
    // Escape goes one level up each time.
    press(cx, "enter escape");
    assert_eq!(place(cx), "list 0");
    press(cx, "escape escape");
    assert_eq!(place(cx), "search 0");
    wait_for!(|app: &Workbench, _: &App| app.searches.has("@id:editor.tabsize"));

    // The file has the cursor at the setting.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let filter = page(app).filter.clone();
            filter.update(cx, |field, cx| field.replace_all("editor.tabSize", w, cx));
        })
        .unwrap();
    draw(cx, "");
    run(cx, "settings.switchToJSON");
    view.read_with(cx, |app, cx| {
        let doc = app.tabs[app.active].doc().expect("settings.json");
        let state = doc.editor.read(cx);
        let rest = &doc.text[state.cursor()..];
        assert!(rest.starts_with("\"editor.tabSize\""), "{rest}");
    });
    press(cx, "cmd-,");

    // Reset, the scopes, and earlier searches.
    press(cx, "enter delete enter");
    assert_eq!(user(cx, "editor.tabSize"), None);
    run(cx, "settings.filterUntrusted");
    assert_eq!(query(cx), "@tag:requireTrustedWorkspace");
    let scope = |cx: &mut AsyncApp| view.read_with(cx, |app, _| page(app).scope.clone());
    assert!(scope(cx) == Scope::Workspace);
    draw(cx, "settings-page-untrusted");
    press(cx, "alt-left");
    assert!(scope(cx) == Scope::User);
    run(cx, "settings.filterByOnline");
    assert_eq!(query(cx), "@tag:usesOnlineServices");
    assert!(chosen(cx).starts_with("extensions."), "{}", chosen(cx));
    wait_for!(|app: &Workbench, _: &App| app.searches.has("@tag:usesOnlineServices"));
    press(cx, "up");
    let older = query(cx);
    assert!(
        !older.is_empty() && older != "@tag:usesOnlineServices",
        "{older}"
    );
    press(cx, "down");
    assert_eq!(query(cx), "@tag:usesOnlineServices");
    assert!(place(cx).starts_with("search"));
    press(cx, "down");
    assert!(place(cx).starts_with("list"));

    println!(
        "Verified the Settings page without a mouse: search, filters from a list, earlier searches, categories, the menu of a setting, copies, reset, scopes and the JSON file."
    );
}
