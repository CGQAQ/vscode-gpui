//! The connection to another computer. A process of its own holds it, which
//! contains the client of VS Code. Both sides write lines of JSON. The bytes
//! of a file follow the line that says how many there are.
use super::{
    code::Order,
    known::{self, Row},
    provided,
    shells::{self, Told},
};
use crate::host;
use anyhow::{Context as _, Result, anyhow};
use async_channel::{Receiver, Sender};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, ErrorKind, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, RwLock, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

/// The text of a file, or anything else that was asked for.
#[derive(Debug, Default)]
pub struct Answer {
    pub value: Value,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum State {
    /// Also after a loss. Then nothing has come for `quiet` milliseconds.
    Connecting {
        #[serde(default)]
        quiet: u64,
    },
    Connected {
        /// The home folder of the user, where the server says it.
        home: Option<String>,
        /// What runs there, such as `Linux`.
        system: Option<String>,
        /// The file that the server has for the settings of the user.
        settings: Option<String>,
        /// Nobody can change these files, and what an extension says about it.
        #[serde(default)]
        readonly: bool,
        why: Option<String>,
    },
    Lost {
        #[serde(default)]
        quiet: u64,
    },
    /// The next try comes after so many seconds.
    Waiting { seconds: u64 },
    /// No extension provides the files. One can still come.
    Missing,
    /// There won't be another try.
    Failed {
        text: String,
        /// The extension has told the user already.
        #[serde(default)]
        handled: bool,
    },
}

/// What happens without a question.
#[derive(Debug)]
pub enum Event {
    /// Where does the server listen? The resolver of an extension knows.
    Address {
        attempt: u64,
    },
    State(State),
    /// The rows of a folder have come.
    Listed,
    /// What other programs have done, with the paths of the other computer.
    Changed(Vec<(Change, String)>),
    /// Why nobody can tell what changes.
    Unwatched(String),
    /// A program in a terminal has printed where a browser can reach it.
    Printed {
        host: String,
        port: u16,
    },
    /// Someone has started `code` in a terminal. It waits for an answer.
    Code {
        request: u64,
        order: Order,
    },
    Log(String),
}

/// In the order in which VS Code numbers them.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(try_from = "u8")]
pub enum Change {
    Updated,
    Added,
    Deleted,
}

impl TryFrom<u8> for Change {
    type Error = String;

    fn try_from(value: u8) -> Result<Self, String> {
        Ok(match value {
            0 => Self::Updated,
            1 => Self::Added,
            2 => Self::Deleted,
            _ => return Err(format!("Unknown change {value}")),
        })
    }
}

/// A folder with everything in it, or a file. An extension gets the whole
/// address in place of a path.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Watched {
    pub path: String,
    pub recursive: bool,
    pub excludes: Vec<String>,
}

#[derive(Deserialize)]
struct Problem {
    #[serde(default)]
    code: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Line {
    Address {
        attempt: u64,
    },
    State {
        #[serde(flatten)]
        state: State,
    },
    Answer {
        id: u64,
        #[serde(default)]
        value: Value,
        bytes: Option<usize>,
        error: Option<Problem>,
    },
    Changed {
        changes: Vec<(Change, String)>,
    },
    Unwatched {
        text: String,
    },
    Printed {
        host: String,
        port: u16,
    },
    Code {
        request: u64,
        #[serde(flatten)]
        order: Order,
    },
    Log {
        text: String,
    },
    Terminal {
        terminal: u64,
        bytes: Option<usize>,
        #[serde(flatten)]
        told: Told,
    },
}

enum Asked {
    Answer(Sender<io::Result<Answer>>),
    Listing(PathBuf),
    /// A program in the terminal with this number.
    Terminal(u64),
}

/// Nothing is left of it when nobody answers any more.
type Waiting = Arc<Mutex<Option<HashMap<u64, Asked>>>>;

pub struct Link {
    pub authority: String,
    lines: mpsc::Sender<Vec<u8>>,
    waiting: Waiting,
    next: AtomicU64,
    child: Option<Arc<Mutex<Child>>>,
    /// The extension host answers for the files of an extension.
    host: Option<Asks>,
    /// Its files can't be reached this way any more.
    failed: Arc<AtomicBool>,
    /// The other computer answers right now, as far as anybody knows.
    open: Arc<AtomicBool>,
}

/// How questions about the files of an extension get to it.
struct Asks {
    key: String,
    sender: host::Sender,
}

/// Hears the answers of an extension host for one scheme.
pub struct Ear {
    key: String,
    waiting: Waiting,
    tell: Sender<Event>,
    failed: Arc<AtomicBool>,
}

impl Ear {
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The scheme as the extension host writes it.
    pub fn scheme(&self) -> &str {
        provided::scheme_in(&self.key)
    }

