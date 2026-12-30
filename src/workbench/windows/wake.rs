//! What a second start asks of the windows that are open already. It puts a file
//! beside the list of that process, which looks for such files, deletes them
//! and does what they say. An empty file brings the window that was used last
//! to the front, as `window.openWithoutArgumentsInNewWindow` can want it.
use super::*;
use crate::document::Pos;
use serde::{Deserialize, Serialize};
use std::{fs, thread, time::Instant};

const KEY: &str = "window.openWithoutArgumentsInNewWindow";
const LOOK: Duration = Duration::from_millis(500);
const PATIENCE: Duration = Duration::from_secs(3);
/// Counting files of a large folder takes a while.
const THINKING: Duration = Duration::from_secs(20);
const ANSWER: &str = "answer";
const LONGEST: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Request {
    /// Folders for the window that was used last.
    pub add: Vec<PathBuf>,
    pub remove: Vec<PathBuf>,
    /// Folders or a workspace file to show there instead.
    pub open: Vec<PathBuf>,
    /// The other computer that has the files, if no folder of it opens.
    pub place: Option<String>,
    pub files: Vec<(PathBuf, Option<Pos>)>,
    /// Links that another program opened.
    pub links: Vec<String>,
    /// Whether the recent list stays as it is.
    pub forget: bool,
    /// The file beside this one that waits for a report.
    pub report: Option<String>,
}

fn wanted(settings: &Value) -> bool {
    match settings[KEY].as_str() {
        Some("off") => true,
        Some("on") => false,
        _ => cfg!(target_os = "macos"),
    }
}

/// Whether another process shows a window instead of this one. Call it before
/// this process has a list of its own.
pub(crate) fn forward() -> bool {
    let Ok(dir) = settings::profile() else {
        return false;
    };
    let settings = crate::jsonc::read(&dir.join("settings.json"), json!({}));
    wanted(&settings.unwrap_or_default()) && ask(&Request::default())
}

/// Whether the process whose window was used last took the request.
pub(crate) fn ask(request: &Request) -> bool {
    settings::profile().is_ok_and(|dir| call(&dir.join("windows"), request, PATIENCE))
}

/// Give these links to the windows that are open. The rest comes back.
pub(crate) fn links(mut links: Vec<String>) -> Vec<String> {
    let Ok(dir) = settings::profile().map(|dir| dir.join("windows")) else {
        return links;
    };
    links.retain(|link| {
        let request = Request {
            links: vec![link.clone()],
            ..Default::default()
        };
        let number = app_links::window(link);
        let own = number.and_then(|number| store::holder(&dir, number));
        let lock = own.or_else(|| store::latest(&dir));
        !lock.is_some_and(|lock| send(&lock, &request, PATIENCE))
    });
    links
}

/// What all running processes say about themselves.
pub(crate) fn reports() -> Vec<String> {
    settings::profile().map_or_else(|_| vec![], |dir| collect(&dir.join("windows"), THINKING))
}

fn call(dir: &Path, request: &Request, patience: Duration) -> bool {
    store::latest(dir).is_some_and(|lock| send(&lock, request, patience))
}

fn send(lock: &Path, request: &Request, patience: Duration) -> bool {
    let write = || -> Result<PathBuf> {
        let dir = lock.parent().context("Missing folder")?;
        // Several starts at once must not replace each other's request.
        let file = lock.with_extension(format!("{}.{}", window_id(), store::WAKE));
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        if *request != Request::default() {
            serde_json::to_writer(temp.as_file_mut(), request)?;
        }
        crate::long_path::persist(temp, &file)?;
        Ok(file)
    };
    let Ok(file) = write() else {
        return false;
    };
    // Windows only lets a program come to the front if the one that the user
    // works with allows it.
    // SAFETY: It takes a constant and changes no memory.
    #[cfg(windows)]
    unsafe {
        use ::windows::Win32::UI::WindowsAndMessaging as ui;
        let _ = ui::AllowSetForegroundWindow(ui::ASFW_ANY);
    }
    if gone(&file, patience) {
        return true;
    }
    // Without an answer this process opens a window. The file may still have
    // been taken at the last moment.
    fs::remove_file(&file).is_err()
}

fn gone(file: &Path, patience: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < patience {
        thread::sleep(Duration::from_millis(50));
        if matches!(file.try_exists(), Ok(false)) {
            return true;
        }
    }
    false
}

