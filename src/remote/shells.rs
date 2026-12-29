//! Programs in the terminals of another computer. The server there owns them,
//! so they go on while the connection is gone. The next one brings back what
//! they have printed.
use super::link::Link;
use async_channel::{Receiver, Sender};
use portable_pty::{Child, ChildKiller, ExitStatus, PtySize};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fmt,
    io::{self, ErrorKind, Read, Write},
    path::PathBuf,
    sync::{
        Arc, Condvar, LazyLock, Mutex, MutexGuard, Weak,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

/// So much is shown before the server hears of it, as in VS Code. It stops
/// the program while this window is too far behind.
const SEEN: usize = 5000;
/// How long the end of a program may take after somebody closed it.
const PATIENCE: Duration = Duration::from_secs(5);
const LOST: &str = "The program of this terminal ended while the connection was gone.";
const NOT_STARTED: &str = "The terminal process failed to launch: The connection has ended.";
/// The screen begins again before the server repeats the text.
const AGAIN: &[u8] = b"\x18\x1b[?1049l\x1b[3J\x1b[2J\x1b[H\x1b[m";

/// A shell or another program, with the names that VS Code has for its parts.
/// Without a path it is the usual shell of that computer.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Program {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// A list, or one text on Windows.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub args: Value,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub env: Value,
}

/// How to find a program again. Without the number of its process it could
/// be the one of someone else by now.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub process: u64,
    pub pid: u32,
}

/// Everything that the server has to know about a new terminal.
#[derive(Clone, Default, Serialize)]
pub struct Order {
    /// The folder of the window over there, and its name.
    pub root: String,
    pub name: String,
    /// The name of a window without a folder.
    pub window: Option<String>,
    /// The next window of this folder can go on with the program.
    pub keeps: bool,
    /// The one of the last window, if it is still there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept: Option<Kept>,
    /// Start in the usual folder if the one to start in is gone.
    pub anywhere: bool,
    /// Without one the settings say where the program starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    pub shell: Program,
    /// It also gets the variables that a shell for the login would have.
    pub inherit: bool,
    /// The ones that the server looks at by itself.
    pub settings: Value,
    /// Load the scripts that tell about prompts, and about variables.
    pub scripts: bool,
    pub reports: bool,
    pub secret: String,
    /// What extensions do to the variables, as VS Code's server reads it.
    pub changes: Value,
}

impl Order {
    /// Leave out the variables that the program didn't ask for.
    pub fn only_own(&mut self) {
        self.changes = json!([]);
        if let Some(settings) = self.settings.as_object_mut() {
            settings.retain(|name, _| !name.starts_with("terminal.integrated.env."));
        }
    }
}

/// What the link says about a terminal.
#[derive(Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(super) struct Told {
    /// Counts what the server has sent, in its own way.
    chars: usize,
    /// The text begins again.
    again: bool,
    pid: Option<u32>,
    title: Option<String>,
    busy: Option<bool>,
    code: Option<i64>,
}

/// What is known about the program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub pid: Option<u32>,
    /// The program that has the terminal now.
    pub title: String,
    pub busy: bool,
}

#[derive(Default)]
struct State {
    facts: Facts,
    /// How the server calls it.
    process: Option<u64>,
    /// How to start it, until it runs. The connection can end before that,
    /// and the next one tries it again.
    order: Option<Value>,
    size: (u16, u16),
    end: Option<End>,
    /// The server has forgotten the program. What it has printed stays.
    lost: bool,
    /// The next start wants to find it, so nobody ends it later.
    spared: bool,
    /// Nobody reads any more after the end.
    output: Option<mpsc::Sender<Piece>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct End {
    code: Option<u32>,
    problem: Option<String>,
}

struct Piece {
    bytes: Vec<u8>,
    chars: usize,
}

struct Inner {
    /// Another one for each window that has the program, so that nobody
    /// hears an old connection.
    number: AtomicU64,
    authority: String,
    link: Mutex<Weak<Link>>,
    state: Mutex<State>,
    ended: Condvar,
    news: Sender<()>,
}

/// A program on another computer.
#[derive(Clone)]
pub struct Far(Arc<Inner>);

/// All programs of all windows, by the numbers that they have in messages.
static ALL: LazyLock<Mutex<HashMap<u64, Weak<Inner>>>> = LazyLock::new(Default::default);

fn all() -> MutexGuard<'static, HashMap<u64, Weak<Inner>>> {
    ALL.lock().unwrap_or_else(|lock| lock.into_inner())
}

/// Programs that somebody has closed, by their computer, until they have ended.
/// Without a connection the next one has to say it.
static CLOSED: Mutex<Vec<(String, Kept)>> = Mutex::new(vec![]);