    /// A line like those of the other process, with the bytes that follow it.
    pub fn hear(&self, line: &Value, content: &[u8]) {
        let mut input = line.to_string().into_bytes();
        input.push(b'\n');
        input.extend(content);
        if let Err(error) = read(&input[..], &self.waiting, &self.tell, &self.failed, |_| ()) {
            let _ = self.tell.try_send(Event::Log(error.to_string()));
        }
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        self.failed.store(true, Ordering::Relaxed);
        unanswered(&self.waiting);
        let _ = self.tell.try_send(Event::State(State::Failed {
            text: "The extension host has ended.".into(),
            handled: true,
        }));
    }
}

/// Nobody answers any more.
fn unanswered(waiting: &Waiting) {
    let left = waiting.lock().unwrap().take();
    for asked in left.unwrap_or_default().into_values() {
        match asked {
            Asked::Listing(folder) => known::unanswered(&folder),
            Asked::Terminal(number) => shells::answered(number, Err(None)),
            Asked::Answer(_) => {}
        }
    }
}

static LINKS: RwLock<Vec<Weak<Link>>> = RwLock::new(vec![]);

/// The connection for a marked path. Every window of a computer has its own,
/// and any of them will do.
pub fn to(path: &Path) -> io::Result<Arc<Link>> {
    if let Some(key) = provided::key(path) {
        return provides(key).ok_or_else(|| {
            let text = format!("No extension provides {} now.", super::full_label(path));
            io::Error::new(ErrorKind::NotConnected, text)
        });
    }
    let authority = super::authority(path).unwrap_or_default();
    known_by(authority).ok_or_else(|| {
        let text = format!("There is no connection to {authority}.");
        io::Error::new(ErrorKind::NotConnected, text)
    })
}

/// How the other side calls a file.
pub fn name(path: &Path) -> Option<String> {
    match provided::key(path) {
        Some(_) => super::uri(path),
        None => super::there(path),
    }
}

fn known_by(authority: &str) -> Option<Arc<Link>> {
    open(|link| link.authority == authority)
}

fn provides(key: &str) -> Option<Arc<Link>> {
    open(|link| link.host.as_ref().is_some_and(|host| host.key == key))
}

fn open(is_it: impl Fn(&Link) -> bool) -> Option<Arc<Link>> {
    let links = LINKS.read().unwrap_or_else(|lock| lock.into_inner());
    let mut open = links.iter().filter_map(Weak::upgrade);
    open.find(|link| is_it(link) && !link.failed.load(Ordering::Relaxed))
}

fn add(link: &Arc<Link>) {
    let mut links = LINKS.write().unwrap_or_else(|lock| lock.into_inner());
    links.retain(|link| link.strong_count() > 0);
    links.push(Arc::downgrade(link));
}

/// Whether that computer can be reached right now.
pub fn is_open(authority: &str) -> bool {
    known_by(authority).is_some_and(|link| link.open.load(Ordering::Relaxed))
}

/// The server names its errors as VS Code does.
fn error(problem: &Problem) -> io::Error {
    let kind = match problem.code.as_str() {
        "EntryNotFound" => ErrorKind::NotFound,
        "EntryExists" => ErrorKind::AlreadyExists,
        "EntryNotADirectory" => ErrorKind::NotADirectory,
        "EntryIsADirectory" => ErrorKind::IsADirectory,
        "EntryExceedsStorageQuota" => ErrorKind::StorageFull,
        "EntryTooLarge" => ErrorKind::FileTooLarge,
        "EntryWriteLocked" => ErrorKind::ReadOnlyFilesystem,
        "NoPermissions" => ErrorKind::PermissionDenied,
        _ => ErrorKind::Other,
    };
    io::Error::new(kind, problem.text.clone())
}

/// The rows of a folder, and the names that a path can't have here.
pub fn rows(value: &Value) -> (Vec<Row>, Vec<&str>) {
    let mut others = vec![];
    let rows = value.as_array().into_iter().flatten();
    let row = |row| -> Option<Row> {
        let row: &Value = row;
        let (name, kind) = (row[0].as_str()?, row[1].as_u64()?);
        if !super::usable(name) {
            others.push(name);
            return None;
        }
        Some(Row {
            name: name.into(),
            folder: kind & 2 != 0,
            link: kind & 64 != 0,
        })
    };
    let rows = rows.filter_map(row).collect();
    (rows, others)
}

impl Link {
    pub fn start(authority: &str) -> Result<(Arc<Self>, Receiver<Event>)> {
        let dist = host::dist().context("The extension host is missing")?;
        let mut command = Command::new(host::node()?);
        command.arg(dist.join("link.mjs")).current_dir(&dist);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("Could not start the connection with Node.js 24")?;
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let (lines, input) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || {
            while let Ok(line) = input.recv() {
                if stdin.write_all(&line).and_then(|()| stdin.flush()).is_err() {
                    break;
                }
            }
        });
        let (tell, events) = async_channel::unbounded();
        let waiting = Waiting::new(Mutex::new(Some(HashMap::new())));
        let failed = Arc::new(AtomicBool::new(false));
        let open = Arc::new(AtomicBool::new(false));
        let link = Arc::new(Self {
            authority: authority.into(),
            lines,
            waiting: waiting.clone(),
            next: AtomicU64::new(1),
            child: Some(Arc::new(Mutex::new(child))),
            host: None,
            failed: failed.clone(),
            open: open.clone(),
        });
        let log = tell.clone();
        thread::spawn(move || {
            for text in BufReader::new(stderr).lines().map_while(Result::ok) {
                let _ = log.try_send(Event::Log(text));
            }
        });
        thread::spawn(move || {
            let states = |state: &State| {
                let is_open = matches!(state, State::Connected { .. });
                open.store(is_open, Ordering::Relaxed);
            };
            let ended = read(BufReader::new(stdout), &waiting, &tell, &failed, states);
            open.store(false, Ordering::Relaxed);
            unanswered(&waiting);
            if !failed.swap(true, Ordering::Relaxed) {
                let text = match ended {
                    Ok(()) => "The connection has ended.".into(),
                    Err(error) => format!("The connection has ended. {error:#}"),
                };
                let _ = tell.try_send(Event::State(State::Failed {
                    text,
                    handled: false,
                }));
            }
        });
        add(&link);
        link.send(&json!({"type": "start", "authority": authority}), None);
        Ok((link, events))
    }

