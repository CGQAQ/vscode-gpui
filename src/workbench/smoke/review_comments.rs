use super::*;
use comment_threads::Action;
use gpui::AsyncApp;

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("test.review-comments-fixture"));
    let editor = view.read_with(cx, |a, _| {
        a.execute("review.seed");
        a.tabs[a.active].editor().unwrap().clone()
    });
    wait_until!(view, cx, |a: &Workbench, _: &App| {
        let data = &a.comments.data;
        data.controllers.iter().any(|c| !c.ranges.is_empty())
            && data
                .threads
                .first()
                .is_some_and(|t| t.expanded && t.label.as_deref() == Some("Check this line"))
    });
    let (thread, note) = view.read_with(cx, |a, _| {
        let t = &a.comments.data.threads[0];
        (t.key(), t.comments[0].id)
    });
    let gutter = |cx: &mut AsyncApp, line| {
        draw(cx, "");
        let (x, y) = editor.read_with(cx, |state, _| {
            let bounds = state.row_bounds(line).unwrap();
            (
                state.input_bounds().left() - px(9.),
                bounds.top() + state.line_height().unwrap() / 2.,
            )
        });
        click(cx, f32::from(x), f32::from(y));
    };
    let action = |cx: &mut AsyncApp, comment, action| {
        view.downgrade()
            .update_in(cx, |a, window, cx| {
                let revision = a.comments.data.threads[0].revision;
                a.review_action(thread, revision, comment, action, window, cx);
            })
            .unwrap();
    };
    let submit =
        |cx: &mut AsyncApp, target: (u64, u64), comment: Option<u64>, text: &'static str| {
            let input = view.read_with(cx, |a, _| {
                a.comments.forms[&(target.0, target.1, comment)].clone()
            });
            draw(cx, "");
            if comment.is_some() {
                key(cx, "cmd-a");
            }
            key(cx, text);
            assert_eq!(input.read_with(cx, |s, _| s.value().to_string()), text);
            key(cx, "cmd-enter");
        };

    // Hit both states of the discussion glyph. The extension then explicitly
    // focuses the reply input and receives the original thread object.
    draw(cx, "review-comments");
    let found = screen_reader_probe::read(view, cx, &draw).await;
    found.find("Group", "Check this line, 1 comment");
    assert_eq!(found.find("List", "Comments")["size_of_set"], 1);
    found.find("Button", "Show Comments, line 2");
    // The heading has icons with names instead of words.
    for name in ["Resolve", "Edit", "Collapse"] {
        found.find("Button", name);
    }
    view.read_with(cx, |a, _| {
        let icon = |c: &host::review_comments::Command| c.icon_id.clone().unwrap();
        let t = &a.comments.data.threads[0];
        assert_eq!(icon(&t.actions[0]), "check");
        assert_eq!(icon(&t.comments[0].actions[0]), "edit");
    });
    found.find("Button", "Agree 1");
    gutter(cx, 1);
    wait_until!(view, cx, |a: &Workbench, cx: &App| {
        !a.comments.data.threads[0].expanded && a.comment_blocks(&editor, cx).is_empty()
    });
    gutter(cx, 1);
    wait_until!(view, cx, |a: &Workbench, cx: &App| {
        a.comments.data.threads[0].expanded && !a.comment_blocks(&editor, cx).is_empty()
    });
    view.read_with(cx, |a, _| a.execute("review.hide"));
    wait_until!(view, cx, |a: &Workbench, _: &App| {
        !a.comments.data.threads[0].expanded
    });
    view.read_with(cx, |a, _| a.execute("review.reveal"));
    wait_until!(view, cx, |a: &Workbench, _: &App| {
        a.comments.data.threads[0].expanded
            && a.comments.focused == Some(thread)
            && a.comments.forms.contains_key(&(thread.0, thread.1, None))
    });
    draw(cx, "");
    let said = view.update(cx, |a, _| a.signals.said());
    let is_said = |text: &String| text == "Check this line, 1 comment";
    assert!(said.iter().any(is_said), "{said:?}");
    submit(cx, thread, None, "r");
    wait_until!(view, cx, |a: &Workbench, _: &App| {
        a.comments.data.threads[0].comments.len() == 2
    });

    action(cx, Some(note), Action::Reaction(0));
    wait_until!(view, cx, |a: &Workbench, _: &App| {
        a.comments.data.threads[0].comments[0].reactions[0].active
    });
    action(cx, Some(note), Action::Title("review.edit".into()));
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .comments
        .forms
        .contains_key(&(thread.0, thread.1, Some(note))));
    submit(cx, thread, Some(note), "e");
    wait_until!(view, cx, |a: &Workbench, _: &App| {
        let c = &a.comments.data.threads[0].comments[0];
        !c.editing && c.body == "e"
    });
    action(cx, None, Action::Title("review.resolve".into()));
    wait_until!(view, cx, |a: &Workbench, _: &App| {
        a.comments.data.threads[0].resolved
    });
    // Resolving collapses the thread by default. A panel click can
    // subsequently navigate to the resolved comment and expand it again.
    wait_until!(view, cx, |a: &Workbench, cx: &App| a
        .comment_blocks(&editor, cx)
        .is_empty());
    draw(cx, "");
    view.read_with(cx, |a, _| {
        assert!(a.bottom == Bottom::Comments && a.bottom_visible)
    });
    let (x, y) = editor.read_with(cx, |state, _| {
        let b = state.input_bounds();
        // Below the filter and the row of the file.
        (b.left() + px(60.), b.bottom() + px(105.))
    });
    click(cx, f32::from(x), f32::from(y));
    wait_until!(view, cx, |a: &Workbench, _: &App| a.comments.data.threads
        [0]
    .expanded);
    action(cx, None, Action::Collapse(false));
    wait_until!(view, cx, |a: &Workbench, cx: &App| a
        .comment_blocks(&editor, cx)
        .is_empty());

    gutter(cx, 2);
    wait_until!(view, cx, |a: &Workbench, _: &App| {
        a.comments.data.threads.iter().any(|t| {
            t.draft
                && a.comments.focused == Some(t.key())
                && a.comments
                    .forms
                    .contains_key(&(t.controller, t.handle, None))
        })
    });
    let draft = view.read_with(cx, |a, _| a.comments.focused.unwrap());
    draw(cx, "review-draft");
    submit(cx, draft, None, "n");
    wait_until!(view, cx, |a: &Workbench, _: &App| {
        a.comments.data.threads.iter().any(|t| {
            t.key() == draft && !t.draft && t.comments.first().is_some_and(|c| c.body == "n")
        })
    });

    // The last line takes no comments.
    let told = view
        .downgrade()
        .update_in(cx, |a, w, cx| {
            let last = Pos {
                line: 4,
                character: 0,
            };
            a.set_selection(a.active, last, last, cx);
            a.command(&Cmd("workbench.action.addComment"), w, cx);
            let newest = a.notices.list.items().first();
            newest.map(|notice| notice.text.shown.to_string())
        })
        .unwrap();
    assert_eq!(
        told.as_deref(),
        Some("The cursor must be within a commenting range to add a comment.")
    );

    let report = |a: &Workbench| {
        a.output.iter().find_map(|line| {
            let value: Value = serde_json::from_str(line).ok()?;
            (value["review"] == true).then_some(value)
        })
    };
    view.read_with(cx, |a, _| a.execute("review.inspect"));
    wait_until!(view, cx, |a: &Workbench, _: &App| report(a).is_some());
    view.read_with(cx, |a, _| {
        let state = report(a).unwrap();
        assert_eq!(
            state["calls"],
            json!(["reply", "reaction", "edit", "save", "resolve", "create"])
        );
        assert_eq!(state["comments"], json!(["e", "r"]));
        assert_eq!(state["replies"], json!(["r", "n"]));
        assert_eq!(state["lastReply"]["range"], json!([2, 0, 2, 7]));
        assert!(!a.tabs[a.active].dirty());
        a.execute("review.dispose");
    });
    wait_until!(view, cx, |a: &Workbench, cx: &App| {
        a.comments.data.controllers.is_empty()
            && a.comments.data.threads.is_empty()
            && a.comment_blocks(&editor, cx).is_empty()
    });
    draw(cx, "");
    println!(
        "Verified review gutter, inline replies, editing, reactions, resolution, creation and disposal."
    );
}
