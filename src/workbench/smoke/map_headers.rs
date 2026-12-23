//! Names of regions and marks in the minimap, and a minimap that hides.
use super::*;
use gpui::AsyncApp;

const LINES: usize = 400;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let mut source = String::from("// #region Start here\n");
    for n in 1..LINES {
        source += &match n {
            60 => "/* MARK: - Second part */\n".to_owned(),
            61 => "// MARK: A name that is far too long for such a narrow map\n".to_owned(),
            120 => "let text = \"MARK: not a name\";\n".to_owned(),
            180 => "// #endregion\n".to_owned(),
            _ => format!("let value_{n} = compute({n});\n"),
        };
    }
    fs::write(file, source).unwrap();
    Launch::from_args([
        "--disable-extensions".into(),
        root.to_owned().into_os_string(),
        file.to_owned().into_os_string(),
    ])
    .unwrap()
}

/// How many pixels of the map are not like its corner.
fn drawn(name: &str, bounds: [f32; 4]) -> usize {
    let image = image::open(format!("target/smoke/{name}.png"))
        .unwrap()
        .into_rgb8();
    let scale = image.width() as f32 / 1180.;
    let [left, top, right, bottom] = bounds.map(|side| (side * scale) as u32);
    let empty = *image.get_pixel(right - 1, bottom - 1);
    let places = (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y)));
    places
        .filter(|(x, y)| *image.get_pixel(*x, *y) != empty)
        .count()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let set = |cx: &mut AsyncApp, key: &str, value: Value| {
        view.update(cx, |app, cx| {
            let key = format!("editor.minimap.{key}");
            app.write_preference(false, &key, value, cx).unwrap();
        });
        draw(cx, "");
    };
    let editor = view.read_with(cx, |app, _| app.tabs[app.active].editor().unwrap().clone());
    let id = editor.entity_id();
    macro_rules! expect {
        ($names:expr) => {{
            let names: &[(usize, &str, bool)] = &$names;
            for turn in 0.. {
                draw(cx, "");
                let text = editor.read_with(cx, |state, _| state.text().to_string());
                let line = |at: usize| text[..at].matches('\n').count();
                let found = minimap::headers::shown(id);
                let found: Vec<_> = found
                    .iter()
                    .map(|header| (line(header.at), header.text.as_str(), header.has_line))
                    .collect();
                if found == names {
                    break;
                }
                assert!(turn < 100, "{found:?}");
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
        }};
    }
    let long = "A name that is far too long for such a narrow map";
    let all = [
        (0, "Start here", false),
        (60, "Second part", true),
        (61, long, false),
    ];
    expect!(all);
    draw(cx, "map-headers");

    // Settings, and typing.
    set(cx, "showMarkSectionHeaders", json!(false));
    expect!([all[0]]);
    set(cx, "showRegionSectionHeaders", json!(false));
    expect!([]);
    set(cx, "showMarkSectionHeaders", json!(true));
    set(cx, "markSectionHeaderRegex", json!("#end(?<label>.*)$"));
    expect!([(180, "region", false)]);
    set(cx, "markSectionHeaderRegex", Value::Null);
    set(cx, "showRegionSectionHeaders", json!(true));
    set(cx, "sectionHeaderFontSize", json!(14));
    expect!(all);
    draw(cx, "map-headers-large");
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            editor.update(cx, |state, cx| {
                state.set_selections(vec![(0..0, false)], cx);
                state.insert("// MARK: New\n", w, cx);
            });
        })
        .unwrap();
    let mut more = vec![(0, "New", false)];
    more.extend(all.map(|(line, name, has_line)| (line + 1, name, has_line)));
    expect!(more[..]);

    // A map that hides keeps its room.
    let bounds = editor.read_with(cx, |state, _| state.input_bounds());
    let (right, top) = (f32::from(bounds.right()), f32::from(bounds.top()));
    let map = [right + 12., top + 4., right + 100., top + 200.];
    // The real mouse can be over the map of this hidden window.
    click(cx, right - 300., top + 100.);
    draw(cx, "map-headers-shown");
    let full = drawn("map-headers-shown", map);
    assert!(full > 500, "{full}");
    set(cx, "autohide", json!("mouseover"));
    draw(cx, "map-headers-hidden");
    assert_eq!(drawn("map-headers-hidden", map), 0);
    let same = editor.read_with(cx, |state, _| state.input_bounds());
    assert_eq!(same, bounds);
    set(cx, "autohide", json!("scroll"));
    draw(cx, "map-headers-hidden");
    assert_eq!(drawn("map-headers-hidden", map), 0);
    // Nobody can click on it then.
    let place = |cx: &mut AsyncApp| editor.read_with(cx, |state, _| state.scroll_y_f64());
    let start = place(cx);
    click(cx, right + 40., f32::from(bounds.bottom()) - 40.);
    draw(cx, "");
    assert_eq!(place(cx), start);
    // The click leaves the mouse on the map.
    click(cx, right - 300., top + 100.);
    draw(cx, "");
    draw(cx, "");
    editor.update(cx, |state, cx| state.scroll_by_y_f64(-400., cx));
    draw(cx, "");
    draw(cx, "map-headers-scrolled");
    assert!(place(cx) < start);
    assert!(drawn("map-headers-scrolled", map) > 200);
    cx.background_executor()
        .timer(Duration::from_millis(700))
        .await;
    draw(cx, "map-headers-hidden");
    assert_eq!(drawn("map-headers-hidden", map), 0);
    println!(
        "Verified names of regions and marks in the minimap, their settings, and a minimap that hides until the mouse or the text moves."
    );
}
