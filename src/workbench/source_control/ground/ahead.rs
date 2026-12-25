//! Each question to another computer takes as long as the way there and back.
//! Whoever reads a repository asks much, one after another, and nearly the
//! same each time. So what was asked the last time is asked at once, and the
//! answers are there when somebody wants them.
use crate::remote::git::{self, Run, Runner};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    io,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, mpsc},
};

/// So many kinds of work are remembered.
const MOST: usize = 200;
/// So much one of them may ask ahead.
const EACH: usize = 400;

#[derive(Clone)]
enum Question {
    /// With the run that it depends on, and the hash of what that has said.
    Run(Value, Option<(String, String)>),
    File(Value),
}

impl Question {
    fn key(&self) -> String {
        match self {
            Self::Run(value, _) | Self::File(value) => value.to_string(),
        }
    }
}

type Answers = mpsc::Receiver<Vec<io::Result<Value>>>;

enum Asked {
    Run(Run),
    File(Answers),
}

struct Ahead {
    runner: Arc<Runner>,
    known: HashMap<String, VecDeque<Asked>>,
    questions: Vec<Question>,
}

type Key = (&'static str, PathBuf);

static LAST: LazyLock<Mutex<HashMap<Key, Vec<Question>>>> = LazyLock::new(Mutex::default);

thread_local! {
    static AHEAD: RefCell<Option<Ahead>> = const { RefCell::new(None) };
}

/// Do something that only reads. `what` and `root` tell what it is, so that
/// the questions of the last time fit. Without a connection it gives up soon.
pub fn reading<T>(what: &'static str, root: &Path, work: impl FnOnce() -> T) -> T {
    let is_inside = AHEAD.with_borrow(Option::is_some);
    let runner = match crate::remote::is(root) && !is_inside {
        true => git::to(root).ok(),
        false => None,
    };
    let Some(runner) = runner else {
        return work();
    };
    let key = (what, root.to_owned());
    let last = LAST.lock().unwrap().get(&key).cloned();
    let known = ask_all(&runner, last.unwrap_or_default());
    let ahead = Ahead {
        runner,
        known,
        questions: vec![],
    };
    AHEAD.with_borrow_mut(|all| *all = Some(ahead));
    let result = work();
    if let Some(ahead) = AHEAD.take() {
        let mut last = LAST.lock().unwrap();
        if last.len() >= MOST && !last.contains_key(&key) {
            last.clear();
        }
        last.insert(key, ahead.questions);
    }
    result
}

fn ask_all(runner: &Runner, questions: Vec<Question>) -> HashMap<String, VecDeque<Asked>> {
    let mut known: HashMap<String, VecDeque<Asked>> = HashMap::new();
    let (mut messages, mut ids) = (vec![], HashMap::new());
    for question in questions {
        let key = question.key();
        let asked = match question {
            Question::Run(value, after) => {
                let after = match after {
                    Some((other, hash)) => match ids.get(&other) {
                        Some(id) => Some((*id, hash)),
                        // Nobody could tell whether it is still right.
                        None => continue,
                    },
                    None => None,
                };
                let (run, mut message) = runner.prepare_run(value);
                if let Some((id, hash)) = after {
                    message["after"] = serde_json::json!({"id": id, "hash": hash});
                }
                ids.insert(key.clone(), run.id);
                messages.push(message);
                Asked::Run(run)
            }
            Question::File(value) => {
                let (answers, message) = runner.prepare_files(vec![value]);
                messages.push(message);
                Asked::File(answers)
            }
        };
        known.entry(key).or_default().push_back(asked);
    }
    runner.ask(messages);
    known
}

/// Takes an answer that is on its way, and remembers the question. Also says
/// whether this is work that only reads.
fn take(question: Question) -> (Option<Asked>, Option<Arc<Runner>>) {
    AHEAD.with_borrow_mut(|ahead| {
        let Some(ahead) = ahead else {
            return (None, None);
        };
        let known = ahead.known.get_mut(&question.key());
        let asked = known.and_then(VecDeque::pop_front);
        if ahead.questions.len() < EACH {
            ahead.questions.push(question);
        }
        (asked, Some(ahead.runner.clone()))
    })
}

/// A run of Git in this folder, and whether somebody only reads.
pub(super) fn run(
    folder: &Path,
    question: Value,
    after: Option<(String, String)>,
) -> io::Result<(Arc<Runner>, Run, bool)> {
    crate::disk::may_wait()?;
    let (asked, own) = take(Question::Run(question.clone(), after));
    let reads = own.is_some();
    let runner = own.map_or_else(|| git::to(folder), Ok)?;
    if let Some(Asked::Run(run)) = asked {
        // It has not run if something else has changed since the last time.
        match git::wait(&runner.authority, reads, &run.end)? {
            Ok(None) => {}
            ended => {
                let (sender, end) = mpsc::channel();
                let _ = sender.send(ended);
                return Ok((runner, Run { end, ..run }, reads));
            }
        }
    }
    let (run, message) = runner.prepare_run(question);
    runner.ask(vec![message]);
    Ok((runner, run, reads))
}

/// Say something about a file, and don't wait for the answer.
pub(super) fn tell(path: &Path, question: Value) {
    if let Ok(runner) = git::to(path) {
        let (_, message) = runner.prepare_files(vec![question]);
        runner.ask(vec![message]);
    }
}

/// The answer to one question about a file.
pub(super) fn file(path: &Path, question: Value) -> io::Result<Value> {
    let answer = all(path, vec![question])?.pop();
    answer.unwrap_or_else(|| Err(io::ErrorKind::InvalidData.into()))
}

/// The answers to several questions, which go together.
pub(super) fn all(path: &Path, questions: Vec<Value>) -> io::Result<Vec<io::Result<Value>>> {
    crate::disk::may_wait()?;
    let runner = git::to(path)?;
    let (mut reads, mut waiting, mut rest) = (false, vec![], vec![]);
    for question in questions {
        let (asked, own) = take(Question::File(question.clone()));
        reads |= own.is_some();
        waiting.push(match asked {
            Some(Asked::File(answers)) => Some(answers),
            _ => {
                rest.push(question);
                None
            }
        });
    }
    let mut now = vec![];
    if !rest.is_empty() {
        let (answers, message) = runner.prepare_files(rest);
        runner.ask(vec![message]);
        now = git::wait(&runner.authority, reads, &answers)?;
    }
    let mut now = now.into_iter();
    let mut found = vec![];
    for early in waiting {
        let answer = match early {
            Some(early) => git::wait(&runner.authority, reads, &early)?.pop(),
            None => now.next(),
        };
        found.push(answer.unwrap_or_else(|| Err(io::ErrorKind::InvalidData.into())));
    }
    Ok(found)
}
