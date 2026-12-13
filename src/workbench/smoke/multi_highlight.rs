use super::*;
use gpui::AsyncApp;
use std::ops::Range;

fn marks(app: &Workbench, path: &Path, cx: &App) -> Vec<Range<usize>> {
    app.tabs[app.index(path).unwrap()]
        .doc()
        .unwrap()
        .occurrences
        .as_ref()
        .map(|layer| layer.get_ranges(cx))
        .unwrap_or_default()
}

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let main = root.join("multi-main.js");
    let peer = root.join("multi-peer.js");
    let other = root.join("unrelated.js");
    let both = |a: &Workbench, cx: &App| {
        a.active_path() == Some(&main)
            && marks(a, &main, cx) == [4..9, 15..20]
            && marks(a, &peer, cx) == [9..14, 18..23]
    };
    let single = |a: &Workbench, cx: &App| {
        let ranges = marks(a, &main, cx);
        ranges.len() == 1 && ranges[0] == (4..9) && marks(a, &peer, cx).is_empty()
    };
    let empty =
        |a: &Workbench, cx: &App| marks(a, &main, cx).is_empty() && marks(a, &peer, cx).is_empty();
    let maximize = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |a, w, cx| {
                a.command(&Cmd("workbench.action.toggleMaximizeEditorGroup"), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("gpui.multi-highlight-test"));
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            a.command(&Cmd("workbench.action.newGroupRight"), w, cx);
            assert!(a.open_file(&peer, Some(Pos::default()), w, cx));
            assert_eq!(a.groups.len(), 2);
            a.activate(a.index(&main).unwrap(), false, w, cx);
            let caret = Pos {
                line: 0,
                character: 5,
            };
            a.set_selection(a.active, caret, caret, cx);
        })
        .unwrap();
    draw(cx, "");
    wait_until!(view, cx, both);
    draw(cx, "multi-highlight");

    // Navigation stays local even though the other pane has two more hits.
    for (line, character) in [(1, 0), (0, 4)] {
        key(cx, "f7");
        let pos = Pos { line, character };
        wait_until!(view, cx, |a: &Workbench, cx: &App| {
            both(a, cx) && a.tabs[a.active].doc().unwrap().current_selection(cx) == (pos, pos)
        });
    }
    key(cx, "left");
    wait_until!(view, cx, empty);

    // Let the extension start a query that returns stale content on cancellation.
    // The late response must not overwrite the new marks or the restored split.
    view.read_with(cx, |a, _| a.execute("test.multi.pause"));
    let reported = |a: &Workbench, text: &str| a.output.iter().any(|s| s.contains(text));
    wait_until!(view, cx, |a: &Workbench, _: &App| reported(a, r#""armed""#));
    key(cx, "right");
    wait_until!(view, cx, |a: &Workbench, _: &App| reported(
        a,
        r#""waiting""#
    ));
    maximize(cx);
    wait_until!(view, cx, |a: &Workbench, cx: &App| {
        a.groups.maximized() && reported(a, r#""cancelled""#) && single(a, cx)
    });
    maximize(cx);
    wait_until!(view, cx, both);

    // Both files contain the same identifier, but the provider's selector
    // excludes the new foreground tab and the old tab is now hidden.
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            a.activate(a.index(&peer).unwrap(), false, w, cx);
            assert!(a.open_file(&other, None, w, cx));
            a.activate(a.index(&main).unwrap(), false, w, cx);
        })
        .unwrap();
    draw(cx, "");
    wait_until!(view, cx, |a: &Workbench, cx: &App| {
        a.groups.selected(1) == a.index(&other)
            && marks(a, &main, cx) == [4..9, 15..20]
            && marks(a, &peer, cx).is_empty()
            && marks(a, &other, cx).is_empty()
    });
    key(cx, "cmd-2");
    key(cx, "cmd-w");
    key(cx, "cmd-1");
    wait_until!(view, cx, both);
    view.read_with(cx, |a, _| a.execute("test.multi.dispose"));
    wait_until!(view, cx, single);
    view.read_with(cx, |a, _| a.execute("test.multi.disposeSingle"));
    wait_until!(view, cx, empty);
    draw(cx, "multi-highlight-disposed");
    println!(
        "Verified multi-file occurrence ranges, local F7, hidden peers, cancellation and provider disposal."
    );
}