fn collect(dir: &Path, patience: Duration) -> Vec<String> {
    let mut found = vec![];
    for lock in store::running(dir) {
        let name = format!("{}.{ANSWER}", window_id());
        let request = Request {
            report: Some(name.clone()),
            ..Default::default()
        };
        if !send(&lock, &request, PATIENCE) {
            continue;
        }
        let file = dir.join(name);
        let start = Instant::now();
        while start.elapsed() < patience {
            if let Ok(text) = fs::read_to_string(&file) {
                found.push(text);
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = fs::remove_file(&file);
    }
    found
}

/// The requests beside this list. Each is there only once.
pub(super) fn take(list: &Path) -> Vec<Request> {
    let name = |path: &Path| path.file_name()?.to_str().map(str::to_owned);
    let Some((dir, own)) = list.parent().zip(name(&list.with_extension(""))) else {
        return vec![];
    };
    let Ok(all) = fs::read_dir(dir) else {
        return vec![];
    };
    let mut files: Vec<_> = (all.flatten())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|end| end == store::WAKE)
                && name(path).is_some_and(|name| {
                    let rest = name.strip_prefix(&own);
                    rest.is_some_and(|rest| rest.starts_with('.'))
                })
        })
        .collect();
    files.sort();
    files.iter().filter_map(|file| read(file)).collect()
}

fn read(file: &Path) -> Option<Request> {
    let short = fs::symlink_metadata(file).is_ok_and(|meta| meta.is_file() && meta.len() < LONGEST);
    let text = if short {
        fs::read_to_string(file).ok()?
    } else {
        String::new()
    };
    // The other start sees that this one took it.
    fs::remove_file(file).ok()?;
    Some(serde_json::from_str(&text).unwrap_or_default())
}

impl Request {
    /// The place for a report, which is always beside the list.
    fn answer(&self, list: &Path) -> Option<PathBuf> {
        let name = self.report.as_deref()?;
        let id = name.strip_suffix(ANSWER)?.strip_suffix('.')?;
        let plain = !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric());
        plain.then(|| list.with_file_name(name))
    }
}

/// Look for such files until the last window has closed.
pub(super) fn listen(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(LOOK).await;
            if !cx.update(look) {
                break;
            }
        }
    })
    .detach();
}

fn look(cx: &mut App) -> bool {
    let Some(windows) = cx.try_global::<Windows>() else {
        return false;
    };
    let Some(store) = &windows.store else {
        return false;
    };
    let list = store.path().to_owned();
    for request in take(&list) {
        let windows = cx.global::<Windows>();
        // A window that is connected already spares the way there.
        let is_there = |open: &&Open| {
            let view = open.view.upgrade();
            let there = view.as_ref().and_then(|view| view.read(cx).authority());
            there.is_some() && there == request.place.as_deref()
        };
        let connected = windows.open.iter().rev().find(is_there);
        let Some(open) = connected.or(windows.open.last()) else {
            break;
        };
        let (handle, view) = (open.handle, open.view.clone());
        if !request.links.is_empty() {
            for link in &request.links {
                app_links::receive(link, cx);
            }
            continue;
        }
        if let Some(file) = request.answer(&list) {
            developer::status::write(file, cx);
            continue;
        }
        let _ = handle.update(cx, |_, w, cx| {
            crate::workbench::front::bring_app(w, cx);
            let _ = view.update(cx, |app, cx| app.answer(request, w, cx));
        });
    }
    arrivals::look(cx);
    true
}

fn editors(files: Vec<(PathBuf, Option<Pos>)>) -> Vec<StartupEditor> {
    let file = |(path, position)| StartupEditor::File(path, position);
    files.into_iter().map(file).collect()
}

impl Workbench {
    /// Do what another start asks of this window.
    fn answer(&mut self, request: Request, w: &mut Window, cx: &mut Context<Self>) {
        let Request {
            add,
            remove,
            open,
            place,
            files,
            forget,
            ..
        } = request;
        // A workspace file leads to its computer, too.
        let place = place.filter(|_| open.is_empty());
        if let Some(place) = place.filter(|place| self.authority() != Some(place.as_str())) {
            let project = workspace::Project::empty_at(window_id(), &place);
            let project = project.with_context(|| format!("Invalid name of a computer: {place}"));
            return self.open_for(project, editors(files), None, Place::Same, w, cx);
        }
        if !open.is_empty() {
            let project = workspace::Project::open(open);
            let shown = project.as_ref();
            if !shown.is_ok_and(|project| self.shows_project(project, cx)) {
                if let Ok(project) = &project
                    && forget
                {
                    recent::Quiet::expect(project, cx);
                }
                return self.open_for(project, editors(files), None, Place::Same, w, cx);
            }
        }
        recent::Quiet::set(forget, cx);
        for (path, position) in files {
            let path = self.workspace.schemes.own(&path);
            self.open_named(&path, position, w, cx);
        }
        recent::Quiet::set(false, cx);
        self.change_roots(add, remove, w, cx);
    }

    /// Whether this is the project of this window.
    pub(in crate::workbench) fn shows_project(
        &self,
        project: &workspace::Project,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut all = cx.global::<Windows>().open.iter();
        let own = all.find(|open| open.view.entity_id() == cx.entity_id());
        own.is_some_and(|own| own.saved.shows(project))
    }

