//! The program that draws pages, and the two pipes to it. Nobody else on this
//! computer can use them, unlike a port. It ends by itself when they close.
use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead as _, BufReader, PipeReader, PipeWriter, Write as _},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

/// Everything that a page of an editor doesn't need, or must not do by itself.
const OPTIONS: [&str; 17] = [
    "--headless=new",
    "--remote-debugging-pipe",
    "--no-first-run",
    "--no-default-browser-check",
    "--no-service-autorun",
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-default-apps",
    "--disable-extensions",
    "--disable-sync",
    "--disable-breakpad",
    "--metrics-recording-only",
    "--password-store=basic",
    "--font-render-hinting=none",
    // Pages work on behind others, as they do in tabs of the workbench.
    "--disable-background-timer-throttling",
    "--disable-backgrounding-occluded-windows",
    "--disable-renderer-backgrounding",
];
/// Pages of extensions often talk to a server on this computer.
const PAGES: [&str; 2] = [
    "--disable-features=Translate,MediaRouter,OptimizationHints,AutofillServerCommunication,\
        LocalNetworkAccessChecks,LocalNetworkAccessChecksWebSockets,BlockInsecurePrivateNetworkRequests",
    "--autoplay-policy=no-user-gesture-required",
];
/// Someone has to try again if a site does not answer.
const TABS: [&str; 2] = [
    "--disable-features=Translate,MediaRouter,OptimizationHints,AutofillServerCommunication",
    "--disable-auto-reload",
];

/// Sends to the browser from any thread.
#[derive(Clone)]
pub(super) struct Wire {
    out: mpsc::Sender<String>,
    last: Arc<AtomicU64>,
}

impl Wire {
    /// The answer has the same number.
    pub fn send(&self, session: Option<&str>, method: &str, params: Value) -> u64 {
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let mut call = serde_json::json!({"id": id, "method": method, "params": params});
        if let Some(session) = session {
            call["sessionId"] = session.into();
        }
        let _ = self.out.send(call.to_string());
        id
    }
}

/// Where a browser keeps what its pages store.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::webview) enum Home {
    /// Nowhere: these are pages of extensions and of the app itself.
    Pages,
    /// Nowhere either: these are private tabs.
    Private,
    /// Tabs find it again the next time.
    Folder(PathBuf),
}

/// What the program says.
pub(super) enum Heard {
    Message(Value),
    /// It could not start.
    Failed(String),
}

/// What goes away with a program, but only after it.
struct Kept {
    child: Child,
    _place: Place,
}

/// A browser needs a folder of its own.
enum Place {
    Temporary { _folder: Temporary },
    Lasting { _lock: Lock },
}