fn closed() -> MutexGuard<'static, Vec<(String, Kept)>> {
    CLOSED.lock().unwrap_or_else(|lock| lock.into_inner())
}

/// There is a connection again.
pub fn end_closed(link: &Link) {
    let ours = closed()
        .extract_if(.., |(authority, _)| *authority == link.authority)
        .collect::<Vec<_>>();
    for (_, kept) in ours {
        link.tell_terminal("end", 0, json!(kept));
    }
}

fn next_number() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn known(number: u64) -> Option<Far> {
    all().get(&number)?.upgrade().map(Far)
}

/// Something has happened in a terminal.
pub(super) fn told(number: u64, told: Told, bytes: Vec<u8>) {
    if let Some(far) = known(number) {
        far.hear(told, bytes);
    }
}

/// The server has started the program, or found it again. Without a problem
/// from there the connection has ended.
pub(super) fn answered(number: u64, answer: Result<&Value, Option<String>>) {
    let Some(far) = known(number) else {
        return;
    };
    let mut state = far.state();
    let runs = state.process.is_some();
    let problem = match answer {
        Ok(value) => {
            if let Some(process) = value["process"].as_u64() {
                state.process = Some(process);
                state.order = None;
                return;
            }
            "The terminal process failed to launch.".into()
        }
        // It goes on over there, or can still start.
        Err(None) if runs || state.order.is_some() => return,
        Err(None) => NOT_STARTED.into(),
        Err(Some(_)) if runs => {
            drop(state);
            return far.lose();
        }
        Err(Some(text)) => format!("The terminal process failed to launch: {text}."),
    };
    drop(state);
    far.end(None, Some(problem));
}

impl Far {
    /// Start a program. Its output and news about it come from now on.
    pub fn open(
        link: &Arc<Link>,
        order: &Order,
        again: bool,
        size: PtySize,
    ) -> (Self, Output, Receiver<()>) {
        let (far, output, news) = Self::new(link, size);
        let mut question = serde_json::to_value(order).unwrap_or_default();
        question["columns"] = size.cols.into();
        question["rows"] = size.rows.into();
        far.state().order = again.then(|| question.clone());
        far.ask(link, "open", question);
        (far, output, news)
    }

    /// Go on with a program that no window has.
    pub fn find(link: &Arc<Link>, kept: Kept, size: PtySize) -> (Self, Output, Receiver<()>) {
        let (far, output, news) = Self::new(link, size);
        let mut state = far.state();
        state.process = Some(kept.process);
        state.facts.pid = Some(kept.pid);
        drop(state);
        let mut question = json!(kept);
        question["columns"] = size.cols.into();
        question["rows"] = size.rows.into();
        far.ask(link, "attach", question);
        (far, output, news)
    }

    fn new(link: &Arc<Link>, size: PtySize) -> (Self, Output, Receiver<()>) {
        let (output, from) = mpsc::channel();
        let (news, heard) = async_channel::bounded(1);
        let far = Self(Arc::new(Inner {
            number: AtomicU64::new(next_number()),
            authority: link.authority.clone(),
            link: Mutex::new(Arc::downgrade(link)),
            state: Mutex::new(State {
                size: (size.cols, size.rows),
                output: Some(output),
                ..Default::default()
            }),
            ended: Condvar::new(),
            news,
        }));
        all().insert(far.number(), Arc::downgrade(&far.0));
        let output = Output {
            far: far.clone(),
            from,
            rest: io::Cursor::default(),
            chars: 0,
        };
        (far, output, heard)
    }

    fn ask(&self, link: &Arc<Link>, what: &str, question: Value) {
        if !link.ask_terminal(what, self.number(), question) {
            answered(self.number(), Err(None));
        }
    }

    fn number(&self) -> u64 {
        self.0.number.load(Ordering::Relaxed)
    }

    /// How another window finds the program, while it runs.
    pub fn kept(&self) -> Option<Kept> {
        let state = self.state();
        Some(Kept {
            process: state.process.filter(|_| state.end.is_none())?,
            pid: state.facts.pid?,
        })
    }

    /// The same for the next start, which has to find it.
    pub fn spare(&self) -> Option<Kept> {
        self.state().spared = true;
        self.kept()
    }

    /// The next window goes on with the program, over a connection of its own.
    pub fn leave(&self) {
        // Nobody could find one that is still about to start.
        let runs = self.state().process.is_some();
        self.tell(if runs { "detach" } else { "close" }, json!({}));
        *self.0.link.lock().unwrap() = Weak::new();
        let mut all = all();
        let number = next_number();
        let old = self.0.number.swap(number, Ordering::Relaxed);
        all.remove(&old);
        all.insert(number, Arc::downgrade(&self.0));
    }