    /// Add these folders to the window, or remove them.
    pub(in crate::workbench) fn change_roots(
        &mut self,
        add: Vec<PathBuf>,
        remove: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project = &self.workspace.project;
        let has = |path: &Path| project.folders.iter().any(|folder| folder.path == path);
        let new: Vec<_> = add.into_iter().filter(|path| !has(path)).collect();
        if !new.is_empty() {
            if project.window.is_none() {
                return self.change_folders(None, new, w, cx);
            }
            // An empty window becomes one with these folders.
            return match workspace::Project::open(new) {
                Ok(project) => self.move_to(project, w, cx),
                Err(error) => self.message("error", format!("{error:#}"), cx),
            };
        }
        if remove.iter().any(|path| has(path)) {
            self.remove_folders(&remove, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_choice_or_macos_reuses_a_window() {
        assert!(wanted(&json!({KEY:"off"})) && !wanted(&json!({KEY:"on"})));
        assert_eq!(wanted(&json!({})), cfg!(target_os = "macos"));
    }

    #[test]
    fn the_process_that_was_used_last_answers() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("windows");
        let soon = Duration::from_millis(120);
        let nothing = Request::default();
        assert!(!call(&dir, &nothing, soon));
        let window = |id: &str, focused: bool| -> Saved {
            let place = json!({"frame":[1, 2, 600, 400], "focused":focused});
            serde_json::from_value(json!({"empty":id, "placement":place})).unwrap()
        };
        let (first, _) = Store::open(&dir)?;
        // It has no window yet.
        assert!(!call(&dir, &nothing, soon));
        first.write(&[window("a1", false)])?;
        thread::sleep(Duration::from_millis(20));
        let (second, _) = Store::open(&dir)?;
        second.write(&[window("b2", false)])?;

        let position = Pos {
            line: 2,
            character: 4,
        };
        let more = Request {
            add: vec!["one".into(), "two λ".into()],
            files: vec![("a".into(), None), ("b".into(), Some(position))],
            links: vec!["code-gpui://a.b/c".into()],
            ..Default::default()
        };
        let answer = |store: &Store, request: &Request| {
            thread::scope(|scope| {
                let asked = scope.spawn(|| call(&dir, request, PATIENCE));
                let start = Instant::now();
                loop {
                    let found = take(store.path());
                    if !found.is_empty() {
                        assert_eq!(found, std::slice::from_ref(request));
                        break;
                    }
                    assert!(start.elapsed() < PATIENCE, "Nobody called");
                    thread::sleep(Duration::from_millis(5));
                }
                asked.join().unwrap()
            })
        };
        assert!(answer(&second, &nothing) && take(first.path()).is_empty());
        // A window that has the keyboard counts more than the time.
        first.write(&[window("a1", true)])?;
        thread::sleep(Duration::from_millis(20));
        second.write(&[window("b2", false)])?;
        assert!(answer(&first, &more) && take(second.path()).is_empty());
        // Nobody answers, and nothing is left behind.
        assert!(!call(&dir, &more, soon) && take(first.path()).is_empty());
        // The versions before this one used a name without a number.
        fs::write(first.path().with_extension(store::WAKE), "")?;
        assert_eq!(take(first.path()), std::slice::from_ref(&nothing));
        // Ended processes cannot answer.
        drop((first, second));
        assert!(!call(&dir, &nothing, soon));
        Ok(())
    }

    #[test]
    fn a_report_comes_from_every_process() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("windows");
        let stores = [Store::open(&dir)?.0, Store::open(&dir)?.0];
        for store in &stores {
            store.write(&[Saved::lost("a1".into(), None)])?;
        }
        let texts = thread::scope(|scope| {
            let asked = scope.spawn(|| collect(&dir, PATIENCE));
            let start = Instant::now();
            while !asked.is_finished() {
                assert!(start.elapsed() < PATIENCE * 3, "No end");
                for (ix, store) in stores.iter().enumerate() {
                    for request in take(store.path()) {
                        let file = request.answer(store.path()).unwrap();
                        // The other thread must not find a file without its text.
                        let new = file.with_extension("new");
                        fs::write(&new, format!("number {ix}")).unwrap();
                        fs::rename(new, file).unwrap();
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
            asked.join().unwrap()
        });
        let mut texts = texts;
        texts.sort();
        assert_eq!(texts, ["number 0", "number 1"]);
        let left = fs::read_dir(&dir)?.flatten().map(|entry| entry.path());
        let left = left.filter(|path| {
            let end = path.extension().unwrap_or_default();
            end == ANSWER || end == store::WAKE
        });
        assert_eq!(left.count(), 0);

        let named = |name: &str| {
            let request = Request {
                report: Some(name.into()),
                ..Default::default()
            };
            request.answer(&dir.join("x.lock"))
        };
        assert_eq!(named("ab1.answer"), Some(dir.join("ab1.answer")));
        for wrong in ["../ab.answer", ".answer", "ab.lock", "a.b.answer"] {
            assert_eq!(named(wrong), None);
        }
        Ok(())
    }
}
