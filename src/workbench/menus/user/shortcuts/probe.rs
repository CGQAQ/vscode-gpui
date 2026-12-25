//! A keyboard-only walk through the actual workbench interceptor. Always write
//! inside this run's disposable directory, independent of the caller's profile.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::*;
use gpui::AsyncApp;
use std::{fs, sync::OnceLock};

pub(in crate::workbench) static PROFILE: OnceLock<PathBuf> = OnceLock::new();

impl Page {
    /// What the page waits for.
    pub(in crate::workbench) fn state(&self, cx: &App) -> String {
        match &self.mode {
            Mode::Browse => "browse".into(),
            Mode::Listen => "listen".into(),
            Mode::Capture { add: true } => "add".into(),
            Mode::Capture { .. } => "change".into(),
            Mode::Review(_) => "review".into(),
            Mode::When(when) => {
                let offers = when.offers.as_ref().map(|offers| {
                    let (items, selected) = offers.shown();
                    format!(" > {}", items[selected])
                });
                format!("when {}{}", when.text(cx), offers.unwrap_or_default())
            }
        }
    }

    /// The keys, the command, the condition and the source of each row.
    pub(in crate::workbench) fn lines(&self, cx: &App) -> Vec<String> {
        let os = cx.platform_info().os;
        let line = |row: &Row| {
            let keys = key_text(&row.strokes, os);
            let line = [&*keys, &*row.id, &*row.when, &*row.source].join(" ");
            line.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        self.filtered.iter().map(|&i| line(&self.rows[i])).collect()
    }
}

pub(in crate::workbench) fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let path = PROFILE.get().unwrap().join("keybindings.json");
    assert!(!path.exists());
    let original = view.read_with(cx, |app, _| app.active_wraps());
    let open = |cx: &mut AsyncApp| {
        key(cx, "cmd-k");
        key(cx, "cmd-s");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let Tab::Shortcuts(page) = &app.tabs[app.active] else {
                    panic!("Missing Keyboard Shortcuts tab")
                };
                page.query
                    .update(cx, |field, cx| field.replace_all("@command:wrap", w, cx));
            })
            .unwrap();
        key(cx, "down");
    };
    let review = |cx: &mut AsyncApp| {
        key(cx, "enter");
        key(cx, "cmd-k");
        key(cx, "cmd-t");
        key(cx, "enter");
        view.read_with(cx, |app, _| {
            let Tab::Shortcuts(page) = &app.tabs[app.active] else {
                panic!()
            };
            assert!(app.picker.is_none());
            assert!(
                matches!(page.mode, Mode::Review(Edit::Assign(_))),
                "{}",
                &page.notice
            );
            assert!(
                page.rows
                    .iter()
                    .any(|r| r.id == "theme" && r.conflict(&page.draft) == Some("Same shortcut"))
            );
            assert_eq!(page.target().unwrap().id, "wrap");
        });
    };
    open(cx);
    draw(cx, "keyboard-shortcuts");
    review(cx);
    draw(cx, "shortcut-review");
    key(cx, "escape");
    assert!(!path.exists());

    // A new file appearing between capture and apply must survive untouched.
    review(cx);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[\n// external edit\n]\n").unwrap();
    key(cx, "cmd-enter");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "[\n// external edit\n]\n"
    );
    key(cx, "escape");
    key(cx, "f5");
    review(cx);
    key(cx, "cmd-enter");
    let profile = Profile::read(path.clone()).unwrap();
    let command = "editor.action.toggleWordWrap";
    assert_eq!(profile.entries[0]["command"], command);
    assert_eq!(profile.entries[1]["command"], format!("-{command}"));
    key(cx, "cmd-w");
    key(cx, "cmd-k");
    key(cx, "cmd-t");
    view.read_with(cx, |app, _| {
        assert!(app.picker.is_none());
        assert_ne!(app.active_wraps(), original);
    });
    open(cx);
    key(cx, "shift-delete");
    key(cx, "cmd-enter");
    assert!(Profile::read(path.clone()).unwrap().entries.is_empty());
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("// external edit")
    );

    // A keyboard reports this as a quote without Shift. Save the physical key.
    key(cx, "enter");
    key(cx, "cmd-shift-'");
    key(cx, "enter");
    key(cx, "cmd-enter");
    let quote = if cfg!(target_os = "macos") {
        "shift+cmd+'"
    } else {
        "ctrl+shift+'"
    };
    let profile = Profile::read(path.clone()).unwrap();
    assert_eq!(profile.entries[0]["command"], command);
    assert_eq!(profile.entries[0]["key"], quote);
    key(cx, "cmd-w");
    for toggled in [original, original.map(|on| !on)] {
        key(cx, "cmd-shift-'");
        view.read_with(cx, |app, _| assert_eq!(app.active_wraps(), toggled));
    }
    open(cx);
    key(cx, "shift-delete");
    key(cx, "cmd-enter");
    assert!(Profile::read(path.clone()).unwrap().entries.is_empty());
    key(cx, "cmd-w");
    key(cx, "alt-z");
    view.read_with(cx, |app, _| assert_eq!(app.active_wraps(), original));
    println!(
        "Verified keyboard capture, conflict review, cancellation, stale write protection, immediate chord dispatch and reset."
    );
}
