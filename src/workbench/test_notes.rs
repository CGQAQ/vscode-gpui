//! What test runs say about the lines of open files: why a test failed, and
//! what it wrote for a place in its file.
use super::{
    test_results::{Runs, Subject},
    *,
};
use crate::{document::same_text, host::testing::Failure};
use gpui::EntityId;
use gpui_kit::component::input::{OverviewRulerDecoration, OverviewRulerLane, Rope, RopeExt};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
};

const ALL: &str = "testing.showAllMessages";
/// So many letters of what a test wrote are shown.
const MOST: usize = 128;
/// So many letters of a value that is not the expected one.
const SIDE: usize = 30;

/// What an edit removes together: the messages of a test in a run, or a single
/// one that no test has written.
type Owner = (String, Result<String, usize>);

/// A message, at the line where it was when the tests ran.
#[derive(Clone, Debug, PartialEq)]
struct Said {
    owner: Owner,
    line: usize,
    /// The first and the last line of its test in this file.
    test: Option<(usize, usize)>,
    error: bool,
    text: String,
    whole: Rc<str>,
    subject: Option<Subject>,
}

/// A message where it is in the text by now.
#[derive(Clone, Debug)]
pub(super) struct Note {
    said: Rc<Said>,
    line: Range<usize>,
    test: Option<Range<usize>>,
    pub row: usize,
}

impl Note {
    pub fn is_error(&self) -> bool {
        self.said.error
    }

    pub fn text(&self) -> &str {
        &self.said.text
    }

    pub fn whole(&self) -> &str {
        &self.said.whole
    }

    pub fn subject(&self) -> Option<&Subject> {
        self.said.subject.as_ref()
    }

    /// Whether an edit has changed its line or its test. What is below an
    /// error did not lead to it.
    fn is_outdated(&self, edits: &document::Tracked) -> bool {
        edits.iter().any(|edit| {
            let Range { start, end } = edit.old;
            let is_above = start <= self.line.end;
            let is_in = |test: &Range<usize>| test.start <= start && end <= test.end;
            is_above && end >= self.line.start
                || (is_above || !self.said.error) && self.test.as_ref().is_some_and(is_in)
        })
    }

    fn follow(&mut self, edits: &document::Tracked, text: &Rope) {
        let start = edits.place(self.line.start, false).min(text.len());
        self.row = text.offset_to_point(start).row;
        self.line = line_of(self.row, text);
        if let Some(test) = &mut self.test {
            let start = edits.place(test.start, true);
            *test = start..edits.place(test.end, false).max(start);
        }
    }
}

fn line_of(row: usize, text: &Rope) -> Range<usize> {
    text.line_start_offset(row)..text.line_end_offset(row)
}

/// Where messages are shown.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Home {
    Editor(EntityId),
    /// The modified text of the comparison with this version, which has no
    /// editor.
    Still(u64),
}

/// Everything that decides which messages there are.
#[derive(Debug, PartialEq)]
struct State {
    changes: u64,
    all: bool,
    output: bool,
    open: Vec<EntityId>,
    still: Vec<u64>,
}

#[derive(Default)]
pub(super) struct Notes {
    /// By the name that the host has for a text.
    files: HashMap<PathBuf, Vec<Note>>,
    /// Those of comparisons without an editor.
    still: HashMap<u64, Vec<Note>>,
    outdated: HashSet<Owner>,
    state: Option<State>,
    rulers: HashMap<EntityId, ruler::Ruler>,
    /// Files by the names that tests have for them.
    names: HashMap<PathBuf, PathBuf>,
    /// Where they are, for the checks of the desktop.
    #[cfg(feature = "smoke")]
    pub places: HashMap<(Home, usize), gpui::Bounds<gpui::Pixels>>,
}

/// A text without its middle, if it has more letters than this.
fn short(text: &str, most: usize) -> String {
    let count = text.chars().count();
    if count <= most {
        return text.to_owned();
    }
    let first = most.div_ceil(2) - 1;
    let last = most - first - 1;
    let start: String = text.chars().take(first).collect();
    let end: String = text.chars().skip(count - last).collect();
    format!("{start}…{end}")
}

