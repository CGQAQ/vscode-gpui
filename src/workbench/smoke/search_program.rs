//! An extension that searches with the program it knows from the folder of VS
//! Code. The app has put one there.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path, launch: &mut Launch) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/search-program-fixture");
    launch.extensions = vec![fixture];
    fs::create_dir_all(root.join("notes/deep")).unwrap();
    for (name, text) in [
        ("notes/one.txt", "first\nTODO: water the plants\n"),
        (
            "notes/deep/two.txt",
            "TODOS are no match\n\n  TODO call home\n",
        ),
        ("notes/three.bin", "TODO\0 in a binary file\n"),
        ("notes/.hidden", "TODO in a hidden file\n"),
    ] {
        fs::write(root.join(name), text).unwrap();
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("rg.finder"));
    view.update(cx, |app, _| {
        app.toast = None;
        app.execute("finder.find");
    });
    wait_until!(view, cx, |app: &Workbench, _: &App| app.toast.is_some());
    draw(cx, "search-program");
    let said = view.read_with(cx, |app, _| app.toast.clone()).unwrap().1;
    let deep = Path::new("notes").join("deep").join("two.txt");
    let one = Path::new("notes").join("one.txt");
    assert_eq!(
        said,
        format!(
            "{}:3 TODO call home, {}:2 TODO: water the plants",
            deep.display(),
            one.display()
        )
    );
    println!("Verified an extension that finds lines with the search program in the app's folder.");
}
