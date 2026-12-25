//! Git on another computer. An extension of the app runs it there, next to
//! the folder. The extension host brings the messages of both sides, and this
//! gives each answer to the thread that waits for it.
use super::link;
use crate::{
    cli::helper::{Call, Question},
    host::queue,
};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, RwLock, Weak,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

/// How long somebody who only reads waits without a connection.
const PATIENCE: Duration = Duration::from_secs(8);
const LOOK: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Program {
    pub path: String,
    pub version: String,
}

/// What the extension has found over there.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Ready {
    /// As Node.js calls it, such as `linux`.
    pub system: String,
    /// The home folder of the user, as that system writes it.
    pub home: String,
    /// Missing if there is no Git.
    pub git: Option<Program>,
    /// The folder for new clones, from the settings of that computer.
    #[serde(default)]
    pub clones: Option<String>,
}

/// How a run has ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct End {
    /// Missing if a signal has ended it.
    pub code: Option<i32>,
}

#[derive(Debug, Deserialize)]
struct Problem {
    #[serde(default)]
    code: String,
    text: String,
}

#[derive(Debug, Deserialize)]
struct Said {
    value: Option<Value>,
    error: Option<Problem>,
}

/// One message of the extension.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Message {
    id: Option<u64>,
    out: Option<String>,
    err: Option<String>,
    /// Whether nothing comes after it.
    end: bool,
    code: Option<i32>,
    failed: Option<Problem>,
    skipped: bool,
    files: Option<Vec<Said>>,
    ready: Option<Ready>,
    ask: Option<u64>,
    kind: String,
    text: String,
    gone: Option<u64>,
}

#[derive(Deserialize)]
struct Line {
    #[serde(default)]
    messages: Vec<Value>,
    /// Why nothing runs there any more.
    gone: Option<String>,
}

/// What the window has to know.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Ready,
    Gone(String),
}

/// The end of a run, or why there was none.
type Ended = io::Result<Option<End>>;

enum Waiting {
    Run {
        out: mpsc::Sender<Vec<u8>>,
        err: mpsc::Sender<Vec<u8>>,
        end: mpsc::Sender<Ended>,
    },
    Files(mpsc::Sender<Vec<io::Result<Value>>>),
}

#[derive(Default)]
struct State {
    ready: Option<Ready>,
    waiting: HashMap<u64, Waiting>,
    /// Questions of Git that are on screen.
    asked: HashMap<u64, async_channel::Receiver<String>>,
    gone: Option<String>,
}

/// The extension of one window.
pub struct Runner {
    pub authority: String,
    /// Without it, the extension host is about to end.
    sender: Mutex<Option<queue::Sender>>,
    state: Mutex<State>,
    next: AtomicU64,
    calls: async_channel::Sender<Call>,
    /// The window takes them from here.
    pub questions: async_channel::Receiver<Call>,
}

/// A run that goes on over there.
pub struct Run {
    pub id: u64,
    pub out: mpsc::Receiver<Vec<u8>>,
    pub err: mpsc::Receiver<Vec<u8>>,
    pub end: mpsc::Receiver<Ended>,
}

static RUNNERS: RwLock<Vec<Weak<Runner>>> = RwLock::new(vec![]);

fn lost() -> io::Error {
    io::Error::new(
        ErrorKind::NotConnected,
        "The connection to the other computer has ended.",
    )
}

fn error(problem: Problem) -> io::Error {
    let kind = match problem.code.as_str() {
        "ENOENT" | "NOGIT" => ErrorKind::NotFound,
        "EEXIST" => ErrorKind::AlreadyExists,
        "ENOTDIR" => ErrorKind::NotADirectory,
        "EISDIR" => ErrorKind::IsADirectory,
        "ENOTEMPTY" => ErrorKind::DirectoryNotEmpty,
        "EACCES" | "EPERM" => ErrorKind::PermissionDenied,
        "EROFS" => ErrorKind::ReadOnlyFilesystem,
        "ENOSPC" => ErrorKind::StorageFull,
        _ => ErrorKind::Other,
    };
    io::Error::new(kind, problem.text)
}

