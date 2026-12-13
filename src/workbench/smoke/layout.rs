use super::*;
use gpui::AsyncApp;

async fn request(view: &Entity<Workbench>, cx: &mut AsyncApp, args: Value) -> Value {
    let count = view.read_with(cx, |a, _| {
        a.send(json!({"type":"command","id":"test.layout","args":args}));
        a.output.len()
    });
    let response = |a: &Workbench, _: &App| {
        a.output.iter().skip(count).find_map(|line| {
            let value = serde_json::from_str::<Value>(line).ok()?;
            (value.get("layout").is_some() || value.get("error").is_some()).then_some(value)
        })
    };
    wait_until!(view, cx, |a, app| response(a, app).is_some());
    let value = view.read_with(cx, response).unwrap();
    view.update(cx, |a, _| a.toast = None);
    value
}

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("test.editor-layout-fixture"));
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap()
    };
    let grid = request(
        view,
        cx,
        json!(["workbench.action.editorLayoutTwoByTwoGrid"]),
    )
    .await;
    assert_eq!(grid["groups"], json!([["notes.txt"], [], [], []]), "{grid}");
    assert_eq!(grid["layout"]["groups"][1]["size"], 440);
    draw(cx, "layout-grid");
    let layout =
        json!({"orientation":0,"groups":[{"size":3},{"size":5,"groups":[{"size":1},{"size":2}]}]});
    let set = request(view, cx, json!(["vscode.setEditorLayout", layout])).await;
    assert_eq!(set["groups"], json!([["notes.txt"], [], []]));
    // AppKit can add a pixel to the requested window height.
    let height = view
        .downgrade()
        .update_in(cx, |_, w, _| {
            f32::from(w.viewport_size().height).round() as u32 - 35 - 22
        })
        .unwrap();
    let top = (height + 1) / 3;
    assert_eq!(
        set["layout"],
        json!({"orientation":0,"groups":[{"size":330},{"size":550,"groups":[{"size":top},{"size":height-top}]}]})
    );
    draw(cx, "layout-weighted");
    drag(cx, 630., 155., 660., 155.);
    let now = request(view, cx, json!([])).await;
    assert_eq!(now["layout"]["groups"][0]["size"], 360);
    let bad = request(
        view,
        cx,
        json!(["vscode.setEditorLayout",{"groups":[{},{"size":-1}]}]),
    )
    .await;
    assert!(bad.get("error").is_some());
    assert_eq!(request(view, cx, json!([])).await, now);
    command(cx, "group.third");
    key(cx, "q");
    command(cx, "group.pin");
    let first = view.read_with(cx, |a, _| a.active);
    let two = request(view, cx, json!(["workbench.action.editorLayoutTwoRows"])).await;
    assert_eq!(two["groups"], json!([["notes.txt"], ["Untitled-1"]]));
    view.read_with(cx, |a, _| {
        assert_eq!(a.groups.focused(), 1);
        assert_eq!(a.active, first);
        assert!(a.groups.is_pinned(first));
        assert!(a.tabs[first].dirty());
    });
    draw(cx, "layout-merged");
    command(cx, "workbench.action.editorLayoutSingle");
    let one = request(view, cx, json!([])).await;
    assert_eq!(one["groups"], json!([["Untitled-1", "notes.txt"]]));
    key(cx, "cmd-z");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.tabs[first]
        .doc()
        .unwrap()
        .text
        .is_empty());
    println!(
        "Verified editor layout extension calls, measured split sizes, invalid input, empty groups, pinned dirty tabs and undo after merging."
    );
}
