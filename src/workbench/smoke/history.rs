use super::*;

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    file: &Path,
    cx: &mut gpui::AsyncApp,
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
) {
    cx.update(modal::install);
    let original = fs::read_to_string(file).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.host.is_none() && app.active_path() == Some(file));
            let ix = app.active;
            app.tabs[ix].editor().unwrap().update(cx, |editor, cx| {
                editor.replace_all("second version\n", w, cx)
            });
            app.changed(ix, w, cx);
            app.save(ix, None, w, cx).unwrap();
        })
        .unwrap();
    assert_eq!(fs::read_to_string(file).unwrap(), "second version\n");

    let command = |cx: &mut gpui::AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    for deleted in [false, true] {
        if deleted {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.close(app.active, w, cx))
                .unwrap();
            fs::remove_file(file).unwrap();
        }
        command(cx, local_history::FIND);
        wait_until!(view, cx, |app: &Workbench, _: &App| matches!(
            app.picker,
            Some(Picker::LocalHistory(_))
        ) && app.choices.len()
            == 2
            && app.choices[1].detail.contains("Before save"));
        if !deleted {
            key(cx, "down");
        }
        key(cx, "enter");
        wait_until!(
            view,
            cx,
            |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
            Some(Tab::Diff(editor, _)) if editor.history.as_ref().is_some_and(|r| r.exists() != deleted)
                && editor.local_document().is_none())
        );
        if deleted {
            assert!(!file.exists());
        } else {
            assert_eq!(fs::read_to_string(file).unwrap(), "second version\n");
        }
        command(cx, local_history::RESTORE);
        let expected = if deleted {
            "second version\n"
        } else {
            &original
        };
        wait_until!(view, cx, |app: &Workbench, _: &App| {
            app.active_path() == Some(file)
                && app.tabs[app.active]
                    .doc()
                    .is_some_and(|doc| doc.text.as_ref() == expected && !doc.dirty())
        });
        assert_eq!(fs::read_to_string(file).unwrap(), expected);
    }
    command(cx, local_history::CLEAR);
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|s| s == "Deleted local history for this workspace."));
    assert_eq!(fs::read_to_string(file).unwrap(), "second version\n");
    command(cx, local_history::FIND);
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|s| s.starts_with("No local history yet.")));
    println!(
        "Verified local history review, edited and deleted file recovery and confirmed history removal."
    );
}