fn bytes(text: Option<String>) -> Vec<u8> {
    let bytes = text.and_then(|text| BASE64_STANDARD.decode(text).ok());
    bytes.unwrap_or_default()
}

/// The runner for a path, whichever window has it.
pub fn to(path: &Path) -> io::Result<Arc<Runner>> {
    let authority = super::authority(path).unwrap_or_default();
    known_by(authority).ok_or_else(|| {
        let text = format!("Git isn't ready on {} yet.", super::place(authority));
        io::Error::new(ErrorKind::NotConnected, text)
    })
}

pub fn known_by(authority: &str) -> Option<Arc<Runner>> {
    let runners = RUNNERS.read().unwrap_or_else(|lock| lock.into_inner());
    let mut all = runners.iter().filter_map(Weak::upgrade);
    all.find(|runner| runner.authority == authority && runner.is_ready())
}

/// Wait for something that was asked. Whoever only reads gives up when there
/// is no connection for a while.
pub fn wait<T>(authority: &str, reads: bool, answer: &mpsc::Receiver<T>) -> io::Result<T> {
    if let Ok(answer) = answer.try_recv() {
        return Ok(answer);
    }
    crate::disk::may_wait()?;
    let mut since = None;
    loop {
        match answer.recv_timeout(LOOK) {
            Ok(answer) => return Ok(answer),
            Err(RecvTimeoutError::Disconnected) => return Err(lost()),
            Err(RecvTimeoutError::Timeout) if reads && !link::is_open(authority) => {
                if since.get_or_insert_with(Instant::now).elapsed() > PATIENCE {
                    return Err(lost());
                }
            }
            Err(RecvTimeoutError::Timeout) => since = None,
        }
    }
}

