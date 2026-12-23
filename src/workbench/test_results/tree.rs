//! The rows beside a result: what the newest run did, and older runs below.
use super::{Run, Subject};
use crate::host::testing::State;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Kind {
    Older(usize),
    Run(usize),
    Task(usize, usize),
    /// Opens or closes the coverage of the newest run.
    Coverage,
    /// A test with one message takes only one row.
    Test {
        run: usize,
        task: usize,
        test: usize,
        message: Option<usize>,
    },
    Message {
        run: usize,
        task: usize,
        test: usize,
        message: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Row {
    pub kind: Kind,
    pub key: String,
    pub depth: usize,
    /// None if nothing is below it.
    pub open: Option<bool>,
}

#[derive(Default)]
pub(in crate::workbench) struct Tree {
    pub rows: Vec<Row>,
    pub selected: Option<String>,
    /// Rows that aren't as they start out.
    toggled: HashSet<String>,
}

const OLDER: &str = "older";

fn task_key(run: &Run, task: usize) -> String {
    format!("{}/{task}", run.id)
}

/// Running tests come first, then those that failed.
fn rank(state: State) -> usize {
    match state {
        State::Running => 0,
        State::Errored => 1,
        State::Failed => 2,
        State::Queued => 3,
        State::Passed => 4,
        State::Skipped => 5,
        State::Unset => 6,
    }
}

/// The state that stands for a whole run.
pub(in crate::workbench) fn worst(run: &Run) -> State {
    if run.running {
        return State::Running;
    }
    let states = run.tests.iter().flat_map(|test| &test.states).copied();
    let ran = states.filter(|state| !matches!(state, State::Unset | State::Queued));
    ran.min_by_key(|state| rank(*state)).unwrap_or_default()
}

impl Tree {
    fn opened(&self, key: &str, usual: bool) -> bool {
        usual != self.toggled.contains(key)
    }

    fn set(&mut self, key: &str, usual: bool, open: bool) {
        if usual == open {
            self.toggled.remove(key);
        } else {
            self.toggled.insert(key.to_owned());
        }
    }

    pub fn rebuild(&mut self, runs: &[Run]) {
        let mut rows = Vec::new();
        // A run without tasks has nothing to show yet.
        let newest = runs.iter().position(|run| !run.tasks.is_empty());
        if let Some(ix) = newest {
            for task in 0..runs[ix].tasks.len() {
                let key = task_key(&runs[ix], task);
                let open = self.opened(&key, true);
                rows.push(Row {
                    kind: Kind::Task(ix, task),
                    key: key.clone(),
                    depth: 0,
                    open: Some(open),
                });
                let done = &runs[ix].tasks[task];
                if open && done.coverage && !done.running {
                    rows.push(Row {
                        kind: Kind::Coverage,
                        key: format!("coverage-{key}"),
                        depth: 1,
                        open: None,
                    });
                }
                if open {
                    self.tests(runs, ix, task, 1, &mut rows);
                }
            }
        }
        let older: Vec<_> = (0..runs.len())
            .filter(|ix| Some(*ix) != newest && !runs[*ix].tasks.is_empty())
            .collect();
        if !older.is_empty() {
            let open = self.opened(OLDER, false);
            rows.push(Row {
                kind: Kind::Older(older.len()),
                key: OLDER.into(),
                depth: 0,
                open: Some(open),
            });
            for ix in older.into_iter().filter(|_| open) {
                self.past(runs, ix, &mut rows);
            }
        }
        self.rows = rows;
    }

    fn past(&self, runs: &[Run], ix: usize, rows: &mut Vec<Row>) {
        let run = &runs[ix];
        let open = self.opened(&run.id, false);
        rows.push(Row {
            kind: Kind::Run(ix),
            key: run.id.clone(),
            depth: 1,
            open: Some(open),
        });
        if !open {
            return;
        }
        if run.tasks.len() == 1 {
            return self.tests(runs, ix, 0, 2, rows);
        }
        for task in 0..run.tasks.len() {
            let key = task_key(run, task);
            let open = self.opened(&key, true);
            rows.push(Row {
                kind: Kind::Task(ix, task),
                key,
                depth: 2,
                open: Some(open),
            });
            if open {
                self.tests(runs, ix, task, 3, rows);
            }
        }
    }

    fn tests(&self, runs: &[Run], ix: usize, task: usize, depth: usize, rows: &mut Vec<Row>) {
        let run = &runs[ix];
        let mut tests: Vec<_> = (run.tests.iter().enumerate())
            .filter(|(_, test)| {
                !matches!(test.state(task), State::Unset | State::Queued) || test.wrote(task)
            })
            .collect();
        tests.sort_by_key(|(_, test)| rank(test.state(task)));
        for (at, test) in tests {
            let messages: Vec<_> = (test.failures.iter().enumerate())
                .filter(|(_, failure)| failure.task == task)
                .map(|(message, _)| message)
                .collect();
            let key = format!("{}/{}", task_key(run, task), test.id);
            let several = messages.len() > 1;
            let open = several.then(|| self.opened(&key, true));
            rows.push(Row {
                kind: Kind::Test {
                    run: ix,
                    task,
                    test: at,
                    message: messages.first().copied().filter(|_| !several),
                },
                key: key.clone(),
                depth,
                open,
            });
            if open == Some(true) {
                rows.extend(messages.into_iter().map(|message| Row {
                    kind: Kind::Message {
                        run: ix,
                        task,
                        test: at,
                        message,
                    },
                    key: format!("{key}#{message}"),
                    depth: depth + 1,
                    open: None,
                }));
            }
        }
    }

    pub fn position(&self) -> Option<usize> {
        let key = self.selected.as_ref()?;
        self.rows.iter().position(|row| row.key == *key)
    }

    pub fn toggle(&mut self, ix: usize, runs: &[Run]) {
        let Some(Row {
            key,
            open: Some(open),
            kind,
            ..
        }) = self.rows.get(ix).cloned()
        else {
            return;
        };
        let usual = !matches!(kind, Kind::Older(_) | Kind::Run(_));
        self.set(&key, usual, !open);
        self.rebuild(runs);
    }

    /// Open everything above a result and select its row.
    pub fn reveal(&mut self, subject: &Subject, runs: &[Run]) {
        let Some(run) = runs.iter().find(|run| run.id == subject.run) else {
            return;
        };
        let task = task_key(run, subject.task);
        let past = runs
            .iter()
            .find(|run| !run.tasks.is_empty())
            .is_none_or(|newest| newest.id != run.id);
        if past {
            self.set(OLDER, false, true);
            if subject.test.is_some() || run.tasks.len() > 1 {
                self.set(&run.id, false, true);
            }
        }
        self.selected = Some(match (&subject.test, subject.message) {
            (None, _) if past && run.tasks.len() == 1 => run.id.clone(),
            (None, _) => task,
            (Some(test), message) => {
                self.set(&task, true, true);
                let key = format!("{task}/{test}");
                let several = run.test(test).is_some_and(|test| {
                    let own = test.failures.iter().filter(|f| f.task == subject.task);
                    own.count() > 1
                });
                match message.filter(|_| several) {
                    Some(message) => {
                        self.set(&key, true, true);
                        format!("{key}#{message}")
                    }
                    None => key,
                }
            }
        });
        self.rebuild(runs);
    }

    /// What a row shows when it's chosen. The first message says more about
    /// a test than its output.
    pub fn subject(&self, ix: usize, runs: &[Run]) -> Option<Subject> {
        let (run, task, test, message) = match self.rows.get(ix)?.kind {
            Kind::Older(_) | Kind::Coverage => return None,
            Kind::Run(run) => (run, 0, None, None),
            Kind::Task(run, task) => (run, task, None, None),
            Kind::Test {
                run, task, test, ..
            } => {
                let failures = &runs.get(run)?.tests.get(test)?.failures;
                let first = failures.iter().position(|f| f.task == task);
                (run, task, Some(test), first)
            }
            Kind::Message {
                run,
                task,
                test,
                message,
            } => (run, task, Some(test), Some(message)),
        };
        let run = runs.get(run)?;
        Some(Subject {
            run: run.id.clone(),
            task,
            test: test.and_then(|test| Some(run.tests.get(test)?.id.clone())),
            message,
        })
    }
}
