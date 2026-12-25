//! The suggestions that fit what is typed, best first. The order follows
//! `terminalCompletionModel.ts` of Code - OSS.
use super::Line;
use crate::{
    host::terminals::Completion,
    terminal::Shell,
    workbench::completions::score::{Score, Scorer, Word},
    workspace::tree::{NameKey, loose_key},
};
use std::cmp::Ordering;

/// Kinds as in `vscode.TerminalCompletionItemKind`.
pub(super) const FILE: u8 = 0;
pub(super) const FOLDER: u8 = 1;
const METHOD: u8 = 2;
const ALIAS: u8 = 3;
const ARGUMENT: u8 = 4;
const FILE_LINK: u8 = 8;
pub(super) const FOLDER_LINK: u8 = 9;
const BRANCH: u8 = 11;
/// What the shell suggests by itself, and the same always at the top.
pub(super) const INLINE: u8 = 100;
pub(super) const INLINE_TOP: u8 = 101;

pub(super) struct Item {
    pub data: Completion,
    /// Where the text begins that it replaces, in bytes.
    pub start: usize,
    word: Word,
    /// Without the end of a file name.
    stem: String,
    end: String,
    /// With one kind of separator, and none at the end.
    path: String,
    /// As people sort the whole name and the stem: dots and dashes don't count.
    order: [NameKey; 2],
    penalty: bool,
}

/// One suggestion in the list and which letters of it match.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Row {
    pub item: usize,
    pub score: Score,
}

fn punctuation(ch: char) -> bool {
    "[]{}().,;:!?/\\-_@#~*%^=$".contains(ch)
}

impl Item {
    pub fn new(data: Completion, start: usize, separator: Option<char>) -> Self {
        let named = data.kind == Some(FILE) || data.file;
        let mut low = data.label.to_lowercase();
        let windows = separator.map_or(low.contains('\\'), |it| it == '\\');
        let mut word = Word::new(&data.label);
        if windows && (named || data.kind == Some(BRANCH)) {
            low = low.replace('/', "\\");
            word = Word::new(&data.label.replace('/', "\\"));
        }
        let dot = low.rfind('.').filter(|&at| named && at > 0);
        let (stem, end) = match dot {
            Some(at) => (low[..at].to_owned(), low[at + 1..].to_owned()),
            None => (low.clone(), String::new()),
        };
        let mut path = low.clone();
        if windows && (named || data.kind == Some(FOLDER)) {
            path = path.replace('\\', "/");
        }
        if data.kind == Some(FOLDER) && path.ends_with('/') {
            path.pop();
        }
        let last = stem.trim_end_matches(['/', '\\']);
        let last = last.rsplit(['/', '\\']).next().unwrap_or_default();
        let penalty = last.starts_with('_') || !stem.is_empty() && stem.chars().all(punctuation);
        Self {
            data,
            start,
            order: [loose_key(&low), loose_key(&stem)],
            word,
            stem,
            end,
            path,
            penalty,
        }
    }

    fn resource(&self) -> bool {
        matches!(
            self.data.kind,
            Some(FILE | FOLDER | FILE_LINK | FOLDER_LINK)
        )
    }

    pub fn inline(&self) -> bool {
        matches!(self.data.kind, Some(INLINE | INLINE_TOP))
    }

    /// Blanks are part of a path, not the end of it.
    pub fn insertion(&self, shell: Shell) -> String {
        let label = &self.data.label;
        let sign = match shell {
            Shell::Prompt => return label.clone(),
            Shell::Pwsh => '`',
            _ => '\\',
        };
        if !self.resource() && !self.data.file {
            return label.clone();
        }
        let mut text = String::with_capacity(label.len());
        for ch in label.chars() {
            if ch == ' ' && !text.ends_with(sign) {
                text.push(sign);
            }
            text.push(ch);
        }
        text
    }
}

/// Which names win for a program at the start of the line.
fn rank(end: &str) -> i32 {
    let windows = cfg!(windows);
    match end {
        "ps1" if windows => 9,
        "exe" if windows => 8,
        "bat" | "cmd" if windows => 7,
        "msi" | "com" if windows => 6,
        "sh" | "bash" | "zsh" | "fish" if windows => -5,
        "csh" | "ksh" if windows => -6,
        "ps1" | "sh" | "bash" | "zsh" | "fish" | "py" | "pl" if !windows => 5,
        "csh" | "ksh" if !windows => 4,
        "bat" | "cmd" | "exe" if !windows => -5,
        _ => 0,
    }
}