impl Kept {
    /// The program closes its files first, and then its folder is free.
    fn end(mut self) {
        for _ in 0..100 {
            if !matches!(self.child.try_wait(), Ok(None)) {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

enum State {
    Starting,
    Running(Kept),
    Over,
}

pub(super) struct Program(Arc<Mutex<State>>);

fn change(state: &Mutex<State>, to: State) -> State {
    let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
    std::mem::replace(&mut state, to)
}

impl Drop for Program {
    fn drop(&mut self) {
        if let State::Running(kept) = change(&self.0, State::Over) {
            thread::spawn(move || kept.end());
        }
    }
}

/// The folders that browsers of this window or another one of the same
/// program use.
static USED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn used() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    USED.lock().unwrap_or_else(|error| error.into_inner())
}

/// Only one browser can use a folder. Other programs see that in its file.
pub(super) struct Lock {
    pub folder: PathBuf,
    file: Option<fs::File>,
}

impl Drop for Lock {
    fn drop(&mut self) {
        self.file = None;
        used().retain(|folder| *folder != self.folder);
    }
}

/// The file that tells other programs who uses a folder.
pub(super) const LOCK: &str = "Code GPUI.lock";
/// How long the last browser of a folder may take to end.
const PATIENCE: Duration = Duration::from_secs(6);
/// So many programs can have tabs with the same storage at once. Each has
/// other cookies then.
const MOST_FOLDERS: usize = 8;

/// The folder itself, and others for more programs.
pub(super) fn folders(home: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    let home = home.to_owned();
    (1..=MOST_FOLDERS).map(move |number| match number {
        1 => home.join("Chromium"),
        _ => home.join(format!("Chromium {number}")),
    })
}

impl Lock {
    /// Nothing means that another program has it.
    pub fn take(folder: &Path) -> Result<Option<Self>> {
        let ends = Instant::now() + PATIENCE;
        // The one before can still be at its end.
        while used().iter().any(|used| used == folder) {
            if Instant::now() > ends {
                return Ok(None);
            }
            thread::sleep(Duration::from_millis(30));
        }
        fs::create_dir_all(folder)
            .with_context(|| format!("Cannot create the folder {}", folder.display()))?;
        let mut options = fs::File::options();
        let file = options.write(true).create(true).truncate(false);
        let file = file.open(folder.join(LOCK))?;
        match file.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(error)) => return Err(error.into()),
        }
        used().push(folder.to_owned());
        Ok(Some(Self {
            folder: folder.to_owned(),
            file: Some(file),
        }))
    }
}

/// A browser of Snap sees no hidden folders, and has a folder for temporary
/// files of its own. This one is for both sides.
fn shared(browser: &Path) -> Option<PathBuf> {
    let name = browser.strip_prefix("/snap/bin").ok()?;
    let home = std::env::home_dir()?;
    Some(home.join("snap").join(name).join("common/code-gpui"))
}

/// Where the folders of a storage are for this browser.
pub(super) fn home_of(browser: &Path, storage: &Path) -> PathBuf {
    let shared = shared(browser).zip(storage.file_name());
    shared.map_or_else(|| storage.to_owned(), |(shared, name)| shared.join(name))
}

/// What the names of temporary folders begin with.
const NAME: &str = "code-gpui-pages-";
/// A folder is new for so long.
const NEW: Duration = Duration::from_secs(60);

/// A folder that goes away again. The file in it says that someone needs it,
/// and is closed first.
pub(super) struct Temporary {
    _lock: fs::File,
    folder: TempDir,
}

impl Temporary {
    pub fn path(&self) -> &Path {
        self.folder.path()
    }
}

pub(super) fn temporary(browser: &Path) -> Result<Temporary> {
    static CLEAN: std::sync::Once = std::sync::Once::new();
    let place = shared(browser).unwrap_or_else(std::env::temp_dir);
    fs::create_dir_all(&place)?;
    CLEAN.call_once(|| {
        let place = place.clone();
        thread::spawn(move || clean(&place, NEW));
    });
    let folder = TempDir::with_prefix_in(NAME, &place)?;
    let lock = fs::File::create(folder.path().join(LOCK))?;
    lock.lock()?;
    Ok(Temporary {
        _lock: lock,
        folder,
    })
}

/// Remove the folders of browsers that ended together with the app. Another
/// window could still be making one that is this new.
fn clean(place: &Path, new: Duration) {
    let all = fs::read_dir(place).into_iter().flatten().flatten();
    for entry in all {
        let ours = entry.file_name().to_string_lossy().starts_with(NAME)
            && entry.file_type().is_ok_and(|kind| kind.is_dir());
        if !ours {
            continue;
        }
        let file = fs::File::options()
            .write(true)
            .open(entry.path().join(LOCK));
        let is_left = |file: fs::File| {
            let made = file.metadata().and_then(|facts| facts.modified());
            let age = made.ok().and_then(|made| made.elapsed().ok());
            age.is_some_and(|age| age >= new) && file.try_lock().is_ok()
        };
        if file.is_ok_and(is_left) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Settings of the browser that have no option. Someone who opens the folder
/// with a browser of their own can have changed them.
fn prefer(folder: &Path, settings: &Value) -> Result<()> {
    let folder = folder.join("Default");
    let file = folder.join("Preferences");
    if file.exists() {
        return Ok(());
    }
    fs::create_dir_all(&folder)?;
    Ok(fs::write(file, settings.to_string())?)
}

impl Home {
    /// Pages of extensions run no scripts in documents.
    fn settings(&self) -> Value {
        if *self == Self::Pages {
            let mut sites = json!({});
            sites[format!("{}:443,*", super::PAPER)] = json!({"setting": 2});
            let scripts = json!({"exceptions": {"javascript": sites}});
            return json!({"profile": {"content_settings": scripts}});
        }
        json!({
            "autofill": {"credit_card_enabled": false, "profile_enabled": false},
            "credentials_enable_service": false,
            "profile": {"password_manager_enabled": false},
        })
    }

    fn options(&self) -> &'static [&'static str] {
        match self {
            Self::Pages => &PAGES,
            Self::Private | Self::Folder(_) => &TABS,
        }
    }

    /// A folder that no other browser uses.
    fn place(&self, browser: &Path) -> Result<(PathBuf, Place)> {
        let (folder, place) = match self {
            Self::Pages | Self::Private => {
                let made = temporary(browser)?;
                let folder = made.path().to_owned();
                (folder, Place::Temporary { _folder: made })
            }
            Self::Folder(home) => {
                let home = home_of(browser, home);
                let mut locks = folders(&home).map(|folder| Lock::take(&folder));
                let lock = locks.find_map(Result::transpose);
                let lock = lock.context("Too many programs use this storage")??;
                (lock.folder.clone(), Place::Lasting { _lock: lock })
            }
        };
        prefer(&folder, &self.settings())?;
        Ok((folder, place))
    }
}

/// Start a browser in the background. The messages come in their order. The
/// receiver closes when the browser ends.
pub(super) fn start(
    browser: PathBuf,
    home: Home,
    scale: f32,
) -> Result<(Program, Wire, async_channel::Receiver<Heard>)> {
    let (out, to_send) = mpsc::channel::<String>();
    let (heard, hears) = async_channel::unbounded();
    let program = Program(Arc::new(Mutex::new(State::Starting)));
    let state = program.0.clone();
    thread::Builder::new()
        .name("pages: write".into())
        .spawn(move || {
            let (into, from) = match run(&browser, &home, scale, &state) {
                Ok(Some(pipes)) => pipes,
                Ok(None) => return,
                Err(error) => {
                    let _ = heard.send_blocking(Heard::Failed(format!("{error:#}")));
                    return;
                }
            };
            let reads = thread::Builder::new().name("pages: read".into());
            if reads.spawn(move || read(from, &heard)).is_ok() {
                write(into, &to_send);
            }
        })?;
    let last = Arc::default();
    Ok((program, Wire { out, last }, hears))
}

/// Nothing if nobody wants the browser anymore.
fn run(
    browser: &Path,
    home: &Home,
    scale: f32,
    state: &Mutex<State>,
) -> Result<Option<(PipeWriter, PipeReader)>> {
    let (folder, place) = home.place(browser)?;
    let is_over = |state: &State| matches!(state, State::Over);
    if is_over(&state.lock().unwrap_or_else(|error| error.into_inner())) {
        return Ok(None);
    }
    let mut command = Command::new(browser);
    command
        .args(OPTIONS)
        .args(home.options())
        .arg(format!("--force-device-scale-factor={scale}"))
        .arg(format!("--user-data-dir={}", folder.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let (child, into, from) =
        spawn(&mut command).with_context(|| format!("Cannot start {}", browser.display()))?;
    let kept = Kept {
        child,
        _place: place,
    };
    let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
    if is_over(&state) {
        drop((state, into, from));
        kept.end();
        return Ok(None);
    }
    *state = State::Running(kept);
    Ok(Some((into, from)))
}

fn write(mut into: PipeWriter, to_send: &mpsc::Receiver<String>) {
    for text in to_send {
        let mut bytes = text.into_bytes();
        bytes.push(0);
        if into.write_all(&bytes).is_err() {
            break;
        }
    }
}

fn read(from: PipeReader, heard: &async_channel::Sender<Heard>) {
    let mut from = BufReader::with_capacity(256 * 1024, from);
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match from.read_until(0, &mut bytes) {
            Ok(1..) if bytes.pop() == Some(0) => {}
            _ => break,
        }
        if let Ok(message) = serde_json::from_slice(&bytes)
            && heard.send_blocking(Heard::Message(message)).is_err()
        {
            break;
        }
    }
}

/// The browser reads from file 3, and writes to file 4.
#[cfg(unix)]
fn spawn(command: &mut Command) -> std::io::Result<(Child, PipeWriter, PipeReader)> {
    use std::os::{fd::AsRawFd, unix::process::CommandExt};
    let (theirs, into) = std::io::pipe()?;
    let (from, answers) = std::io::pipe()?;
    let ends = [theirs.as_raw_fd(), answers.as_raw_fd()];
    let place = move || {
        let checked = |file: i32| match file {
            -1 => Err(std::io::Error::last_os_error()),
            file => Ok(file),
        };
        // One of them can have the number that the other one needs.
        // SAFETY: These calls are allowed between fork and exec, and both
        // files are open until then.
        unsafe {
            let first = checked(libc::fcntl(ends[0], libc::F_DUPFD_CLOEXEC, 10))?;
            let second = checked(libc::fcntl(ends[1], libc::F_DUPFD_CLOEXEC, 10))?;
            checked(libc::dup2(first, 3))?;
            checked(libc::dup2(second, 4))?;
        }
        Ok(())
    };
    // SAFETY: As above, and it takes no memory and no locks.
    let child = unsafe { command.pre_exec(place) }.spawn()?;
    Ok((child, into, from))
}

/// Here the browser has to know the numbers of its two ends.
#[cfg(windows)]
fn spawn(command: &mut Command) -> std::io::Result<(Child, PipeWriter, PipeReader)> {
    use ::windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
    use std::os::windows::io::AsRawHandle;
    let (theirs, into) = std::io::pipe()?;
    let (from, answers) = std::io::pipe()?;
    let ends = [theirs.as_raw_handle(), answers.as_raw_handle()];
    for end in ends {
        // SAFETY: Both are open.
        unsafe { SetHandleInformation(HANDLE(end), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
            .map_err(std::io::Error::other)?;
    }
    let [first, second] = ends.map(|end| end as usize);
    command.arg(format!("--remote-debugging-io-pipes={first},{second}"));
    Ok((command.spawn()?, into, from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn a_folder_has_only_one_browser() {
        let home = tempfile::tempdir().unwrap();
        let place = || {
            let kept = Home::Folder(home.path().into());
            kept.place(Path::new("/usr/bin/chromium")).unwrap()
        };
        let (first, one) = place();
        assert_eq!(first, home.path().join("Chromium"));
        assert!(first.join("Default/Preferences").is_file());
        // The next one waits until the first has ended.
        let ends = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            drop(one);
        });
        let next = Lock::take(&first).unwrap().unwrap();
        ends.join().unwrap();
        // Another program takes another folder.
        used().retain(|folder| *folder != first);
        assert!(Lock::take(&first).unwrap().is_none());
        let (second, two) = place();
        assert_eq!(second, home.path().join("Chromium 2"));
        drop((next, two));
        assert!(Lock::take(&second).unwrap().is_some());

        let snap = home_of(
            Path::new("/snap/bin/chromium"),
            Path::new("/me/.app/global"),
        );
        assert!(snap.ends_with("snap/chromium/common/code-gpui/global"));
    }

    #[test]
    fn folders_that_nobody_needs_go_away() {
        let place = tempfile::tempdir().unwrap();
        let folder = |name: &str, lock: bool| {
            let folder = place.path().join(name);
            fs::create_dir_all(folder.join("Default")).unwrap();
            let file = lock.then(|| fs::File::create(folder.join(LOCK)).unwrap());
            (folder, file)
        };
        let (left, _) = folder("code-gpui-pages-a", true);
        let (used, file) = folder("code-gpui-pages-b", true);
        file.as_ref().unwrap().lock().unwrap();
        let (new, _) = folder("code-gpui-pages-c", false);
        let (other, _) = folder("other", true);
        clean(place.path(), NEW);
        assert!(left.exists());
        clean(place.path(), Duration::ZERO);
        let there = [&left, &used, &new, &other].map(|folder| folder.exists());
        assert_eq!(there, [false, true, true, true]);
        drop(file);
        clean(place.path(), Duration::ZERO);
        assert!(!used.exists());
    }

    #[test]
    fn settings_stay_as_they_are() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("Default/Preferences");
        prefer(folder.path(), &Home::Private.settings()).unwrap();
        assert!(
            fs::read_to_string(&file)
                .unwrap()
                .contains("password_manager_enabled")
        );
        fs::write(&file, "{}").unwrap();
        prefer(folder.path(), &Home::Private.settings()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "{}");
        assert!(
            Home::Pages
                .settings()
                .to_string()
                .contains("vscode-paper.local:443,*")
        );
    }

    #[test]
    fn messages_end_with_a_zero() {
        let (from, mut into) = std::io::pipe().unwrap();
        let (heard, hears) = async_channel::unbounded();
        let reads = thread::spawn(move || read(from, &heard));
        into.write_all(b"{\"id\":1}\0{\"te").unwrap();
        into.write_all("xt\":\"ü\"}\0no\0{\"half\":".as_bytes())
            .unwrap();
        drop(into);
        reads.join().unwrap();
        let all: Vec<Value> = std::iter::from_fn(|| match hears.try_recv().ok()? {
            Heard::Message(message) => Some(message),
            Heard::Failed(_) => None,
        })
        .collect();
        assert_eq!(
            all,
            [
                serde_json::json!({"id": 1}),
                serde_json::json!({"text": "ü"})
            ]
        );
        assert!(hears.is_closed());

        let (from, into) = std::io::pipe().unwrap();
        let (out, to_send) = mpsc::channel();
        let wire = Wire {
            out,
            last: Arc::default(),
        };
        assert_eq!(wire.send(None, "A.b", serde_json::json!({})), 1);
        assert_eq!(
            wire.clone()
                .send(Some("S"), "C.d", serde_json::json!({"e": 1})),
            2
        );
        drop(wire);
        write(into, &to_send);
        let text = std::io::read_to_string(from).unwrap();
        let first = r#"{"id":1,"method":"A.b","params":{}}"#;
        let second = r#"{"id":2,"method":"C.d","params":{"e":1},"sessionId":"S"}"#;
        assert_eq!(text, format!("{first}\0{second}\0"));
    }
}
