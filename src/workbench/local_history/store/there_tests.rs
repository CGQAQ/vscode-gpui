//! Files of another computer. The entries stay on this one.
use super::*;
use crate::remote::fake::Fake;

fn at(place: &str, path: &str) -> PathBuf {
    remote::path(place, path).unwrap()
}

/// The folder `/work` of a computer. Each test has a computer of its own.
fn fixture(place: &str) -> Result<(tempfile::TempDir, Store)> {
    let temp = tempfile::Builder::new().prefix("history").tempdir()?;
    let dir = workspace::canonicalize(temp.path())?.join("data/history");
    let project = Project::single(at(place, "/work"));
    let limits = Limits { file: 8, merge: 0 };
    Ok((
        temp,
        Store {
            project,
            dir,
            limits,
        },
    ))
}

fn texts(store: &Store, path: &Path) -> Result<Vec<String>> {
    let entries = store.entries(path)?;
    entries.iter().map(|entry| store.contents(entry)).collect()
}

#[test]
fn entries_have_the_address_and_only_show_where_the_computer_is() -> Result<()> {
    const PLACE: &str = "test+entries";
    let (temp, store) = fixture(PLACE)?;
    let path = at(PLACE, "/work/a b.txt");
    store.record(&path, &[(Event::BeforeSave, "one"), (Event::Saved, "two")])?;
    assert_eq!(texts(&store, &path)?, ["two", "one"]);
    let index = store.file_folder(&path).join("entries.json");
    let index = fs::read_to_string(index)?;
    assert!(index.contains(r#""path":"vscode-remote://test%2Bentries/work/a%20b.txt""#));
    assert!(!index.contains("\\u0000"));
    // The names count as on this computer.
    for name in ["/work/.env", "/work/node_modules/a.js", "/work/id_rsa"] {
        assert!(!store.add(&at(PLACE, name), &[])?, "{name}");
    }
    assert!(store.add(&at(PLACE, "/other/a.txt"), &[])?);
    assert!(!store.add(&at(PLACE, "/other/.config/a.txt"), &[])?);
    let drive = at(PLACE, "/c:/a.txt");
    assert_eq!(names(&drive), Path::new("a.txt"));
    // No extension provides this folder any more.
    let drawer = remote::provided::folder("history-drawer:/a.txt").unwrap();
    assert!(!store.add(&drawer, &[])?);
    for project in [
        Project::single(temp.path().to_owned()),
        Project::single(at("test+other", "/work")),
    ] {
        let other = Store {
            project,
            dir: store.dir.clone(),
            limits: store.limits,
        };
        assert!(other.list()?.is_empty());
        assert_eq!(other.all()?.len(), 2);
    }
    Ok(())
}

#[test]
fn patterns_mean_places_over_there() {
    let root = at("test+globs", "/work");
    let is_out = |pattern: &str, path: &str| {
        let rules = serde_json::json!({ pattern: true });
        excluded(&root, &at("test+globs", path), &rules)
    };
    assert!(is_out("**/*.log", "/work/a/b.log") && !is_out("**/*.log", "/work/a/b.txt"));
    assert!(is_out("a/**", "/work/a/b.txt") && !is_out("a/**", "/work/c/a.txt"));
    assert!(is_out("/work/a/**", "/work/a/b.txt") && !is_out("/a/**", "/work/a/b.txt"));
    let root = at("test+globs", "/c:/work");
    let file = at("test+globs", "/c:/work/a/b.txt");
    for (pattern, out) in [
        ("C:/work/a/**", true),
        ("c:\\work\\**", true),
        ("a/*.txt", true),
        ("D:/work/**", false),
    ] {
        let rules = serde_json::json!({ pattern: true });
        assert_eq!(excluded(&root, &file, &rules), out, "{pattern}");
    }
}

#[test]
fn a_version_comes_back_unless_somebody_was_faster() -> Result<()> {
    const PLACE: &str = "test+restore";
    let (_temp, store) = fixture(PLACE)?;
    let computer = Fake::computer(PLACE, &[("/work/", ""), ("/work/a.txt", "new")]);
    let path = at(PLACE, "/work/a.txt");
    store.record(&path, &[(Event::Saved, "old")])?;
    let entry = store.entries(&path)?.remove(0);
    assert_eq!(store.current(&path)?.as_deref(), Some("new"));
    let review = || store.review(entry.clone());
    let restore = |review: &Review| disk::now(store.restore_there(review));
    let (stale, before, saved) = review()?;
    assert_eq!((&*before, &*saved, stale.unchanged), ("new", "old", false));
    assert!(store.restore(&stale).is_err());
    let write = |text: &str| {
        let text = Some(text.as_bytes().to_vec());
        (computer.files.lock().unwrap()).insert("/work/a.txt".into(), text);
    };
    write("changed");
    let error = restore(&stale).err().unwrap().to_string();
    assert_eq!(error, "File changed since review. Compare again.");
    let restored = restore(&review()?.0)?;
    assert_eq!(&*restored.text, "old");
    assert_eq!(store.current(&path)?.as_deref(), Some("old"));
    // What the file had is an entry now.
    assert_eq!(texts(&store, &path)?[0], "changed");
    // A deleted file comes back with its folders.
    computer.files.lock().unwrap().clear();
    assert_eq!(store.current(&path)?, None);
    let (gone, before, _) = review()?;
    assert!(!gone.exists() && before.is_empty());
    restore(&gone)?;
    assert!(restore(&gone).is_err());
    assert_eq!(store.current(&path)?.as_deref(), Some("old"));
    Ok(())
}

#[test]
fn entries_go_along_when_the_other_computer_has_moved_the_file() -> Result<()> {
    const PLACE: &str = "test+moves";
    let (temp, mut store) = fixture(PLACE)?;
    let computer = Fake::computer(PLACE, &[("/work/new/b.txt", "two")]);
    let [old, new] = ["/work/old", "/work/new"].map(|path| at(PLACE, path));
    let (from, to) = (old.join("b.txt"), new.join("b.txt"));
    store.record(&from, &[(Event::Saved, "one"), (Event::Saved, "two")])?;
    let go = |store: &Store, from: &Path, to: &Path| -> Result<()> {
        let plan = store.plan_moves(&[(from, to)], |_| true)?.unwrap();
        let pairs = plan.pairs();
        assert_eq!(store.finish_moves(plan, |_, _| true)?, 0);
        store.mark_moves(&pairs, |_| store.limits.file)
    };
    go(&store, &old, &new)?;
    assert!(store.entries(&from)?.is_empty());
    assert_eq!(texts(&store, &to)?, ["two", "two", "one"]);
    let moved = &store.entries(&to)?[0];
    assert_eq!(moved.event, Event::Moved);
    assert_eq!(moved.note.as_deref(), Some("/work/old/b.txt"));
    // The file comes to this computer, and nobody has it over there.
    let folder = workspace::canonicalize(temp.path())?;
    let here = folder.join("b.txt");
    fs::write(&here, "two")?;
    computer.files.lock().unwrap().clear();
    go(&store, &to, &here)?;
    assert!(store.entries(&to)?.is_empty());
    assert_eq!(texts(&store, &here)?.len(), 4);
    // Every window can show it now.
    store.project = Project::single(folder);
    assert_eq!(store.entries(&here)?.len(), 4);
    // It is still here, so it can't have moved.
    assert!(store.plan_moves(&[(&here, &to)], |_| true)?.is_none());
    Ok(())
}
