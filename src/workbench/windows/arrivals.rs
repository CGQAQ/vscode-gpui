//! `window.openFilesInNewWindow`: files from a dialog or the command line open
//! in a new window, or in one that is open. A second start puts them into a
//! file beside the list of the process with that window, which looks for the
//! file, deletes it and opens them.
use super::*;
use crate::cli::StartupEditor;
use serde::{Deserialize, Serialize};
use std::{fs, thread, time::Instant};

const KEY: &str = "window.openFilesInNewWindow";
const PATIENCE: Duration = Duration::from_secs(3);
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
struct Request {
    /// Tells apart what two starts asked for.
    id: String,
    editors: Vec<StartupEditor>,
}

/// Where files come from.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::workbench) enum Source {
    Dialog,
    /// Finder or the Dock, which tell the running app.
    Finder,
    /// The list of recent files, or a start.
    Elsewhere,
}

fn separate(settings: &Value, source: Source) -> bool {
    match settings[KEY].as_str() {
        Some("on") => true,
        Some("default") => {
            let usual = match cfg!(target_os = "macos") {
                true => Source::Finder,
                false => Source::Elsewhere,
            };
            source == usual
        }
        _ => false,
    }
}

/// Whether files get a window of their own.
pub(in crate::workbench) fn apart(source: Source, cx: &App) -> bool {
    separate(&preferences(cx), source)
}

/// Whether another process opens these editors instead of this one. Call it
/// before this process has a list of its own.
pub(crate) fn hand_over(editors: Vec<StartupEditor>) -> bool {
    let Ok(dir) = settings::profile() else {
        return false;
    };
    let settings = crate::jsonc::read(&dir.join("settings.json"), json!({})).unwrap_or_default();
    // A terminal inside of a window means that window.
    let inside = std::env::var("TERM_PROGRAM").is_ok_and(|name| name == "code-gpui");
    let source = match inside {
        true => Source::Dialog,
        false => Source::Elsewhere,
    };
    !separate(&settings, source) && give(&dir.join("windows"), editors, PATIENCE)
}

fn first(editors: &[StartupEditor]) -> Option<&Path> {
    editors.first().map(StartupEditor::path)
}

fn give(dir: &Path, editors: Vec<StartupEditor>, patience: Duration) -> bool {
    // A merge writes a file and somebody waits for it, so it stays apart.
    let merges = |editor: &StartupEditor| matches!(editor, StartupEditor::Merge(_));
    if editors.is_empty() || editors.iter().any(merges) {
        return false;
    }
    let Some(lock) = store::nearest(dir, first(&editors)) else {
        return false;
    };
    let path = lock.with_extension(store::FILES);
    let request = Request {
        id: window_id(),
        editors,
    };
    let Ok(bytes) = serde_json::to_vec(&request) else {
        return false;
    };
    let start = Instant::now();
    let pause = || thread::sleep(Duration::from_millis(50));
    // Another start may have the place for a moment.
    while !put(dir, &path, &bytes) {
        if start.elapsed() >= patience {
            return false;
        }
        pause();
    }
    let waits = || fs::read(&path).is_ok_and(|now| now == bytes);
    while start.elapsed() < patience {
        pause();
        if !waits() {
            return true;
        }
    }
    // Without an answer this process opens a window, unless the file was
    // taken at the last moment.
    !waits() || fs::remove_file(&path).is_err()
}

/// Nobody sees half of the file, and no file gets lost.
fn put(dir: &Path, path: &Path, bytes: &[u8]) -> bool {
    let write = || -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        std::io::Write::write_all(file.as_file_mut(), bytes)?;
        file.persist_noclobber(path)?;
        Ok(())
    };
    write().is_ok()
}

/// What another start has put there.
fn take(path: &Path) -> Option<Vec<StartupEditor>> {
    let size = fs::metadata(path).ok()?.len();
    let bytes = (size <= MAX_BYTES).then(|| fs::read(path).ok()).flatten();
    // Whoever deletes it has it.
    fs::remove_file(path).ok()?;
    let request: Request = serde_json::from_slice(&bytes?).ok()?;
    let is_valid = |editor: &StartupEditor| match editor {
        StartupEditor::Diff(left, right) => left.is_absolute() && right.is_absolute(),
        other => other.path().is_absolute(),
    };
    Some(request.editors.into_iter().filter(is_valid).collect())
}

