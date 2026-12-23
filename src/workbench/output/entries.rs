//! The lines of a log: when each message was written and how important it is.
//! Several logs become one by time, and a filter leaves messages out.
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{ops::Range, sync::LazyLock};

/// The names in log lines. Their places are the numbers of the levels.
pub(super) const NAMES: [&str; 6] = ["off", "trace", "debug", "info", "warning", "error"];

static HEAD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(\d{4}-\d\d-\d\d)[ T](\d\d:\d\d:\d\d\.\d{3})Z? \[(trace|debug|info|warning|error)\]",
    )
    .unwrap()
});

/// A message of one or more lines.
#[derive(Debug, PartialEq)]
struct Entry<'a> {
    /// Date and time, or nothing for text before the first message.
    time: Option<(&'a str, &'a str)>,
    level: usize,
    /// Where the text goes on after the level.
    head: usize,
    /// All lines, without the last line break.
    text: &'a str,
}

/// The present as in a log line.
pub(super) fn now() -> String {
    let now = jiff::Zoned::now();
    now.strftime("%Y-%m-%d %H:%M:%S%.3f").to_string()
}

pub(super) fn line(level: usize, text: &str) -> String {
    format!("{} [{}] {}\n", now(), NAMES[level], text.trim_end())
}

fn entries(text: &str) -> Vec<Entry<'_>> {
    let mut found: Vec<(usize, Option<regex::Captures>)> = vec![];
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        match HEAD.captures(line) {
            Some(head) => found.push((start, Some(head))),
            None if start == 0 => found.push((0, None)),
            None => {}
        }
        start += line.len();
    }
    let ends: Vec<_> = (found.iter().skip(1).map(|(start, _)| *start))
        .chain([text.len()])
        .collect();
    (found.into_iter().zip(ends))
        .map(|((start, head), end)| {
            let all = &text[start..end];
            let all = all.strip_suffix('\n').unwrap_or(all);
            let part = |ix| head.as_ref().and_then(|head| head.get(ix));
            let name = part(3).map(|name| name.as_str());
            Entry {
                time: part(1)
                    .zip(part(2))
                    .map(|(day, time)| (day.as_str(), time.as_str())),
                level: (NAMES.iter().position(|level| Some(*level) == name)).unwrap_or(0),
                head: part(0).map_or(0, |all| all.end()),
                text: all,
            }
        })
        .collect()
}

/// Whether the text looks like a log at all.
pub(super) fn is_log(text: &str) -> bool {
    HEAD.is_match(text)
}

/// One log out of several, in the order of time. Each message names its log.
/// Messages up to `since` stay out.
pub(super) fn merge<'a>(
    logs: impl IntoIterator<Item = (&'a str, &'a str)>,
    since: Option<&str>,
) -> String {
    let since = since.and_then(|time| time.split_once(' '));
    let mut all = vec![];
    for (name, text) in logs {
        let mut last = ("", "");
        for entry in entries(text) {
            last = entry.time.unwrap_or(last);
            if since.is_some_and(|since| last <= since) {
                continue;
            }
            let (head, rest) = entry.text.split_at(entry.head);
            all.push((last, format!("{head} [{name}]{rest}\n")));
        }
    }
    all.sort_by_key(|(time, _)| *time);
    all.into_iter().map(|(_, text)| text).collect()
}

/// What the view leaves out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Filter {
    pub text: String,
    /// Trace, debug, info, warning and error.
    pub hidden: [bool; 5],
}

/// Words to look for and words to leave out. A comma separates them, unless
/// it is in quotes.
fn words(text: &str) -> (Vec<String>, Vec<String>) {
    let (mut quoted, mut words) = (false, vec![String::new()]);
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => words.push(String::new()),
            _ => words.last_mut().unwrap().push(c),
        }
    }
    let (mut wanted, mut unwanted) = (vec![], vec![]);
    for word in words {
        let word = word.trim();
        match word.strip_prefix('!').map(str::trim) {
            Some("") => {}
            Some(word) => unwanted.push(word.to_owned()),
            None if word.is_empty() => {}
            None => wanted.push(word.to_owned()),
        }
    }
    (wanted, unwanted)
}

fn any(words: &[String]) -> Option<Regex> {
    let words: Vec<_> = words.iter().map(|word| regex::escape(word)).collect();
    let all = format!("(?i){}", words.join("|"));
    (!words.is_empty()).then(|| Regex::new(&all).ok()).flatten()
}

impl Filter {
    pub fn enabled(&self) -> bool {
        self.hidden != [false; 5] || !self.text.trim().is_empty()
    }