/// All white space between two words becomes one space.
fn spaced(text: &str) -> String {
    let mut out = String::new();
    for letter in text.chars() {
        if !letter.is_whitespace() {
            out.push(letter);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out
}

fn reason(failure: &Failure) -> String {
    if let (Some(expected), Some(actual)) = (&failure.expected, &failure.actual) {
        let [actual, expected] = [actual, expected].map(|side| short(&spaced(side), SIDE));
        return format!("{actual} != {expected}");
    }
    match failure.title.0.as_str() {
        "" => "Test Failed".to_owned(),
        first => first.to_owned(),
    }
}

/// The lines of a text as one, which ends early if it is long.
fn joined(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find('\n') {
        let line = &rest[..at];
        out.push_str(line.strip_suffix('\r').unwrap_or(line));
        out.push(' ');
        rest = rest[at + 1..].trim_start();
    }
    out.push_str(rest);
    match out.chars().count() > MOST {
        true => out.chars().take(MOST - 1).chain(['…']).collect(),
        false => out,
    }
}

/// The files that are open, by the names that tests have for them.
struct Files<'a> {
    names: &'a mut HashMap<PathBuf, PathBuf>,
    open: HashSet<PathBuf>,
}

impl Files<'_> {
    fn open(&mut self, name: &Path) -> Option<PathBuf> {
        if !self.names.contains_key(name) {
            let file = workspace::canonicalize(name).unwrap_or_else(|_| name.to_owned());
            self.names.insert(name.to_owned(), file);
        }
        self.open.get(&self.names[name]).cloned()
    }
}

/// The messages of the last run or of all of them. A line has only one, and
/// errors come first.
fn said(
    runs: &Runs,
    (all, output): (bool, bool),
    outdated: &HashSet<Owner>,
    files: &mut Files,
) -> HashMap<PathBuf, Vec<Said>> {
    let mut found = HashMap::<PathBuf, Vec<Said>>::new();
    let mut taken = HashSet::new();
    let mut add = |file: PathBuf, said: Said| {
        if taken.insert((file.clone(), said.line)) {
            found.entry(file).or_default().push(said);
        }
    };
    let runs = &runs[..if all { runs.len() } else { runs.len().min(1) }];
    for run in runs {
        for test in run.tests.iter().filter(|test| !test.failures.is_empty()) {
            let owner = (run.id.clone(), Ok(test.id.clone()));
            if outdated.contains(&owner) {
                continue;
            }
            let home = (test.at.as_ref()).and_then(|at| Some((files.open(at.name())?, at)));
            let mut failures: Vec<_> = test.failures.iter().enumerate().collect();
            failures.sort_by_key(|(_, failure)| failure.task);
            for (ix, failure) in failures {
                let mut seen = vec![];
                for (name, line) in failure.places() {
                    let Some(file) = files.open(name).filter(|file| !seen.contains(file)) else {
                        continue;
                    };
                    seen.push(file.clone());
                    let home = home.as_ref().filter(|(home, _)| *home == file);
                    let said = Said {
                        owner: owner.clone(),
                        line,
                        test: home.map(|(_, at)| (at.start.line, at.end.line)),
                        error: true,
                        text: reason(failure),
                        whole: failure.text.as_str().into(),
                        subject: Some(Subject {
                            run: run.id.clone(),
                            task: failure.task,
                            test: Some(test.id.clone()),
                            message: Some(ix),
                        }),
                    };
                    add(file, said);
                }
            }
        }
    }
    for run in runs.iter().filter(|_| output) {
        let tests = run.tests.iter().map(|test| (Some(test), &test.located));
        for (test, located) in tests.chain([(None, &run.located)]) {
            for ((task, name, line), text) in located {
                let owner = test.map_or(Err(*line), |test| Ok(test.id.clone()));
                let owner = (run.id.clone(), owner);
                let Some(file) = files.open(name).filter(|_| !outdated.contains(&owner)) else {
                    continue;
                };
                let home = test.and_then(|test| test.at.as_ref());
                let home = home.filter(|at| files.open(at.name()).as_ref() == Some(&file));
                let said = Said {
                    owner,
                    line: *line,
                    test: home.map(|at| (at.start.line, at.end.line)),
                    error: false,
                    text: joined(text),
                    whole: text.clone(),
                    subject: test.map(|test| Subject {
                        run: run.id.clone(),
                        task: *task,
                        test: Some(test.id.clone()),
                        message: None,
                    }),
                };
                add(file, said);
            }
        }
    }
    found
}