impl Runner {
    pub fn new(authority: &str, sender: queue::Sender) -> Arc<Self> {
        let (calls, questions) = async_channel::unbounded();
        let runner = Arc::new(Self {
            authority: authority.into(),
            sender: Mutex::new(Some(sender)),
            state: Mutex::default(),
            next: AtomicU64::new(1),
            calls,
            questions,
        });
        let mut runners = RUNNERS.write().unwrap_or_else(|lock| lock.into_inner());
        runners.retain(|runner| runner.strong_count() > 0);
        runners.push(Arc::downgrade(&runner));
        runner
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|lock| lock.into_inner())
    }

    pub fn is_ready(&self) -> bool {
        self.ready().is_some()
    }

    pub fn ready(&self) -> Option<Ready> {
        self.state().ready.clone()
    }

    /// Why there won't be a Git, if that is known.
    pub fn problem(&self) -> Option<String> {
        self.state().gone.clone()
    }

    fn post(&self, messages: Vec<Value>) {
        let line = json!({"type": "gitThere", "messages": messages});
        let sender = self.sender.lock().unwrap_or_else(|lock| lock.into_inner());
        if let Some(sender) = &*sender {
            let _ = sender.send(line);
        }
    }

    fn put(&self, waiting: Waiting) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut state = self.state();
        // Without an entry the receiver closes at once.
        if state.ready.is_some() {
            state.waiting.insert(id, waiting);
        }
        id
    }

    /// A run and the message for it.
    pub fn prepare_run(&self, mut question: Value) -> (Run, Value) {
        let ((out, a), (err, b), (end, c)) = (mpsc::channel(), mpsc::channel(), mpsc::channel());
        let id = self.put(Waiting::Run { out, err, end });
        question["op"] = "run".into();
        question["id"] = id.into();
        let run = Run {
            id,
            out: a,
            err: b,
            end: c,
        };
        (run, question)
    }

    /// Questions about files, and the message for them.
    pub fn prepare_files(
        &self,
        files: Vec<Value>,
    ) -> (mpsc::Receiver<Vec<io::Result<Value>>>, Value) {
        let (sender, answers) = mpsc::channel();
        let id = self.put(Waiting::Files(sender));
        (answers, json!({"op": "files", "id": id, "files": files}))
    }

    pub fn ask(&self, messages: Vec<Value>) {
        if !messages.is_empty() {
            self.post(messages);
        }
    }

    pub fn stop(&self, id: u64) {
        self.post(vec![json!({"op": "stop", "id": id})]);
    }

    /// A line of the extension host. The thread that reads them calls this.
    pub fn hear(self: &Arc<Self>, line: Value) -> Option<News> {
        let line: Line = serde_json::from_value(line).ok()?;
        if let Some(text) = line.gone {
            self.leave(text.clone());
            return Some(News::Gone(text));
        }
        let mut news = None;
        for message in line.messages {
            // Its parts are texts of another computer, so nobody logs them.
            let Ok(message) = serde_json::from_value::<Message>(message) else {
                continue;
            };
            if let Some(ready) = message.ready {
                let mut state = self.state();
                state.gone = None;
                state.ready = Some(ready);
                news = Some(News::Ready);
            } else if let Some(ask) = message.ask {
                self.show(ask, &message.kind, message.text);
            } else if let Some(ask) = message.gone {
                if let Some(answer) = self.state().asked.remove(&ask) {
                    answer.close();
                }
            } else if let Some(id) = message.id {
                self.deliver(id, message);
            }
        }
        news
    }

    fn deliver(&self, id: u64, message: Message) {
        let mut state = self.state();
        let Some(waiting) = state.waiting.remove(&id) else {
            return;
        };
        match waiting {
            Waiting::Files(sender) => {
                let answers = message.files.unwrap_or_default().into_iter();
                let answers = answers.map(|said| match said.error {
                    Some(problem) => Err(error(problem)),
                    None => Ok(said.value.unwrap_or_default()),
                });
                let _ = sender.send(answers.collect());
            }
            Waiting::Run { out, err, end } => {
                let is_part = !message.end && !message.skipped && message.failed.is_none();
                for (part, sender) in [(message.out, &out), (message.err, &err)] {
                    if part.is_some() {
                        let _ = sender.send(bytes(part));
                    }
                }
                if is_part {
                    let waiting = Waiting::Run { out, err, end };
                    state.waiting.insert(id, waiting);
                    return;
                }
                let _ = end.send(match message.failed {
                    Some(problem) => Err(error(problem)),
                    None if message.skipped => Ok(None),
                    None => Ok(Some(End { code: message.code })),
                });
            }
        }
    }

    /// Bring a question of Git to the window, and the answer back.
    fn show(self: &Arc<Self>, ask: u64, kind: &str, text: String) {
        let question = match kind {
            "https" => Some(Question::Login { prompt: text }),
            "ssh" => Some(Question::Ssh { prompt: text }),
            "edit" => super::path(&self.authority, &text).map(|path| Question::Edit { path }),
            _ => None,
        };
        let refuse = json!({"op": "answer", "ask": ask});
        let Some(question) = question else {
            return self.post(vec![refuse]);
        };
        let (call, answer) = Call::new(question);
        self.state().asked.insert(ask, answer.clone());
        let _ = self.calls.try_send(call);
        let runner = Arc::downgrade(self);
        let wait = move || {
            let text = answer.recv_blocking().ok();
            let Some(runner) = runner.upgrade() else {
                return;
            };
            if runner.state().asked.remove(&ask).is_none() {
                return;
            }
            let mut answer = refuse;
            answer["text"] = text.into();
            runner.post(vec![answer]);
        };
        let _ = thread::Builder::new()
            .name("git-question".into())
            .spawn(wait);
    }

    /// The window lets go of its extension host.
    pub fn close(&self) {
        let mut sender = self.sender.lock().unwrap_or_else(|lock| lock.into_inner());
        *sender = None;
        drop(sender);
        self.leave(String::new());
    }

    /// Nothing runs there from now on, and nobody gets an answer any more.
    pub fn leave(&self, why: String) {
        let mut state = self.state();
        state.ready = None;
        state.gone = Some(why);
        state.waiting.clear();
        for answer in std::mem::take(&mut state.asked).into_values() {
            answer.close();
        }
    }
}

/// A path that Git over there has written, such as `C:/work`.
pub fn path(authority: &str, text: &str) -> Option<PathBuf> {
    match text.starts_with('/') {
        true => super::path(authority, text),
        false => {
            let drive = matches!(text.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic());
            drive.then(|| super::path(authority, &format!("/{}", text.replace('\\', "/"))))?
        }
    }
}