    /// The program goes on without any window.
    pub fn let_go(&self) {
        self.leave();
        let mut state = self.state();
        (state.process, state.order) = (None, None);
        drop(state);
        self.end(None, None);
    }

    /// Find the program again over a new connection, or start it now.
    pub fn attach(&self, link: &Arc<Link>) {
        let state = self.state();
        let link_now = Arc::downgrade(link);
        let mut last = self.0.link.lock().unwrap();
        if state.end.is_some() || last.ptr_eq(&link_now) {
            return;
        }
        *last = link_now;
        drop(last);
        let (columns, rows) = state.size;
        let (what, mut question) = match &state.order {
            Some(order) => ("open", order.clone()),
            None => {
                let known = json!({"process": state.process, "pid": state.facts.pid});
                ("attach", known)
            }
        };
        drop(state);
        question["columns"] = columns.into();
        question["rows"] = rows.into();
        self.ask(link, what, question);
    }

    /// Nobody knows when the next connection comes. What doesn't run yet
    /// must not start by itself then.
    pub fn give_up(&self) {
        if self.state().order.is_some() {
            self.end(None, Some(NOT_STARTED.into()));
        }
    }

    fn lose(&self) {
        let mut state = self.state();
        state.lost = true;
        if let Some(output) = &state.output {
            // With ?1049l the cursor would go back to where it was once.
            let bytes = format!("\x18\x1b[?47l\x1b[m\r\n{LOST}\r\n").into_bytes();
            let _ = output.send(Piece { bytes, chars: 0 });
        }
        drop(state);
        self.end(None, None);
    }

    pub fn is_lost(&self) -> bool {
        self.state().lost
    }

    fn state(&self) -> MutexGuard<'_, State> {
        (self.0.state.lock()).unwrap_or_else(|lock| lock.into_inner())
    }

    pub fn facts(&self) -> Facts {
        self.state().facts.clone()
    }

    /// Why it isn't there, if that is not the doing of the program itself.
    pub fn problem(&self) -> Option<String> {
        self.state().end.as_ref()?.problem.clone()
    }

    fn hear(&self, told: Told, mut bytes: Vec<u8>) {
        let mut state = self.state();
        if told.again {
            bytes.splice(..0, AGAIN.iter().copied());
        }
        if !bytes.is_empty()
            && let Some(output) = &state.output
        {
            let chars = told.chars;
            let _ = output.send(Piece { bytes, chars });
        }
        let before = state.facts.clone();
        let facts = &mut state.facts;
        facts.pid = told.pid.or(facts.pid);
        facts.busy = told.busy.unwrap_or(facts.busy);
        if let Some(title) = told.title {
            facts.title = title;
        }
        let changed = before != *facts;
        drop(state);
        if let Some(code) = told.code {
            if let Some(kept) = self.kept() {
                closed().retain(|(at, one)| *at != self.0.authority || *one != kept);
            }
            // Windows has numbers that are negative for some.
            self.end(Some(code as u32), None);
        } else if changed {
            let _ = self.0.news.try_send(());
        }
    }

    fn end(&self, code: Option<u32>, problem: Option<String>) {
        let mut state = self.state();
        state.end.get_or_insert(End { code, problem });
        state.facts.busy = false;
        state.output = None;
        self.0.ended.notify_all();
        drop(state);
        self.0.news.close();
    }

    /// Say something that needs no answer. False without a connection.
    fn tell(&self, what: &str, more: Value) -> bool {
        let link = self.0.link.lock().unwrap().upgrade();
        link.is_some_and(|link| link.tell_terminal(what, self.number(), more))
    }

    pub fn resize(&self, size: PtySize) {
        self.state().size = (size.cols, size.rows);
        self.tell("resize", json!({"columns": size.cols, "rows": size.rows}));
    }

    pub fn signal(&self, name: &str) -> anyhow::Result<()> {
        let runs = self.state().end.is_none();
        anyhow::ensure!(runs, "Nothing runs in this terminal.");
        let sent = self.tell("signal", json!({"name": name}));
        anyhow::ensure!(sent, "There is no connection to the other computer.");
        Ok(())
    }
}

/// What the program prints.
pub struct Output {
    far: Far,
    from: mpsc::Receiver<Piece>,
    rest: io::Cursor<Vec<u8>>,
    /// The text that was read and that the server doesn't know of.
    chars: usize,
}