/// Where the messages go in this text. Those that are in it already have moved
/// with it.
fn placed(said: Vec<Said>, old: &[Note], text: &Rope) -> Vec<Note> {
    fn key(said: &Said) -> (&Owner, usize, bool) {
        (&said.owner, said.line, said.error)
    }
    let old: HashMap<_, _> = old.iter().map(|note| (key(&note.said), note)).collect();
    let last = text.lines_len().saturating_sub(1);
    let mut taken = HashSet::new();
    let mut notes = vec![];
    for said in said {
        // The lines of errors must exist. Others go to the last line.
        if said.error && said.line > last {
            continue;
        }
        let known = old.get(&key(&said)).copied().cloned();
        let note = match known {
            Some(old) => Note {
                said: Rc::new(said),
                ..old
            },
            None => {
                let row = said.line.min(last);
                let test = said
                    .test
                    .filter(|(from, _)| *from <= last)
                    .map(|(from, to)| {
                        text.line_start_offset(from)..text.line_end_offset(to.clamp(from, last))
                    });
                let line = line_of(row, text);
                let said = Rc::new(said);
                Note {
                    said,
                    line,
                    test,
                    row,
                }
            }
        };
        if taken.insert(note.row) {
            notes.push(note);
        }
    }
    notes.sort_by_key(|note| note.row);
    notes
}

/// The message of a row. An edit can bring two into one row, which shows the
/// first then.
pub(super) fn on(notes: &[Note], row: usize) -> Option<&Note> {
    let first = notes.partition_point(|note| note.row < row);
    notes.get(first).filter(|note| note.row == row)
}

impl Workbench {
    /// Comparisons whose modified text is a file, but not in an editor.
    fn still_files(&self) -> impl Iterator<Item = (PathBuf, &diff::DiffEditor)> {
        let all = self.tabs.iter().flat_map(|tab| {
            let (own, page) = match tab {
                Tab::Diff(diff, _) => (Some(&**diff), None),
                Tab::Changes(page) => (None, Some(page)),
                _ => (None, None),
            };
            let listed = page.into_iter().flat_map(|page| page.read_files());
            own.into_iter().chain(listed)
        });
        let still = all.filter(|diff| !diff.types_modified() && diff.cells.is_none());
        still.filter_map(|diff| Some((diff.modified_path()?, diff)))
    }

    /// Look again at what the last runs said, if anything about it has changed.
    pub(super) fn sync_test_notes(&mut self, cx: &mut Context<Self>) {
        if self.results.runs.is_empty() && self.test_notes.state.is_none() {
            return;
        }
        let texts = self.tabs.iter().flat_map(Tab::texts);
        let views = self.linked_views().map(|view| view.editor.entity_id());
        let state = State {
            changes: self.results.changes,
            all: self.settings.get(ALL, "") == true,
            output: self.results.memory.inline_output,
            open: { texts.map(|doc| doc.editor.entity_id()) }
                .chain(views)
                .collect(),
            still: self.still_files().map(|(_, diff)| diff.version).collect(),
        };
        if self.test_notes.state.as_ref() == Some(&state) {
            return;
        }
        let shown = (state.all, state.output);
        let still: Vec<_> = (self.still_files())
            .map(|(path, diff)| (path, diff.version))
            .collect();
        self.test_notes.state = Some(state);
        let runs = &self.results.runs;
        let notes = &mut self.test_notes;
        (notes.outdated).retain(|(run, _)| runs.run(run).is_some());
        let docs: Vec<_> = self.tabs.iter().flat_map(Tab::texts).collect();
        let open = docs.iter().filter_map(|doc| doc.key()).map(Path::to_owned);
        let listed = still.iter().map(|(path, _)| path.clone());
        let mut files = Files {
            names: &mut notes.names,
            open: open.chain(listed).collect(),
        };
        let mut found = said(runs, shown, &notes.outdated, &mut files);
        let old = std::mem::take(&mut notes.files);
        let still = still.into_iter().filter_map(|(path, version)| {
            let said = found.get(&path)?.clone();
            Some((path, version, said))
        });
        let still: Vec<_> = still.collect();
        for doc in docs {
            let Some((file, said)) = doc.key().and_then(|key| found.remove_entry(key)) else {
                continue;
            };
            let old = old.get(&file).map_or(&[][..], |old| old);
            let text = doc.editor.read(cx).text().clone();
            notes.files.insert(file, placed(said, old, &text));
            self.decorations.watch(&doc.editor, cx);
        }
        let still = still.into_iter().filter_map(|(path, version, said)| {
            let text = self.comparison(version)?.modified_rope();
            // They have moved already in an open editor with the same text.
            let open = self.text_at(&path);
            let same = open.is_some_and(|doc| same_text(doc.editor.read(cx).text(), &text));
            let moved = self.test_notes.files.get(&path).filter(|_| same);
            let notes = moved.cloned().unwrap_or_else(|| placed(said, &[], &text));
            Some((version, notes))
        });
        self.test_notes.still = still.collect();
        self.sync_note_rulers(cx);
        if self.results.runs.is_empty() {
            self.test_notes = Notes::default();
        }
    }

