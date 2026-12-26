use super::*;
use crate::remote;

fn symbol(depth: usize, name: &str, kind: u32, from: usize, to: usize) -> host::Symbol {
    let at = |line| json!({"line":line, "character":0});
    serde_json::from_value(json!({
        "depth":depth, "name":name, "kind":kind, "body":[at(from), at(to)],
        "start":at(from), "end":at(from),
    }))
    .unwrap()
}

fn names(tree: &Tree, parts: &[Part]) -> Vec<String> {
    let name = |part: &Part| match part {
        Part::Folder { name, .. } => name.clone(),
        Part::File(path) => super::name(path),
        Part::Symbol(ix) => tree.item(*ix).symbol.name.clone(),
        Part::Symbols => "…".into(),
    };
    parts.iter().map(name).collect()
}

#[test]
fn parts_follow_the_cursor_and_the_settings() {
    let root = PathBuf::from(if cfg!(windows) { "C:\\zoo" } else { "/zoo" });
    let project = Project::single(root.clone());
    let path = root.join("src").join("birds").join("robin.ts");
    let tree = Tree::new(vec![
        symbol(0, "Robin", 4, 0, 9),
        symbol(1, "sing", 5, 2, 5),
        symbol(2, "tune", 12, 3, 3),
    ]);
    let shown = |settings: Value, line| {
        let read = settings::Settings {
            user: settings,
            ..Default::default()
        };
        let options = Options::read(&read, &path, "typescript", false);
        let at = Pos { line, character: 0 };
        names(&tree, &parts(&project, &path, &options, &tree, at)).join(" ")
    };
    assert_eq!(shown(json!({}), 3), "src birds robin.ts Robin sing tune");
    assert_eq!(shown(json!({}), 7), "src birds robin.ts Robin");
    assert_eq!(shown(json!({}), 20), "src birds robin.ts …");
    let last = json!({"breadcrumbs.filePath":"last", "breadcrumbs.symbolPath":"last"});
    assert_eq!(shown(last, 3), "robin.ts tune");
    let off = json!({"breadcrumbs.filePath":"off", "breadcrumbs.symbolPath":"off"});
    assert_eq!(shown(off, 3), "");
    // A hidden kind also hides what is in it.
    let hidden = json!({"breadcrumbs.showMethods":false});
    assert_eq!(shown(hidden, 3), "src birds robin.ts Robin");
    let one = json!({"[typescript]":{"breadcrumbs.showClasses":false}});
    assert_eq!(shown(one, 3), "src birds robin.ts …");
}

#[test]
fn folders_know_where_they_are() {
    let root = PathBuf::from(if cfg!(windows) { "C:\\zoo" } else { "/zoo" });
    let path = root.join("src").join("a.ts");
    let parts = place(&Project::single(root.clone()), &path);
    let folder = Part::Folder {
        name: "src".into(),
        path: root.join("src"),
    };
    assert_eq!(parts, [folder, Part::File(path.clone())]);
    // Outside the workspace every folder counts.
    let parts = place(&Project::single(root.join("other")), &path);
    assert!(matches!(&parts[parts.len() - 3..], [
        Part::Folder { name, path: zoo }, Part::Folder { .. }, Part::File(_)
    ] if name == "zoo" && *zoo == root));
    let first = match cfg!(windows) {
        true => ("C:", PathBuf::from("C:\\")),
        false => ("zoo", root.clone()),
    };
    assert!(
        matches!(&parts[0], Part::Folder { name, path } if (&**name, path) == (first.0, &first.1))
    );
    for (there, name, top) in [
        ("/c:/data/a.json", "c:", "/c:"),
        ("/data/a.json", "data", "/data"),
    ] {
        let path = |text| remote::path("test+box", text).unwrap();
        let project = Project::single(path("/work"));
        let parts = place(&project, &path(there));
        let folder = Part::Folder {
            name: name.into(),
            path: path(top),
        };
        assert_eq!(parts[0], folder, "{there}");
    }
    // Other addresses have no folders that could be listed.
    let memo = PathBuf::from("memo:/zoo/one.notes");
    assert_eq!(place(&Project::single(root), &memo), [Part::File(memo)]);
}

#[test]
fn keys_depend_on_the_list() {
    let id =
        |keys: &str, list, os| shortcut(&Keystroke::parse_with_os(keys, os).unwrap(), list, os);
    let (windows, mac) = (OperatingSystem::Windows, OperatingSystem::Mac);
    assert_eq!(id("right", false, windows), Some(NEXT));
    assert_eq!(id("right", true, windows), None);
    assert_eq!(id("ctrl-right", true, windows), Some(NEXT_LIST));
    assert_eq!(id("alt-right", true, mac), Some(NEXT_LIST));
    assert_eq!(id("cmd-right", true, mac), None);
    assert_eq!(id("ctrl-enter", false, windows), Some(SHOW));
    assert_eq!(id("ctrl-enter", true, windows), Some(SHOW_BESIDE));
    for (id, _) in keys(windows) {
        assert!(COMMANDS.iter().any(|command| command.0 == id), "{id}");
    }
}