impl Read for Output {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        loop {
            let read = self.rest.read(to)?;
            if read > 0 {
                return Ok(read);
            }
            // Everything before is on the screen now.
            if self.chars >= SEEN {
                let chars = std::mem::take(&mut self.chars);
                self.far.tell("seen", json!({"chars": chars}));
            }
            let Ok(Piece { bytes, chars }) = self.from.recv() else {
                return Ok(0);
            };
            self.rest = io::Cursor::new(bytes);
            self.chars += chars;
        }
    }
}

impl Write for Far {
    fn write(&mut self, text: &[u8]) -> io::Result<usize> {
        if self.state().end.is_some() {
            return Err(ErrorKind::BrokenPipe.into());
        }
        // Without a connection nobody would know when it arrives.
        self.tell("type", json!({"text": String::from_utf8_lossy(text)}));
        Ok(text.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl fmt::Debug for Far {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(to, "Far({})", self.number())
    }
}

impl ChildKiller for Far {
    fn kill(&mut self) -> io::Result<()> {
        let ends = !self.state().spared;
        if let Some(kept) = self.kept().filter(|_| ends) {
            closed().push((self.0.authority.clone(), kept));
        }
        if !self.tell("close", json!({})) {
            self.end(None, None);
        }
        Ok(())
    }

    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
        Box::new(self.clone())
    }
}

/// The number of the process belongs to another computer. Nobody may get it
/// here, because a program of this computer can have the same.
impl Child for Far {
    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let end = self.state().end.clone();
        Ok(end.map(|end| ExitStatus::with_exit_code(end.code.unwrap_or(1))))
    }

    /// Only after `kill`, so it never takes long.
    fn wait(&mut self) -> io::Result<ExitStatus> {
        let state = self.state();
        let waits = |state: &mut State| state.end.is_none();
        drop((self.0.ended).wait_timeout_while(state, PATIENCE, waits));
        self.end(None, None);
        Ok(self.try_wait()?.unwrap_or(ExitStatus::with_exit_code(1)))
    }

    fn process_id(&self) -> Option<u32> {
        None
    }

    #[cfg(windows)]
    fn as_raw_handle(&self) -> Option<std::os::windows::io::RawHandle> {
        None
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        all().remove(self.number.get_mut());
    }
}