fn compare(line: &str, (a, a_score): (&Item, i32), (b, b_score): (&Item, i32)) -> Ordering {
    let (x, y) = (&a.data, &b.data);
    let is = |kind: u8| (x.kind == Some(kind), y.kind == Some(kind));
    let first = |(a, b): (bool, bool)| b.cmp(&a);
    let both = |kind: u8| is(kind) == (true, true);
    let mut order = first(is(INLINE_TOP))
        .then(b_score.cmp(&a_score))
        .then(first(is(INLINE)))
        .then(a.penalty.cmp(&b.penalty));
    if order.is_eq() && both(FILE) && !line.contains(' ') {
        order = (a.order[1].cmp(&b.order[1]))
            .then(a.stem.len().cmp(&b.stem.len()))
            .then(rank(&b.end).cmp(&rank(&a.end)))
            .then(a.end.len().cmp(&b.end.len()));
    }
    let git = line.trim_start().strip_prefix("git");
    if order.is_eq()
        && both(ARGUMENT)
        && git.is_some_and(|rest| !rest.starts_with(|ch: char| ch.is_alphanumeric() || ch == '_'))
    {
        let main = |text: &str| matches!(text, "main" | "master");
        order = first((main(&x.label), main(&y.label)));
    }
    if order.is_eq() && both(METHOD) {
        let value = |data: &Completion| {
            let described = u8::from(data.note.is_some());
            let known =
                u8::from(!data.detail.is_empty()) + 2 * u8::from(!data.documentation.is_empty());
            2 * described + known
        };
        order = value(y).cmp(&value(x));
    }
    if order.is_eq() && both(FOLDER) && !a.path.is_empty() && !b.path.is_empty() {
        let depth = |item: &Item| item.path.matches('/').count();
        order = depth(a).cmp(&depth(b));
        if order.is_eq() && a.path != b.path {
            if b.path.starts_with(&a.path) {
                order = Ordering::Less;
            } else if a.path.starts_with(&b.path) {
                order = Ordering::Greater;
            }
        }
    }
    if order.is_eq() && x.kind != y.kind {
        let command = |data: &Completion| matches!(data.kind, Some(METHOD | ALIAS));
        order = first((command(x), command(y)))
            .then(first(is(ARGUMENT)))
            .then(a.resource().cmp(&b.resource()));
    }
    order.then_with(|| a.order[0].cmp(&b.order[0]))
}

/// Merge sort, because the rules above can contradict each other. The sorting
/// of the standard library gives up on that.
fn arrange<T>(mut rows: Vec<T>, order: &impl Fn(&T, &T) -> Ordering) -> Vec<T> {
    if rows.len() < 2 {
        return rows;
    }
    let right = rows.split_off(rows.len() / 2);
    let mut left = arrange(rows, order).into_iter().peekable();
    let mut right = arrange(right, order).into_iter().peekable();
    let mut out = vec![];
    while let (Some(a), Some(b)) = (left.peek(), right.peek()) {
        let next = if order(a, b).is_gt() {
            right.next()
        } else {
            left.next()
        };
        out.extend(next);
    }
    out.extend(left);
    out.extend(right);
    out
}