    /// The text that is left, and where it has the words. In a log a message
    /// stays or goes with all its lines, otherwise each line is on its own.
    pub fn apply(&self, text: String, log: bool) -> (String, Vec<Range<usize>>) {
        if !self.enabled() {
            return (text, vec![]);
        }
        let (wanted, unwanted) = words(&self.text);
        let (wanted, unwanted) = (any(&wanted), any(&unwanted));
        let fits = |part: &str| {
            wanted.as_ref().is_none_or(|words| words.is_match(part))
                && !unwanted.as_ref().is_some_and(|words| words.is_match(part))
        };
        let mut left = String::new();
        if log && is_log(&text) {
            for entry in entries(&text) {
                let level = entry.level.checked_sub(1);
                if !level.is_some_and(|level| self.hidden[level]) && fits(entry.text) {
                    left.push_str(entry.text);
                    left.push('\n');
                }
            }
        } else {
            for line in text.split_inclusive('\n').filter(|line| fits(line)) {
                left.push_str(line);
            }
        }
        let marks = wanted.map(|words| words.find_iter(&left).map(|at| at.range()).collect());
        (left, marks.unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: &str = "2026-01-02 10:00:00.000 [info] start\n\
        2026-01-02 10:00:02.500 [error] failed\n  at line 1\n  at line 2\n\
        2026-01-02 10:00:04.000 [debug] end\n";
    const SERVER: &str = "2026-01-02 10:00:01.000 [warning] slow\n\
        2026-01-02 10:00:02.500 [info] same time\n";

    #[test]
    fn a_message_keeps_its_lines() {
        let found = entries(BUILD);
        assert_eq!(found.len(), 3);
        assert_eq!(found[1].level, 5);
        assert_eq!(found[1].time, Some(("2026-01-02", "10:00:02.500")));
        assert!(found[1].text.ends_with("at line 1\n  at line 2"));
        assert_eq!(&found[2].text[found[2].head..], " end");
        // Older logs had the time of UTC.
        let old = entries("2026-01-02T10:00:00.000Z [info] old");
        assert_eq!((old[0].level, old.len()), (3, 1));
        assert!(entries("").is_empty() && !is_log("plain\ntext"));
        assert_eq!(entries("plain\ntext\n")[0].text, "plain\ntext");
    }

    #[test]
    fn logs_merge_by_time_and_name_their_messages() {
        let all = merge([("Build", BUILD), ("Server", SERVER)], None);
        assert_eq!(
            all,
            "2026-01-02 10:00:00.000 [info] [Build] start\n\
            2026-01-02 10:00:01.000 [warning] [Server] slow\n\
            2026-01-02 10:00:02.500 [error] [Build] failed\n  at line 1\n  at line 2\n\
            2026-01-02 10:00:02.500 [info] [Server] same time\n\
            2026-01-02 10:00:04.000 [debug] [Build] end\n"
        );
        assert_eq!(merge([("Empty", "")], None), "");
        let since = Some("2026-01-02 10:00:02.500");
        let late = merge([("Build", BUILD), ("Server", SERVER)], since);
        assert_eq!(late, "2026-01-02 10:00:04.000 [debug] [Build] end\n");
        assert_eq!(entries(&line(4, "now\n"))[0].level, 4);
    }

    #[test]
    fn levels_and_words_leave_messages_out() {
        let filter = |text: &str, hidden: [bool; 5]| {
            let text = text.to_owned();
            Filter { text, hidden }.apply(BUILD.to_owned(), true)
        };
        let none = [false; 5];
        assert_eq!(filter(" ", none), (BUILD.to_owned(), vec![]));
        let (text, _) = filter("", [false, true, false, false, true]);
        assert_eq!(text, "2026-01-02 10:00:00.000 [info] start\n");
        // Words can be anywhere in a message, in any case.
        let (text, marks) = filter("LINE 2, nothing", none);
        assert!(text.starts_with("2026-01-02 10:00:02.500 [error]"));
        assert_eq!(marks.len(), 1);
        assert_eq!(&text[marks[0].clone()], "line 2");
        let (text, marks) = filter("!failed, !end", none);
        assert_eq!((text.lines().count(), marks.len()), (1, 0));
        // Without levels each line counts on its own.
        let plain = Filter {
            text: "\"a, b\"".into(),
            hidden: [true; 5],
        };
        let (text, _) = plain.apply("a\na, b\nb\n".into(), true);
        assert_eq!(text, "a, b\n");
        // Text that only looks like a log has no levels to choose.
        let levels = Filter {
            hidden: [true; 5],
            ..Default::default()
        };
        assert_eq!(levels.apply(BUILD.into(), false).0, BUILD);
        assert_eq!(levels.apply(BUILD.into(), true).0, "");
    }
}