/// The shells of another computer, by its own files and the settings of the
/// user.
#[derive(Clone, Default, Deserialize)]
pub struct Shells {
    /// `windows`, `osx` or `linux`, as in the names of settings.
    pub system: String,
    /// The usual one.
    pub shell: String,
    pub profiles: Vec<Profile>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Profile {
    #[serde(flatten)]
    pub program: Program,
    pub icon: Option<String>,
    pub color: Option<String>,
    /// The name goes to its terminals as well.
    pub overrides: bool,
    pub usual: bool,
    /// Nobody asked for it in a setting.
    pub detected: bool,
    /// What it runs from a folder that others can change.
    pub open: Option<String>,
}

/// The folder that a program over there names, as a path here.
pub fn folder(authority: &str, text: &str) -> Option<PathBuf> {
    let drive = matches!(text.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    match drive {
        true => super::path(authority, &format!("/{}", text.replace('\\', "/"))),
        false => super::path(authority, text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn far() -> (Far, Output, Receiver<()>) {
        let size = PtySize {
            rows: 20,
            cols: 90,
            ..Default::default()
        };
        // Nobody listens at this one.
        Far::new(&Link::unreachable(), size)
    }

    #[test]
    fn a_program_tells_and_ends() {
        let (mut far, mut output, news) = far();
        let number = far.number();
        answered(number, Ok(&json!({"process": 7})));
        let told = |value: Value, text: &str| {
            let told = serde_json::from_value(value).unwrap();
            super::told(number, told, text.as_bytes().to_vec());
        };
        told(json!({"chars": 2}), "a\n");
        told(json!({"pid": 9}), "");
        told(json!({"title": "vim"}), "");
        told(json!({"busy": true}), "");
        assert_eq!((news.try_recv(), news.try_recv().is_err()), (Ok(()), true));
        let facts = Facts {
            pid: Some(9),
            title: "vim".into(),
            busy: true,
        };
        assert_eq!(far.facts(), facts);
        // The number of a process must never reach what stops programs here.
        assert_eq!((far.process_id(), far.problem()), (None, None));
        assert!(far.try_wait().unwrap().is_none());
        told(json!({"again": true}), "all");
        told(json!({"code": -1}), "");
        let mut text = vec![];
        output.read_to_end(&mut text).unwrap();
        assert_eq!(text, [b"a\n", AGAIN, b"all"].concat());
        assert_eq!(far.try_wait().unwrap().unwrap().exit_code(), u32::MAX);
        assert!(news.is_closed() && far.write(b"x").is_err());
        drop((far, output));
        assert!(known(number).is_none());
    }

    #[test]
    fn a_program_can_be_missing() {
        let problem = |answers: &[Result<Value, Option<&str>>]| {
            let (far, ..) = far();
            for answer in answers {
                let answer = answer.as_ref().map_err(|text| text.map(str::to_owned));
                answered(far.number(), answer);
            }
            far.problem()
        };
        let runs = || Ok(json!({"process": 7}));
        assert_eq!(
            problem(&[Err(Some("Path to shell \"x\" does not exist"))]).unwrap(),
            "The terminal process failed to launch: Path to shell \"x\" does not exist."
        );
        assert!(problem(&[Err(None)]).unwrap().contains("connection"));
        // Only the server knows that a program is gone.
        assert_eq!(problem(&[runs(), Err(None)]), None);
    }

    #[test]
    fn a_lost_program_leaves_its_text() {
        let (far, mut output, _news) = far();
        let number = far.number();
        answered(number, Ok(&json!({"process": 7})));
        super::told(number, Told::default(), b"text".to_vec());
        answered(number, Err(Some("Could not find pty 7 on pty host".into())));
        let mut text = String::new();
        output.read_to_string(&mut text).unwrap();
        assert!(text.starts_with("text") && text.contains(LOST));
        assert!(far.is_lost() && far.problem().is_none());
    }

    #[test]
    fn a_program_waits_for_the_next_connection() {
        let open = |order| {
            let (far, ..) = far();
            far.state().order = order;
            answered(far.number(), Err(None));
            far
        };
        assert!(open(None).problem().is_some());
        let far = open(Some(json!({"name": "files"})));
        assert_eq!(far.problem(), None);
        far.give_up();
        assert_eq!(far.problem().as_deref(), Some(NOT_STARTED));

        let far = open(Some(json!({})));
        answered(far.number(), Ok(&json!({"process": 7})));
        far.give_up();
        assert_eq!(far.problem(), None);
    }

    #[test]
    fn a_closed_terminal_waits_for_nobody() {
        let (mut far, mut output, _news) = far();
        far.kill().unwrap();
        far.wait().unwrap();
        assert_eq!(output.read(&mut [0; 9]).unwrap(), 0);
    }

    fn running(process: u64, pid: u32) -> (Far, Output, Receiver<()>) {
        let (far, output, news) = far();
        answered(far.number(), Ok(&json!({ "process": process })));
        let pid = Some(pid);
        super::told(
            far.number(),
            Told {
                pid,
                ..Told::default()
            },
            vec![],
        );
        (far, output, news)
    }

    #[test]
    fn the_next_window_hears_only_its_own_connection() {
        let (far, _output, _news) = running(3, 30);
        let old = far.number();
        assert_eq!(
            far.kept(),
            Some(Kept {
                process: 3,
                pid: 30
            })
        );
        far.leave();
        assert!(far.number() != old && known(old).is_none());
        assert!(known(far.number()).is_some() && far.kept().is_some());
        // It goes on, so nobody may end it later.
        assert!(!closed().iter().any(|(_, kept)| kept.pid == 30));
    }

    #[test]
    fn a_program_that_was_closed_is_remembered_until_it_has_ended() {
        let waits = |pid| closed().iter().any(|(_, kept)| kept.pid == pid);
        let (mut far, _output, _news) = running(4, 40);
        far.kill().unwrap();
        assert!(waits(40));
        let (mut other, _output, _news) = running(5, 50);
        closed().push(("test+gone".into(), other.kept().unwrap()));
        super::told(
            other.number(),
            Told {
                code: Some(0),
                ..Told::default()
            },
            vec![],
        );
        assert!(!waits(50) && waits(40));
        other.kill().unwrap();
        assert!(!waits(50));

        let (mut later, _output, _news) = running(7, 70);
        assert_eq!(later.spare().unwrap().pid, 70);
        later.kill().unwrap();
        assert!(!waits(70));

        let (mut free, _output, _news) = running(6, 60);
        free.let_go();
        free.kill().unwrap();
        assert!(!waits(60) && free.try_wait().unwrap().is_some());
    }

    #[test]
    fn folders_over_there_have_a_path_here() {
        let path =
            |text| folder("ssh-remote+box", text).and_then(|path| crate::remote::there(&path));
        assert_eq!(path("/home/me").unwrap(), "/home/me");
        assert_eq!(path(r"C:\Users\me").unwrap(), "/c:/Users/me");
        assert_eq!(path("work"), None);
    }
}