    /// The way to an extension that provides files. `key` is the scheme in the
    /// paths of the window.
    pub fn provide(key: &str, sender: host::Sender) -> (Arc<Self>, Ear, Receiver<Event>) {
        Self::asking(key, "", sender)
    }

    /// Something in a test that answers like another computer.
    #[cfg(test)]
    pub fn pretend(authority: &str, sender: host::Sender) -> (Arc<Self>, Ear, Receiver<Event>) {
        Self::asking("", authority, sender)
    }

    fn asking(
        key: &str,
        authority: &str,
        sender: host::Sender,
    ) -> (Arc<Self>, Ear, Receiver<Event>) {
        let (tell, events) = async_channel::unbounded();
        let waiting = Waiting::new(Mutex::new(Some(HashMap::new())));
        let failed = Arc::new(AtomicBool::new(false));
        let link = Arc::new(Self {
            authority: authority.into(),
            lines: mpsc::channel().0,
            waiting: waiting.clone(),
            next: AtomicU64::new(1),
            child: None,
            host: Some(Asks {
                key: key.into(),
                sender,
            }),
            failed: failed.clone(),
            // The extension is there as long as the window is.
            open: Arc::new(AtomicBool::new(true)),
        });
        add(&link);
        let ear = Ear {
            key: key.into(),
            waiting,
            tell,
            failed,
        };
        (link, ear, events)
    }