/// Open what other starts ask for, in the window with the folder of the first
/// file, or in the one that was used last.
pub(super) fn look(cx: &mut App) {
    let windows = cx.global::<Windows>();
    // Without a window the files stay there for whoever asked.
    let store = windows.store.as_ref().filter(|_| !windows.open.is_empty());
    let Some(editors) = store.and_then(|store| take(&store.files())) else {
        return;
    };
    let path = first(&editors);
    let open = windows.open.iter().enumerate();
    let best = open.max_by_key(|(ix, open)| (path.map_or(0, |path| open.saved.fit(path)), *ix));
    let Some((handle, view)) = best.map(|(_, open)| (open.handle, open.view.clone())) else {
        return;
    };
    let _ = handle.update(cx, |_, w, cx| {
        crate::workbench::front::bring_app(w, cx);
        let _ = view.update(cx, |app, cx| {
            let (known, strange) = app.known_startup(editors, false);
            for editor in known {
                app.open_startup(editor, w, cx);
                app.keep_preview(app.active, cx);
            }
            if !strange.is_empty() {
                app.let_in_startup(strange, w, cx);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_and_the_source_choose_the_window() {
        let sources = [Source::Dialog, Source::Elsewhere, Source::Finder];
        let said = |value: &str| sources.map(|source| separate(&json!({KEY: value}), source));
        assert_eq!(said("on"), [true; 3]);
        assert_eq!(said("off"), [false; 3]);
        let mac = cfg!(target_os = "macos");
        assert_eq!(said("default"), [false, !mac, mac]);
        assert_eq!(
            sources.map(|source| separate(&json!({}), source)),
            [false; 3]
        );
    }

    #[test]
    fn files_go_to_the_process_with_their_folder() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = workspace::canonicalize(tmp.path())?;
        let dir = root.join("windows");
        let folders = ["one", "two"].map(|name| root.join(name));
        for folder in &folders {
            fs::create_dir_all(folder)?;
            fs::write(folder.join("a.txt"), "")?;
        }
        let soon = Duration::from_millis(150);
        let file = |folder: &Path| vec![StartupEditor::File(folder.join("a.txt"), None)];
        assert!(!give(&dir, file(&folders[0]), soon));
        let window = |folder: &Path, focused: bool| -> Saved {
            let place = json!({"frame":[1, 2, 600, 400], "focused":focused});
            let entry = recent::Entry::Folder(folder.to_owned());
            serde_json::from_value(json!({"entry":entry, "placement":place})).unwrap()
        };
        let (first, _) = Store::open(&dir)?;
        first.write(&[window(&folders[0], false)])?;
        let (second, _) = Store::open(&dir)?;
        second.write(&[window(&folders[1], true)])?;

        let answer = |store: &Store, editors: Vec<StartupEditor>| {
            thread::scope(|scope| {
                let asked = scope.spawn(|| give(&dir, editors, PATIENCE));
                let start = Instant::now();
                let found = loop {
                    if let Some(found) = take(&store.files()) {
                        break found;
                    }
                    assert!(start.elapsed() < PATIENCE, "Nobody asked");
                    thread::sleep(Duration::from_millis(5));
                };
                assert!(asked.join().unwrap());
                found
            })
        };
        assert_eq!(answer(&first, file(&folders[0])), file(&folders[0]));
        assert_eq!(answer(&second, file(&folders[1])), file(&folders[1]));
        // Nobody has this folder, so the last window gets the comparison.
        let diff = || vec![StartupEditor::Diff(root.join("x"), root.join("y"))];
        assert_eq!(answer(&second, diff()), diff());
        // Without an answer nothing is left behind.
        assert!(!give(&dir, diff(), soon));
        assert!(take(&first.files()).is_none() && take(&second.files()).is_none());
        assert!(!give(&dir, vec![], soon));
        // Two starts at once do not take each other's place.
        assert!(put(&dir, &second.files(), b"{}") && !put(&dir, &second.files(), b"[]"));
        assert!(!give(&dir, diff(), soon));
        assert_eq!(fs::read(second.files())?, b"{}");
        Ok(())
    }
}
