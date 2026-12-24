//! A line for the output about each command of Git that somebody has run.
use super::*;
use std::{ffi::OsStr, process::Output, sync::Mutex, time::Duration};

/// More of a command says nothing new.
const LONGEST: usize = 1000;

pub(in crate::workbench) struct Journal {
    /// What these commands write is part of it.
    wanted: BTreeSet<String>,
    lines: Mutex<Vec<String>>,
}

/// Addresses can have a password. It is nobody's business.
fn without_passwords(text: &str) -> String {
    let mut parts = text.split("://");
    let mut all = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        all += "://";
        let end = part
            .find(|sign: char| matches!(sign, '/' | '\'' | '"') || sign.is_whitespace())
            .unwrap_or(part.len());
        let (host, rest) = part.split_at(end);
        match host.rsplit_once('@') {
            Some((user, host)) => {
                let (user, secret) = user.split_once(':').unwrap_or((user, ""));
                all += user;
                all += if secret.is_empty() { "@" } else { ":***@" };
                all += host;
            }
            None => all += host,
        }
        all += rest;
    }
    all
}

impl Journal {
    /// The setting has names of commands, or other arguments.
    pub fn new(wanted: &serde_json::Value) -> Arc<Self> {
        let wanted = wanted.as_array().into_iter().flatten();
        let wanted = wanted.filter_map(|name| name.as_str().map(str::to_owned));
        Arc::new(Self {
            wanted: wanted.collect(),
            lines: Default::default(),
        })
    }

    pub(super) fn add(&self, args: &[&OsStr], time: Duration, output: &Output) {
        let args: Vec<_> = args.iter().map(|arg| arg.to_string_lossy()).collect();
        let mut command = args.join(" ");
        if let Some((end, _)) = command.char_indices().nth(LONGEST) {
            command.truncate(end);
            command.push('…');
        }
        let mut lines = vec![format!("> git {command} [{}ms]", time.as_millis())];
        let mut say = |bytes: &[u8]| {
            let text = String::from_utf8_lossy(bytes);
            let text = text.replace('\0', "\n");
            if !text.trim().is_empty() {
                lines.push(text.trim_end().to_owned());
            }
        };
        if args.iter().any(|arg| self.wanted.contains(&**arg)) {
            say(&output.stdout);
        }
        // An error comes with the message about it.
        if output.status.success() {
            say(&output.stderr);
        }
        let lines = lines.iter().map(|line| without_passwords(line));
        self.lines.lock().unwrap().extend(lines);
    }

    /// What is new since the last time.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.lines.lock().unwrap())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tool::Tool;

    #[test]
    fn passwords_stay_out_of_the_output() {
        for (text, shown) in [
            (
                "clone https://example.invalid/a",
                "clone https://example.invalid/a",
            ),
            (
                "https://me@example.invalid/a@b:c",
                "https://me@example.invalid/a@b:c",
            ),
            (
                "'https://me:pass@example.invalid' b",
                "'https://me:***@example.invalid' b",
            ),
            (
                "a https://me:p@ss@host/a ssh://git@host b",
                "a https://me:***@host/a ssh://git@host b",
            ),
            ("https://:token@host", "https://:***@host"),
        ] {
            assert_eq!(without_passwords(text), shown);
        }
    }

    #[test]
    fn each_command_has_a_line_and_only_some_say_more() {
        let (_dir, root, _) = tool::tests::repo();
        let journal = Journal::new(&serde_json::json!(["config"]));
        let git = Tool::new(&root).unwrap().noting(journal.clone());
        git.run(&["config", "code.word", "secret"]).unwrap();
        git.run(&["config", "code.word"]).unwrap();
        git.run(&["rev-parse", "--show-prefix"]).unwrap();
        git.run(&["rev-parse", "--git-dir"]).unwrap();
        git.run(&["rev-parse", "--verify", "missing"]).unwrap_err();
        let mut lines = journal.take();
        for line in &mut lines {
            if let Some((start, _)) = line.rsplit_once(" [") {
                *line = start.to_owned();
            }
        }
        let commands = [
            "> git config code.word secret",
            "> git config code.word",
            "secret",
            "> git rev-parse --show-prefix",
            "> git rev-parse --git-dir",
            "> git rev-parse --verify missing",
        ];
        assert_eq!(lines, commands);
        assert!(journal.take().is_empty());
    }
}