    /// Marks beside the scroll bar for what tests have written.
    fn sync_note_rulers(&mut self, cx: &mut Context<Self>) {
        let mut editors: Vec<_> = (self.linked_views().map(|view| view.editor.clone())).collect();
        let texts = self.tabs.iter().flat_map(Tab::texts);
        editors.extend(texts.map(|doc| doc.editor.clone()));
        let color = theme::line(cx, "editorOverviewRuler.infoForeground");
        let mut open = HashSet::new();
        for editor in editors {
            let id = editor.entity_id();
            let notes = self.notes_in(id).unwrap_or_default().iter();
            let marks: Vec<_> = notes
                .filter(|note| !note.is_error())
                .map(|note| {
                    OverviewRulerDecoration::new(note.line.clone())
                        .with_lane(OverviewRulerLane::Right)
                        .with_color(color.into())
                })
                .collect();
            if marks.is_empty() && !self.test_notes.rulers.contains_key(&id) {
                continue;
            }
            open.insert(id);
            let rulers = &mut self.test_notes.rulers;
            let ruler = rulers.entry(id).or_insert_with(|| {
                editor.update(cx, |state, cx| ruler::Ruler::new(state, vec![], cx))
            });
            ruler.set(marks, cx);
        }
        self.test_notes.rulers.retain(|id, _| open.contains(id));
    }

    /// Move the messages of a tab with its text. Those about something else by
    /// now go away until the tests run again.
    pub(super) fn notes_edited(
        &mut self,
        ix: usize,
        edits: &document::Tracked,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.tabs[ix].text() else {
            return;
        };
        let files = &mut self.test_notes.files;
        let Some(notes) = doc.key().and_then(|key| files.get_mut(key)) else {
            return;
        };
        let count = self.test_notes.outdated.len();
        let outdated = notes.iter().filter(|note| note.is_outdated(edits));
        (self.test_notes.outdated).extend(outdated.map(|note| note.said.owner.clone()));
        if self.test_notes.outdated.len() > count {
            self.test_notes.state = None;
        }
        let text = doc.editor.read(cx).text();
        for note in notes {
            note.follow(edits, text);
        }
    }

    pub(super) fn notes_at(&self, home: Home) -> Option<&[Note]> {
        match home {
            Home::Editor(editor) => self.notes_in(editor),
            Home::Still(version) => {
                let notes = self.test_notes.still.get(&version)?;
                (!notes.is_empty()).then_some(notes)
            }
        }
    }

    /// The messages in the text of an editor, by their rows.
    pub(super) fn notes_in(&self, editor: EntityId) -> Option<&[Note]> {
        if self.test_notes.files.is_empty() {
            return None;
        }
        let notes = self.test_notes.files.get(self.text_behind(editor)?.key()?);
        notes.map(Vec::as_slice).filter(|notes| !notes.is_empty())
    }