    fn send(&self, value: &Value, bytes: Option<&[u8]>) {
        if let Some(host) = &self.host {
            use base64::prelude::*;
            let scheme = provided::scheme_in(&host.key);
            let mut message = json!({"type": "provided", "scheme": scheme, "ask": value});
            if let Some(bytes) = bytes {
                message["content"] = BASE64_STANDARD.encode(bytes).into();
            }
            let _ = host.sender.send(message);
            return;
        }
        let mut line = value.to_string().into_bytes();
        line.push(b'\n');
        line.extend(bytes.unwrap_or_default());
        let _ = self.lines.send(line);
    }

    /// Say where the server listens, or why nobody knows.
    pub fn answer_address(&self, mut answer: Value) {
        answer["type"] = "address".into();
        self.send(&answer, None);
    }

    /// What `code` prints over there, or why this can't be done.
    pub fn answer_code(&self, request: u64, answer: Result<String, String>) {
        let mut said = json!({"type": "answers", "id": 0, "request": request});
        match answer {
            Ok(text) => said["text"] = text.into(),
            Err(error) => said["error"] = error.into(),
        }
        self.send(&said, None);
    }

    /// Its process ends with an error. `child` can be a program that only has
    /// started Node.js.
    #[cfg(feature = "smoke")]
    pub fn crash(&self) {
        let _ = self.lines.send(b"?\n".into());
    }

    /// Try to connect again without the rest of the pause.
    pub fn hurry(&self) {
        self.send(&json!({"type": "now"}), None);
    }

    fn put(&self, asked: Asked) -> Option<u64> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.waiting.lock().unwrap().as_mut()?.insert(id, asked);
        Some(id)
    }

    /// Ask for the rows of a folder. They go to `known`.
    pub fn list(&self, folder: &Path) -> bool {
        let Some(there) = name(folder) else {
            return false;
        };
        let Some(id) = self.put(Asked::Listing(folder.to_owned())) else {
            return false;
        };
        self.send(&json!({"type": "list", "id": id, "path": there}), None);
        true
    }

    /// Hear of changes to these, and of no others any more.
    pub fn watch(&self, wanted: &[Watched]) {
        self.send(&json!({"type": "watch", "id": 0, "wanted": wanted}), None);
    }

    /// Ask something about a file. The receiver closes without an answer when
    /// the connection ends for good.
    pub fn ask(
        &self,
        what: &str,
        path: &Path,
        mut more: Value,
        bytes: Option<&[u8]>,
    ) -> Receiver<io::Result<Answer>> {
        let (tell, answer) = async_channel::bounded(1);
        let Some(there) = name(path) else {
            let _ = tell.try_send(Err(ErrorKind::InvalidInput.into()));
            return answer;
        };
        if more.is_null() {
            more = json!({});
        }
        // These say which question it is, so they would hide such a field.
        debug_assert!(
            ["type", "id", "path", "bytes"]
                .iter()
                .all(|name| more.get(name).is_none())
        );
        let Some(id) = self.put(Asked::Answer(tell)) else {
            return answer;
        };
        more["type"] = what.into();
        more["id"] = id.into();
        more["path"] = there.into();
        if let Some(bytes) = bytes {
            more["bytes"] = bytes.len().into();
        }
        self.send(&more, bytes);
        answer
    }

    /// Start a program in a terminal, or find it again. The answer goes to
    /// `shells`. False if there won't be one.
    pub(super) fn ask_terminal(&self, what: &str, number: u64, mut question: Value) -> bool {
        let Some(id) = self.put(Asked::Terminal(number)) else {
            return false;
        };
        question["type"] = what.into();
        question["id"] = id.into();
        question["terminal"] = number.into();
        self.send(&question, None);
        true
    }

    /// Something for a terminal that needs no answer. False if nobody hears it.
    pub(super) fn tell_terminal(&self, what: &str, number: u64, mut more: Value) -> bool {
        more["type"] = what.into();
        more["id"] = 0.into();
        more["terminal"] = number.into();
        self.send(&more, None);
        !self.failed.load(Ordering::Relaxed)
    }
}