/// The rows for this line. `separator` is what folders have in their names, if
/// there are some, and then both kinds of slashes mean the same.
pub(super) fn filter(items: &[Item], line: &Line, separator: Option<char>) -> Vec<Row> {
    let mut scorer = Scorer::new(true, false);
    let mut prefix = line.prefix().to_owned();
    if let Some(separator) = separator {
        // Both are one byte, so all places stay.
        prefix = prefix.replace(['/', '\\'], &separator.to_string());
    }
    let mut typed: Option<(usize, Word)> = None;
    let mut rows = vec![];
    for (ix, item) in items.iter().enumerate() {
        let Some(text) = prefix.get(item.start..) else {
            continue;
        };
        if typed.as_ref().is_none_or(|(start, _)| *start != item.start) {
            typed = Some((item.start, Word::new(text)));
        }
        let Some((_, word)) = &typed else {
            continue;
        };
        let from = word.blanks();
        let score = if from >= word.len() {
            Some(Score::default())
        } else {
            scorer.score(word, from, &item.word)
        };
        rows.extend(score.map(|score| Row { item: ix, score }));
    }
    arrange(rows, &|a: &Row, b: &Row| {
        compare(
            &prefix,
            (&items[a.item], a.score.value),
            (&items[b.item], b.score.value),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, kind: u8) -> Completion {
        Completion {
            label: label.into(),
            kind: Some(kind),
            ..Default::default()
        }
    }

    fn sorted(typed: &str, start: usize, all: Vec<Completion>) -> Vec<String> {
        placed(typed, start, all, '\\')
    }

    fn placed(typed: &str, start: usize, all: Vec<Completion>, separator: char) -> Vec<String> {
        let folder = all.iter().any(|data| data.kind == Some(FOLDER));
        let items: Vec<_> = (all.into_iter())
            .map(|data| Item::new(data, start, Some(separator)))
            .collect();
        let line = Line {
            text: typed.into(),
            cursor: typed.len(),
            ..Default::default()
        };
        filter(&items, &line, folder.then_some(separator))
            .into_iter()
            .map(|row| items[row.item].data.label.clone())
            .collect()
    }

    #[test]
    fn suggestions_have_the_same_order_as_in_vs_code() {
        use crate::terminal::conform::{SYSTEM, examples};
        type Row = (String, usize, Vec<Vec<serde_json::Value>>, Vec<String>);
        for (typed, start, items, expected) in examples::<Row>(&format!("orders {SYSTEM}")) {
            let items = items.iter().map(|row| Completion {
                note: row.get(2).and_then(|note| note.as_str()).map(str::to_owned),
                ..item(row[0].as_str().unwrap(), row[1].as_u64().unwrap() as u8)
            });
            assert_eq!(
                placed(&typed, start, items.collect(), '/'),
                expected,
                "{typed:?}"
            );
        }
    }

    #[test]
    fn commands_come_before_files_and_those_before_nothing_that_fits() {
        let all = || {
            vec![
                item(".\\gitk.txt", FILE),
                item("gitk", METHOD),
                item("git", METHOD),
                item("ls", METHOD),
                item("gti", ALIAS),
                item(".\\src\\", FOLDER),
            ]
        };
        assert_eq!(sorted("gi", 0, all())[..2], ["git", "gitk"]);
        assert_eq!(
            sorted("", 0, all()),
            ["git", "gitk", "gti", "ls", ".\\gitk.txt", ".\\src\\"]
        );
        assert_eq!(sorted("./s", 0, all()), [".\\src\\"]);
    }

    #[test]
    fn what_the_shell_suggests_can_always_be_first() {
        let all = |kind| vec![item("status", ARGUMENT), item("stash pop", kind)];
        assert_eq!(sorted("git sta", 4, all(INLINE_TOP))[0], "stash pop");
        assert_eq!(sorted("git status", 4, all(INLINE)), ["status"]);
        let equal = vec![item("status", ARGUMENT), item("status", INLINE)];
        assert_eq!(sorted("git sta", 4, equal).len(), 2);
    }

    #[test]
    fn a_program_is_before_its_other_files() {
        let names = ["run.sh", "run.cmd", "run.ps1", "run.exe", "run.txt"];
        let all = names.map(|name| item(name, FILE)).to_vec();
        let order = sorted("run", 0, all);
        if cfg!(windows) {
            assert_eq!(
                order,
                ["run.ps1", "run.exe", "run.cmd", "run.txt", "run.sh"]
            );
        }
        // Everywhere else they are only names.
        let all = vec![
            item("b.ps1", FILE),
            item("a.txt", FILE),
            item("_c.txt", FILE),
        ];
        assert_eq!(sorted("cat ", 4, all), ["a.txt", "b.ps1", "_c.txt"]);
    }

    #[test]
    fn main_branches_and_near_folders_come_first() {
        let names = ["dev", "main", "master", "abc"];
        let all = names.map(|name| item(name, ARGUMENT)).to_vec();
        let order = sorted("git switch ", 11, all);
        assert_eq!(order, ["main", "master", "abc", "dev"]);
        let names = ["..\\", ".\\b\\c\\", ".\\b\\", ".\\", ".\\.git\\"];
        let all = names.map(|name| item(name, FOLDER)).to_vec();
        assert_eq!(
            sorted("cd ", 3, all),
            [".\\b\\", ".\\.git\\", ".\\b\\c\\", ".\\", "..\\"]
        );
    }

    #[test]
    fn a_command_with_a_description_wins() {
        let mut known = item("node", METHOD);
        known.detail = "Runs JavaScript".into();
        assert_eq!(sorted("n", 0, vec![item("nano", METHOD), known])[0], "node");
    }

    #[test]
    fn blanks_in_paths_are_escaped() {
        let insert = |data, shell| Item::new(data, 0, None).insertion(shell);
        let folder = || item("a\\ b/my folder/", FOLDER);
        assert_eq!(insert(folder(), Shell::Bash), "a\\ b/my\\ folder/");
        let file = || item("my file", FILE);
        assert_eq!(insert(file(), Shell::Zsh), "my\\ file");
        assert_eq!(insert(file(), Shell::Pwsh), "my` file");
        assert_eq!(insert(file(), Shell::Prompt), "my file");
        let words = item("two words", ARGUMENT);
        assert_eq!(insert(words, Shell::Bash), "two words");
    }
}