    /// Whether the peek shows this message already.
    pub(super) fn peeks_at(&self, note: &Note) -> bool {
        let peek = self.results.peek.as_ref();
        let subject = peek.and_then(|peek| peek.viewer.subject.as_ref());
        subject.is_some() && subject == note.subject()
    }

    pub(super) fn open_note(
        &mut self,
        home: Home,
        row: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let note = self.notes_at(home).and_then(|notes| on(notes, row));
        if let Some(subject) = note.and_then(Note::subject).cloned() {
            self.peek_result(subject, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::testing::RunPatch;

    const FILE: &str = "memory:/sum.test";

    fn place(line: usize, end: usize) -> Value {
        json!({"uri":FILE,"start":{"line":line,"character":0},"end":{"line":end,"character":1}})
    }

    fn runs(list: Value) -> Runs {
        let mut runs = Runs::default();
        let patches: Vec<RunPatch> = serde_json::from_value(list).unwrap();
        runs.apply(patches, &[]);
        runs
    }

    fn run(id: &str, order: u64, tests: Value, output: Value) -> Value {
        json!({"id":id,"order":order,"name":id,"running":false,"continuous":false,"quiet":false,
            "tasks":[{"name":"","running":false}],"tests":tests,"output":output})
    }

    fn test(id: &str, lines: (usize, usize), messages: Value) -> Value {
        json!({"id":id,"label":id,"parents":[],"at":place(lines.0, lines.1),"run":true,
            "debug":false,"states":["failed"],"messages":messages})
    }

    fn error(line: usize, text: &str) -> Value {
        json!({"task":0,"text":text,"location":place(line, line)})
    }

    fn lines(runs: &Runs, shown: (bool, bool), outdated: &[Owner]) -> Vec<(usize, String)> {
        let mut files = Files {
            names: &mut HashMap::new(),
            open: HashSet::from([FILE.into()]),
        };
        let outdated = outdated.iter().cloned().collect();
        let mut found = said(runs, shown, &outdated, &mut files);
        let mut found = found.remove(Path::new(FILE)).unwrap_or_default();
        found.sort_by_key(|said| said.line);
        found
            .into_iter()
            .map(|said| (said.line, said.text))
            .collect()
    }

    #[test]
    fn long_texts_become_short() {
        let letters: String = ('a'..='z').chain('A'..='Z').collect();
        assert_eq!(short("a value", 30), "a value");
        assert_eq!(short(&letters, 30), "abcdefghijklmn…LMNOPQRSTUVWXYZ");
        assert_eq!(spaced(" a\n\t b  c"), " a b c");
        assert_eq!(joined("one\r\n   two\n\nthree\n"), "one two three ");
        let long = joined(&"ö".repeat(129));
        assert_eq!(
            (long.chars().count(), long.chars().last()),
            (128, Some('…'))
        );
        assert_eq!(joined(&"ö".repeat(128)), "ö".repeat(128));
    }

    #[test]
    fn a_line_has_the_first_error_or_what_was_written_last() {
        let differs = json!({"task":0,"text":"Wrong","location":place(4, 4),
            "expected":"4\n5","actual":"3"});
        let trace = json!({"task":0,"text":"\n","stack":[
            {"label":"a","at":{"uri":"memory:/other","start":{"line":1,"character":0},
                "end":{"line":1,"character":0}}},
            {"label":"no line","rough":true,"at":place(0, 0)},
            {"label":"b","at":place(7, 7)},{"label":"c","at":place(8, 8)}]});
        let wrote =
            |from: usize, line| json!({"task":0,"from":from,"to":from + 2,"at":place(line, line)});
        let tests = json!([
            test(
                "a",
                (3, 5),
                json!([
                    differs,
                    error(4, "Second"),
                    wrote(0, 4),
                    wrote(2, 5),
                    wrote(4, 5)
                ])
            ),
            test("b", (6, 9), json!([trace])),
        ]);
        let output = json!([{"task":0,"text":"k\nl\nm\n"},
            {"task":0,"text":"alone","at":place(5, 5)},{"task":0,"text":"first","at":place(1, 1)},
            {"task":0,"text":"second","at":place(1, 1)}]);
        let old = run(
            "old",
            1,
            json!([test(
                "a",
                (3, 5),
                json!([error(2, "Old"), error(4, "Older")])
            )]),
            json!([]),
        );
        let runs = runs(json!([old, run("new", 2, tests, output)]));
        let row = |line: usize, text: &str| (line, text.to_owned());
        let errors = [row(4, "3 != 4 5"), row(7, "Test Failed")];
        assert_eq!(lines(&runs, (false, false), &[]), errors);
        let all = [
            row(1, "first"),
            row(4, "3 != 4 5"),
            row(5, "m "),
            row(7, "Test Failed"),
        ];
        assert_eq!(lines(&runs, (false, true), &[]), all);
        assert_eq!(lines(&runs, (true, false), &[])[0], row(2, "Old"));
        // An edit in a test takes away all that the run says about it.
        let outdated = [("new".into(), Ok("a".into())), ("new".into(), Err(1))];
        let rest = [row(5, "alone"), row(7, "Test Failed")];
        assert_eq!(lines(&runs, (false, true), &outdated), rest);
    }

    fn note(line: usize, test: Option<(usize, usize)>, error: bool) -> Said {
        Said {
            owner: ("run".into(), Ok(line.to_string())),
            line,
            test,
            error,
            text: line.to_string(),
            whole: "".into(),
            subject: None,
        }
    }

    #[test]
    fn messages_follow_the_text_until_it_changes_what_they_are_about() {
        let old = "0\n11\n22\n33\n44\n";
        let text = Rope::from(old);
        let said = vec![
            note(9, None, true),
            note(3, Some((1, 3)), true),
            note(1, Some((1, 3)), false),
            note(8, None, false),
        ];
        let notes = placed(said.clone(), &[], &text);
        let rows = |notes: &[Note]| notes.iter().map(|note| note.row).collect::<Vec<_>>();
        assert_eq!(rows(&notes), [1, 3, 5]);
        let after = |new: &str| {
            let edits = document::Tracked::between(old, new);
            let text = Rope::from(new);
            let kept = notes.iter().filter(|note| !note.is_outdated(&edits));
            let mut kept: Vec<_> = kept.cloned().collect();
            kept.iter_mut().for_each(|note| note.follow(&edits, &text));
            kept.iter()
                .map(|note| (note.said.line, note.row))
                .collect::<Vec<_>>()
        };
        // Lines above.
        assert_eq!(after("0x\nnew\n11\n22\n33\n44\n"), [(1, 2), (3, 4), (8, 6)]);
        // In the test, but after its first message and before the error.
        assert_eq!(after("0\n11\n2x2\n33\n44\n"), [(8, 5)]);
        // Below the test.
        assert_eq!(after("0\n11\n22\n33\n4x4\n"), [(1, 1), (3, 3), (8, 5)]);
        // The line itself.
        assert_eq!(after("0\n11\n22\n3x3\n44\n"), [(8, 5)]);
        // What moved stays there when the runs say something else.
        let mut moved = notes.clone();
        let new = Rope::from("0x\nnew\n11\n22\n33\n44\n");
        let edits = document::Tracked::between(old, "0x\nnew\n11\n22\n33\n44\n");
        moved.iter_mut().for_each(|note| note.follow(&edits, &new));
        assert_eq!(rows(&placed(said[1..].to_vec(), &moved, &new)), [2, 4, 6]);
        assert!(on(&moved, 3).is_none());
        assert_eq!(on(&moved, 4).unwrap().text(), "3");
    }

    #[test]
    fn an_error_stays_if_something_below_it_changes() {
        let text = Rope::from("0\n1\n2\n3\n");
        let edits = document::Tracked::between("0\n1\n2\n3\n", "0\n1\n2x\n3\n");
        let said = vec![note(0, Some((0, 3)), true), note(1, Some((0, 3)), false)];
        let notes = placed(said, &[], &text);
        let outdated = notes.iter().map(|note| note.is_outdated(&edits));
        assert_eq!(outdated.collect::<Vec<_>>(), [false, true]);
    }
}