fn read(
    mut input: impl BufRead,
    waiting: &Waiting,
    tell: &Sender<Event>,
    failed: &AtomicBool,
    states: impl Fn(&State),
) -> Result<()> {
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            return Ok(());
        }
        // Its parts are texts of another computer, so the log leaves them out.
        let parsed = serde_json::from_str(&line).map_err(|_| anyhow!("Unreadable answer"))?;
        let event = match parsed {
            Line::Address { attempt } => Event::Address { attempt },
            Line::State { state } => {
                states(&state);
                if matches!(state, State::Failed { .. }) {
                    failed.store(true, Ordering::Relaxed);
                }
                Event::State(state)
            }
            Line::Log { text } => Event::Log(text),
            Line::Changed { changes } => Event::Changed(changes),
            Line::Unwatched { text } => Event::Unwatched(text),
            Line::Printed { host, port } => Event::Printed { host, port },
            Line::Code { request, order } => Event::Code { request, order },
            Line::Terminal {
                terminal,
                bytes,
                told,
            } => {
                let mut content = vec![0; bytes.unwrap_or_default()];
                input.read_exact(&mut content)?;
                shells::told(terminal, told, content);
                continue;
            }
            Line::Answer {
                id,
                value,
                bytes,
                error: problem,
            } => {
                let mut content = vec![0; bytes.unwrap_or_default()];
                input.read_exact(&mut content)?;
                let asked = (waiting.lock().unwrap().as_mut()).and_then(|asked| asked.remove(&id));
                match (asked, problem) {
                    (Some(Asked::Listing(folder)), problem) => {
                        let mut fault = None;
                        let found = if let Some(problem) = problem {
                            // A folder that is gone has no rows. Otherwise
                            // nobody knows whether they are still right.
                            let is_gone = problem.code == "EntryNotFound";
                            let _ = tell.try_send(Event::Log(problem.text.clone()));
                            fault = Some(problem.text);
                            is_gone.then(Vec::new)
                        } else {
                            let (rows, others) = rows(&value);
                            for name in others {
                                let folder = super::label(&folder);
                                let text =
                                    format!("{name:?} in {folder} can't be shown on this system.");
                                let _ = tell.try_send(Event::Log(text));
                            }
                            Some(rows)
                        };
                        let is_new = known::arrived(&folder, found);
                        if !(known::failed(&folder, fault) || is_new) {
                            continue;
                        }
                        Event::Listed
                    }
                    (Some(Asked::Terminal(number)), problem) => {
                        let lost = failed.load(Ordering::Relaxed);
                        let problem = problem.map(|problem| (!lost).then_some(problem.text));
                        shells::answered(number, problem.map_or(Ok(&value), Err));
                        continue;
                    }
                    (Some(Asked::Answer(sender)), problem) => {
                        let _ = sender.try_send(match problem {
                            // This says nothing about the file.
                            Some(problem) if failed.load(Ordering::Relaxed) => {
                                Err(io::Error::new(ErrorKind::NotConnected, problem.text))
                            }
                            Some(problem) => Err(error(&problem)),
                            None => Ok(Answer {
                                value,
                                bytes: content,
                            }),
                        });
                        continue;
                    }
                    (None, _) => continue,
                }
            }
        };
        if tell.try_send(event).is_err() {
            return Ok(());
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // The process says goodbye to the server when its input ends.
        self.lines = mpsc::channel().0;
        if let Some(Asks { key, .. }) = &self.host {
            if provides(key).is_none() {
                known::forget_provided(key);
            }
            return;
        }
        let (child, authority) = (self.child.take(), self.authority.clone());
        thread::spawn(move || {
            // Another window may still show the same computer.
            if known_by(&authority).is_none() {
                known::forget(&authority);
            }
            let Some(child) = child else { return };
            let mut child = child.lock().unwrap();
            for _ in 0..50 {
                if let Ok(Some(_)) = child.try_wait() {
                    return;
                }
                thread::sleep(Duration::from_millis(40));
            }
            let _ = child.kill();
            let _ = child.wait();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Link {
        /// One that has ended already.
        pub(in crate::remote) fn unreachable() -> Arc<Self> {
            let mut command = Command::new(if cfg!(windows) { "whoami" } else { "true" });
            let child = command.stdout(Stdio::null()).spawn().unwrap();
            Arc::new(Self {
                authority: "test+gone".into(),
                lines: mpsc::channel().0,
                waiting: Waiting::default(),
                next: AtomicU64::new(1),
                child: Some(Arc::new(Mutex::new(child))),
                host: None,
                failed: Arc::new(AtomicBool::new(true)),
                open: Arc::default(),
            })
        }
    }

    #[test]
    fn answers_find_their_questions() {
        let waiting = Waiting::new(Mutex::new(Some(HashMap::new())));
        let put = |id, asked| waiting.lock().unwrap().as_mut().unwrap().insert(id, asked);
        let (tell, events) = async_channel::unbounded();
        let ask = |id| {
            let (tell, answer) = async_channel::bounded(1);
            put(id, Asked::Answer(tell));
            answer
        };
        let (file, missing, last) = (ask(1), ask(2), ask(3));
        let folder = crate::remote::path("test+link", "/work").unwrap();
        put(4, Asked::Listing(folder.clone()));
        let mut input = b"{\"type\":\"address\",\"attempt\":1}\n\
            {\"type\":\"answer\",\"id\":1,\"bytes\":4}\na\n{\n\
            {\"type\":\"answer\",\"id\":2,\"error\":{\"code\":\"EntryNotFound\",\"text\":\"No file\"}}\n\
            {\"type\":\"answer\",\"id\":4,\"value\":[[\"a\",1],[\"b\",2],[\"c\",66],[\"d\",64],[\"a/b\",1]]}\n\
            {\"type\":\"state\",\"state\":\"waiting\",\"seconds\":5}\n"
            .to_vec();
        let failed = AtomicBool::new(false);
        read(&input[..], &waiting, &tell, &failed, |_| ()).unwrap();
        assert!(!failed.load(Ordering::Relaxed));
        assert_eq!(file.try_recv().unwrap().unwrap().bytes, b"a\n{\n");
        let error = missing.try_recv().unwrap().unwrap_err();
        assert_eq!(
            (error.kind(), error.to_string().as_str()),
            (ErrorKind::NotFound, "No file")
        );
        assert!(last.try_recv().is_err());
        assert!(matches!(
            events.try_recv(),
            Ok(Event::Address { attempt: 1 })
        ));
        // A name like this would lead out of the folder.
        assert!(matches!(events.try_recv(), Ok(Event::Log(text)) if text.contains("a/b")));
        assert!(matches!(events.try_recv(), Ok(Event::Listed)));
        let rows = known::list(&folder).unwrap();
        let rows: Vec<_> = (rows.iter())
            .map(|row| (&*row.name, row.folder, row.link))
            .collect();
        assert_eq!(
            rows,
            [
                ("a", false, false),
                ("b", true, false),
                ("c", true, true),
                ("d", false, true)
            ]
        );
        assert!(matches!(
            events.try_recv(),
            Ok(Event::State(State::Waiting { seconds: 5 }))
        ));
        known::forget("test+link");

        // This error comes from the lost connection and not from a file.
        let cut = ask(5);
        input = b"{\"type\":\"state\",\"state\":\"failed\",\"text\":\"Gone\",\"handled\":false}\n\
            {\"type\":\"answer\",\"id\":5,\"error\":{\"code\":\"\",\"text\":\"Gone\"}}\n"
            .to_vec();
        read(&input[..], &waiting, &tell, &failed, |_| ()).unwrap();
        let error = cut.try_recv().unwrap().unwrap_err();
        assert_eq!(error.kind(), ErrorKind::NotConnected);

        // What a terminal prints can look like a line.
        input = b"{\"type\":\"terminal\",\"terminal\":0,\"chars\":3,\"bytes\":3}\n{}\n\
            {\"type\":\"terminal\",\"terminal\":0,\"pid\":4}\n{\"type\":\"log\",\"text\":\"Next\"}\n"
            .to_vec();
        read(&input[..], &waiting, &tell, &failed, |_| ()).unwrap();
        while let Ok(event) = events.try_recv() {
            if let Event::Log(text) = event {
                assert_eq!(text, "Next");
                break;
            }
        }
        assert!(events.is_empty());

        // The rest of a file never arrives.
        input = b"{\"type\":\"answer\",\"id\":3,\"bytes\":4}\na".to_vec();
        assert!(read(&input[..], &waiting, &tell, &failed, |_| ()).is_err());
    }

    #[test]
    fn an_extension_answers_in_place_of_a_computer() {
        let file = provided::folder("test-link:/a%20b.txt").unwrap();
        assert_eq!(
            to(&file).err().unwrap().to_string(),
            "No extension provides test-link:/a b.txt now."
        );
        let (sender, input) = host::queue::channel(|| {});
        let (link, ear, events) = Link::provide("test-link", sender);
        assert_eq!(ear.scheme(), "test-link");
        let answer = to(&file)
            .unwrap()
            .ask("write", &file, json!({"fresh": true}), Some(b"hi"));
        assert!(to(&provided::folder("test-other:/").unwrap()).is_err());
        ear.hear(
            &json!({"type": "answer", "id": 1, "value": {"size": 2}, "bytes": 3}),
            b"a\nb",
        );
        let answer = answer.try_recv().unwrap().unwrap();
        assert_eq!(
            (answer.value, &*answer.bytes),
            (json!({"size": 2}), &b"a\nb"[..])
        );

        let folder = provided::folder("test-link:/").unwrap();
        assert!(link.list(&folder));
        ear.hear(
            &json!({"type": "answer", "id": 2, "error": {"code": "", "text": "No way"}}),
            &[],
        );
        assert_eq!(known::fault(&folder).as_deref(), Some("No way"));
        ear.hear(&json!({"type": "state", "state": "missing"}), &[]);
        let last = std::iter::from_fn(|| events.try_recv().ok()).last();
        assert!(matches!(last, Some(Event::State(State::Missing))));

        let answer = link.ask("stat", &file, Value::Null, None);
        drop(ear);
        assert!(answer.try_recv().is_err() && to(&file).is_err());
        assert!(matches!(
            events.try_recv(),
            Ok(Event::State(State::Failed { handled: true, .. }))
        ));
        assert!(known::fault(&folder).is_some());
        drop(link);
        assert!(known::fault(&folder).is_none());

        let mut written = vec![];
        input.write_to(&mut written).unwrap();
        let first = String::from_utf8(written).unwrap();
        let first: Value = serde_json::from_str(first.lines().next().unwrap()).unwrap();
        assert_eq!(
            first,
            json!({"type": "provided", "scheme": "test-link", "content": "aGk=",
                "ask": {"type": "write", "id": 1, "path": "test-link:/a%20b.txt",
                "fresh": true, "bytes": 2}})
        );
    }
}
