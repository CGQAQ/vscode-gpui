//! The tests of open files beside their line numbers: which ones a line has,
//! how they ended last, and what a click and the menu do.
use super::{decorations::Icons, *};
use crate::host::{
    Commands, HoverText,
    testing::{Mark, Marked, State},
};
use crate::workbench::locale::{NativeMenu, say};
use gpui::{App, EntityId, Modifiers, MouseButton, MouseDownEvent};
use gpui_kit::component::input::{OverviewRulerDecoration, OverviewRulerLane, Rope, RopeExt};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    ops::Range,
    rc::Rc,
};

const SHOWN: &str = "testing.gutterEnabled";
const CLICK: &str = "testing.defaultGutterClickAction";
/// A line has a menu for each of so many tests, and a list for the others.
const MOST: usize = 30;

/// The tests of a line, and where they are in the text by now.
#[derive(Clone)]
pub(super) struct Placed {
    at: usize,
    pub row: usize,
    pub mark: Rc<Mark>,
}

#[derive(Default)]
pub(super) struct Marks {
    /// By the name that the host has for a text.
    files: HashMap<PathBuf, Rc<[Placed]>>,
    rulers: HashMap<EntityId, ruler::Ruler>,
    /// Where the buttons are, for the checks of the desktop.
    #[cfg(feature = "smoke")]
    pub places: HashMap<(EntityId, usize), gpui::Point<gpui::Pixels>>,
}

/// An entry in the menu of a line.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct RunMarked {
    act: Act,
    tests: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Run(&'static str),
    Using,
    Peek,
    Cancel,
    Reveal,
    More,
}

/// What a click does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Click {
    Run(&'static str),
    Menu,
}

impl Click {
    fn new(setting: &str, alt: bool) -> Self {
        match (setting, alt) {
            ("contextMenu", _) => Self::Menu,
            ("debug", true) => Self::Run("run"),
            ("debug", false) | (_, true) => Self::Run("debug"),
            ("runWithCoverage", false) => Self::Run("coverage"),
            _ => Self::Run("run"),
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Self::Menu => "Click for test options",
            Self::Run("debug") => "Click to debug tests, right click for more options",
            Self::Run("coverage") => {
                "Click to run tests with coverage, right click for more options"
            }
            Self::Run(_) => "Click to run tests, right click for more options",
        }
    }
}

/// The picture of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Look {
    pub glyph: char,
    /// Its names in themes for icons.
    pub names: [&'static str; 2],
    pub color: &'static str,
}

const RUNS: &str = "testing.runAction";

fn state_look(state: State, retired: bool) -> Option<Look> {
    let (glyph, names, colors) = match state {
        State::Errored => (
            '\u{eb0c}',
            ["testing-error-icon", "issues"],
            ["testing.iconErrored", "testing.iconErrored.retired"],
        ),
        State::Failed => (
            '\u{ea87}',
            ["testing-failed-icon", "error"],
            ["testing.iconFailed", "testing.iconFailed.retired"],
        ),
        State::Passed => (
            '\u{eba4}',
            ["testing-passed-icon", "pass"],
            ["testing.iconPassed", "testing.iconPassed.retired"],
        ),
        State::Queued => (
            '\u{ea82}',
            ["testing-queued-icon", "history"],
            ["testing.iconQueued", "testing.iconQueued.retired"],
        ),
        State::Skipped => (
            '\u{ead6}',
            ["testing-skipped-icon", "debug-step-over"],
            ["testing.iconSkipped", "testing.iconSkipped.retired"],
        ),
        State::Running => ('\u{eb19}', ["spinning-loading", "loading"], [RUNS; 2]),
        State::Unset => return None,
    };
    let color = colors[usize::from(retired)];
    Some(Look {
        glyph,
        names,
        color,
    })
}

fn state_name(state: State) -> &'static str {
    match state {
        State::Errored => "Errored",
        State::Failed => "Failed",
        State::Passed => "Passed",
        State::Queued => "Queued",
        State::Running => "Running",
        State::Skipped => "Skipped",
        State::Unset => "Not yet run",
    }
}

fn rank(state: State) -> usize {
    match state {
        State::Unset => 0,
        State::Skipped => 1,
        State::Passed => 2,
        State::Queued => 3,
        State::Failed => 4,
        State::Errored => 5,
        State::Running => 6,
    }
}

fn is_broken(state: State) -> bool {
    matches!(state, State::Failed | State::Errored)
}

impl Mark {
    /// What matters most of all its tests.
    fn state(&self) -> State {
        let states = self.tests.iter().map(|test| test.state);
        states.max_by_key(|state| rank(*state)).unwrap_or_default()
    }

    /// While Alt is down, the picture shows what a click does then.
    pub(super) fn look(&self, click: &str, alt: bool) -> Look {
        let is_group = self.tests.len() > 1 || self.tests.iter().any(|test| test.group);
        let retired = self.tests.iter().any(|test| test.retired);
        let action = |debug| {
            let (glyph, names) = match (debug, is_group) {
                (true, false) => ('\u{eba8}', ["testing-debug-icon", "debug-alt-small"]),
                (true, true) => ('\u{eba8}', ["testing-debug-all-icon", "debug-alt-small"]),
                (false, false) => ('\u{eb2c}', ["testing-run-icon", "run"]),
                (false, true) => ('\u{eb9e}', ["testing-run-all-icon", "run-all"]),
            };
            Look {
                glyph,
                names,
                color: RUNS,
            }
        };
        match alt {
            true => action(click != "debug"),
            false => state_look(self.state(), retired).unwrap_or_else(|| action(false)),
        }
    }

    /// The tests with their states, in words.
    pub(super) fn words(&self) -> String {
        let tests = self.tests.iter().take(10);
        let tests =
            tests.map(|test| format!("{} ({})", test.label.trim(), say(state_name(test.state))));
        tests.collect::<Vec<_>>().join(", ")
    }

    fn ids(&self) -> Vec<String> {
        self.tests.iter().map(|test| test.id.clone()).collect()
    }
}

/// Where the tests go in this text. Those that the text has moved stay there
/// until an extension has seen the same text.
fn placed(marks: Vec<Mark>, old: &[Placed], synced: bool, text: &Rope) -> Rc<[Placed]> {
    let key = |mark: &Mark| {
        let mut ids = mark.ids();
        ids.sort_unstable();
        ids
    };
    let old: HashMap<_, _> = old.iter().map(|old| (key(&old.mark), old.at)).collect();
    let place = |mark: Mark| {
        let kept = old.get(&key(&mark)).filter(|_| !synced);
        let at = kept.copied().unwrap_or_else(|| {
            let line = mark.line.min(text.lines_len().saturating_sub(1));
            let character = mark.column;
            Pos { line, character }.byte(text)
        });
        let row = text.offset_to_point(at).row;
        let mark = Rc::new(mark);
        Placed { at, row, mark }
    };
    in_order(marks.into_iter().map(place).collect())
}

fn in_order(mut marks: Vec<Placed>) -> Rc<[Placed]> {
    marks.sort_by_key(|placed| placed.at);
    marks.into()
}

fn followed(marks: &[Placed], edits: &document::Tracked, text: &Rope) -> Rc<[Placed]> {
    let place = |placed: &Placed| {
        let at = edits.place(placed.at, false).min(text.len());
        let row = text.offset_to_point(at).row;
        let mark = placed.mark.clone();
        Placed { at, row, mark }
    };
    in_order(marks.iter().map(place).collect())
}

/// The tests of a row. The first ones have it if an edit has brought others.
pub(super) fn on(marks: &[Placed], row: usize) -> Option<&Placed> {
    let first = marks.partition_point(|placed| placed.row < row);
    marks.get(first).filter(|placed| placed.row == row)
}

/// Text that Markdown leaves as it is.
fn literal(text: &str) -> String {
    let mut out = String::new();
    for letter in text.chars() {
        if letter.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(letter);
    }
    out
}

impl Marks {
    pub fn forget(&mut self) {
        self.files.clear();
    }

    pub fn knows(&self, file: &Path) -> bool {
        self.files.contains_key(file)
    }
}

impl Workbench {
    fn text_named(&self, file: &Path) -> Option<&Document> {
        let mut texts = self.tabs.iter().flat_map(Tab::texts);
        texts.find(|doc| doc.key() == Some(file))
    }

    pub(super) fn mark_tests(
        &mut self,
        file: PathBuf,
        version: Option<u64>,
        marks: Vec<Mark>,
        cx: &mut Context<Self>,
    ) {
        let old = self.test_marks.files.remove(&file);
        if let Some(doc) = self.text_named(&file).filter(|_| !marks.is_empty()) {
            let text = doc.editor.read(cx).text().clone();
            let synced = version == Some(doc.version);
            let marks = placed(marks, old.as_deref().unwrap_or_default(), synced, &text);
            self.test_marks.files.insert(file, marks);
        }
        self.sync_test_rulers(cx);
        cx.notify();
    }

    /// Move the tests of a tab with its text.
    pub(super) fn tests_edited(
        &mut self,
        ix: usize,
        edits: &document::Tracked,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.tabs[ix].text() else {
            return;
        };
        let marks = &mut self.test_marks.files;
        if let Some(marks) = doc.key().and_then(|key| marks.get_mut(key)) {
            *marks = followed(marks, edits, doc.editor.read(cx).text());
        }
    }

    /// The tests beside the lines of an editor, if they are shown.
    pub(super) fn tests_beside(&self, editor: EntityId) -> Option<&Rc<[Placed]>> {
        if self.test_marks.files.is_empty() || self.settings.get(SHOWN, "") == false {
            return None;
        }
        self.test_marks.files.get(self.text_behind(editor)?.key()?)
    }

    pub(super) fn test_rows(&self, editor: EntityId) -> Vec<usize> {
        let marks = self.tests_beside(editor).into_iter().flat_map(|m| &**m);
        marks.map(|placed| placed.row).collect()
    }

    fn tests_on(&self, editor: EntityId, row: usize) -> Option<&Rc<Mark>> {
        Some(&on(self.tests_beside(editor)?, row)?.mark)
    }

    /// What a click does now, and how the settings call it.
    pub(super) fn test_click(&self, alt: bool) -> (Click, &str) {
        let setting = self.settings.get(CLICK, "").as_str().unwrap_or("run");
        (Click::new(setting, alt), setting)
    }

    /// Marks beside the scroll bar for tests that failed.
    pub(super) fn sync_test_rulers(&mut self, cx: &mut Context<Self>) {
        let mut editors: Vec<_> = (self.linked_views().map(|view| view.editor.clone())).collect();
        let texts = self.tabs.iter().flat_map(Tab::texts);
        editors.extend(texts.map(|doc| doc.editor.clone()));
        let color = theme::line(cx, "editorOverviewRuler.errorForeground");
        let mut open = HashSet::new();
        for editor in editors {
            let id = editor.entity_id();
            let text = editor.read(cx).text().clone();
            let marks = self.tests_beside(id).into_iter().flat_map(|m| &**m);
            let broken = marks.filter(|placed| is_broken(placed.mark.state()));
            let marks: Vec<_> = broken
                .map(|placed| {
                    let row = placed.row.min(text.lines_len().saturating_sub(1));
                    let line = text.line_start_offset(row)..text.line_end_offset(row);
                    OverviewRulerDecoration::new(line)
                        .with_lane(OverviewRulerLane::Center)
                        .with_color(color.into())
                })
                .collect();
            if marks.is_empty() && !self.test_marks.rulers.contains_key(&id) {
                continue;
            }
            open.insert(id);
            let rulers = &mut self.test_marks.rulers;
            let ruler = rulers.entry(id).or_insert_with(|| {
                editor.update(cx, |state, cx| ruler::Ruler::new(state, vec![], cx))
            });
            ruler.set(marks, cx);
        }
        self.test_marks.rulers.retain(|id, _| open.contains(id));
    }

    /// What a test says in the text, at its first letter.
    pub(super) fn test_words(
        &self,
        editor: EntityId,
        text: &Rope,
        anchor: &Range<usize>,
    ) -> Option<HoverText> {
        let row = text.offset_to_point(anchor.start.min(text.len())).row;
        let placed = on(self.tests_beside(editor)?, row)?;
        // The letters on both sides count as well.
        let near = |a: usize, b: usize| a >= b || text.slice(a..b).chars().count() <= 1;
        if !near(anchor.start, placed.at) || !near(placed.at, anchor.end) {
            return None;
        }
        let mut value = literal(&placed.mark.words()) + "\\.";
        let mut commands = vec![];
        if let Some(test) = placed.mark.tests.iter().find(|test| test.says) {
            let id = json!([test.id]).to_string();
            let id = percent_encoding::utf8_percent_encode(&id, percent_encoding::NON_ALPHANUMERIC);
            let _ = write!(value, " [{}](command:{PEEK}?{id})", say("Peek Test Output"));
            commands.push(PEEK.into());
        }
        Some(HoverText {
            value,
            commands: Commands::Some(commands),
            base: None,
        })
    }

    /// The part of the menu beside a line that is about its tests.
    pub(super) fn tests_menu(&self, editor: EntityId, row: usize) -> NativeMenu {
        let menu = NativeMenu::new();
        let Some(mark) = self.tests_on(editor, row) else {
            return menu;
        };
        if let [test] = &*mark.tests {
            return self.test_entries(test);
        }
        let ids = mark.ids();
        let all = [
            ("Run All Tests", "run", mark.tests.iter().any(|t| t.run)),
            (
                "Run All Tests with Coverage",
                "coverage",
                mark.tests.iter().any(|t| t.coverage),
            ),
            (
                "Debug All Tests",
                "debug",
                mark.tests.iter().any(|t| t.debug),
            ),
        ];
        let menu = { all.into_iter().filter(|(.., can)| *can) }.fold(menu, |menu, entry| {
            let (title, group, _) = entry;
            menu.menu(title, choice(Act::Run(group), ids.clone()))
        });
        let mut tests: Vec<_> = mark.tests.iter().collect();
        tests.sort_by_key(|test| test.rank);
        let menu = tests
            .iter()
            .take(MOST)
            .fold(menu.separator(), |menu, test| {
                menu.names(test.name.trim().to_owned(), self.test_entries(test))
            });
        match tests.len().checked_sub(MOST) {
            None | Some(0) => menu,
            Some(more) => menu.menu(format!("{more} more tests..."), choice(Act::More, ids)),
        }
    }

    /// The same for a line of the active editor, counted from one.
    pub(super) fn tests_menu_here(&self, line: usize) -> NativeMenu {
        match self.tabs.get(self.active).and_then(Tab::editor) {
            Some(editor) => self.tests_menu(editor.entity_id(), line.saturating_sub(1)),
            None => NativeMenu::new(),
        }
    }

    fn test_entries(&self, test: &Marked) -> NativeMenu {
        let entries = [
            ("Run Test", Act::Run("run"), test.run),
            ("Debug Test", Act::Run("debug"), test.debug),
            ("Run with Coverage", Act::Run("coverage"), test.coverage),
            ("Execute Using Profile...", Act::Using, test.other),
            ("Peek Error", Act::Peek, is_broken(test.state)),
            ("Cancel Test Run", Act::Cancel, test.state == State::Running),
            ("Reveal in Test Explorer", Act::Reveal, true),
        ];
        let shown = entries.into_iter().filter(|(.., shown)| *shown);
        let menu = shown.fold(NativeMenu::new(), |menu, (title, act, _)| {
            menu.menu(title, choice(act, vec![test.id.clone()]))
        });
        let target = json!({"id":test.id});
        let spot = menus::MenuSpot::new("testing/item/gutter", test.menu, target);
        self.spot_menu(menu, &spot)
    }

    pub(super) fn run_marked(
        &mut self,
        RunMarked { act, tests }: &RunMarked,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first = tests.first().cloned().unwrap_or_default();
        match act {
            Act::Run(group) => self.run_marks(group, tests, cx),
            Act::Using => self.test_action("runUsing", Some(&first), cx),
            Act::Peek => {
                self.peek_first_error(&first, w, cx);
            }
            Act::Cancel => self.test_action("cancel", None, cx),
            Act::Reveal => {
                let op = "vscode.revealTestInExplorer";
                self.send(json!({"type":"testing","op":op,"args":[first]}));
            }
            Act::More => self.send(json!({"type":"testing","op":"moreTests","args":tests})),
        }
    }

    fn run_marks(&mut self, group: &str, tests: &[String], cx: &mut Context<Self>) {
        if self.host.is_some() && self.can_start_there(cx) {
            self.coverage.clear(cx);
            self.send(json!({"type":"testing","op":"runTests","args":[group, tests]}));
        }
    }

    /// A click on the picture beside a line.
    pub(super) fn click_tests(
        &mut self,
        editor: EntityId,
        row: usize,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = event.button == MouseButton::Right
            || cfg!(target_os = "macos") && event.modifiers.control;
        let (click, _) = self.test_click(event.modifiers.alt);
        match click {
            Click::Run(group) if !menu => {
                if let Some(mark) = self.tests_on(editor, row) {
                    self.run_marks(group, &mark.ids(), cx);
                }
            }
            _ => self.show_tests_menu(editor, row, event, w, cx),
        }
    }

    /// The whole menu of the line where the user works, elsewhere only what
    /// is about tests.
    fn show_tests_menu(
        &mut self,
        editor: EntityId,
        row: usize,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = self.tabs.get(self.active).and_then(Tab::editor);
        if active.is_some_and(|active| active.entity_id() == editor) {
            let event = MouseDownEvent {
                button: MouseButton::Right,
                modifiers: Modifiers::none(),
                ..event.clone()
            };
            self.gutter_point(row + 1, &event, w, cx);
            return;
        }
        let menu = self.tests_menu(editor, row);
        if !menu.is_empty() {
            menu.show(event.position, w, cx);
        }
    }

    /// A click beside a line with tests does not make a breakpoint there. This
    /// says whether they are where the click was.
    pub(super) fn tests_take(
        &self,
        editor: &Entity<EditorState>,
        row: usize,
        cx: &App,
    ) -> Option<bool> {
        let id = editor.entity_id();
        self.tests_on(id, row)?;
        let doc = self.text_behind(id)?;
        let path = doc.path.as_deref();
        let mut points = self.debug.points.iter();
        if points.any(|point| Some(&*point.path) == path && point.line == row + 1) {
            return None;
        }
        let drawn = self.decorations.drawn(id, cx);
        let (rows, text) = (self.test_rows(id), editor.read(cx).text());
        match self.decoration_lane(drawn.as_ref(), &rows, text, path, doc.language()) {
            Icons::Hidden => None,
            Icons::Column => Some(true),
            Icons::Beside => Some(false),
        }
    }
}

const PEEK: &str = "vscode.peekTestError";

fn choice(act: Act, tests: Vec<String>) -> Box<dyn gpui::Action> {
    Box::new(RunMarked { act, tests })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test(id: &str, state: State) -> Value {
        let state = state_name(state)
            .to_lowercase()
            .replace("not yet run", "unset");
        json!({"id":id,"label":id,"name":id,"rank":0,"group":false,"run":true,"debug":true,
            "coverage":false,"other":false,"state":state,"retired":false,"says":false})
    }

    fn mark(line: usize, column: usize, tests: &[(&str, State)]) -> Mark {
        let tests: Vec<_> = tests.iter().map(|(id, state)| test(id, *state)).collect();
        serde_json::from_value(json!({"line":line,"column":column,"tests":tests})).unwrap()
    }

    fn rows(marks: &[Placed]) -> Vec<(usize, &str)> {
        let marks = marks.iter();
        marks.map(|it| (it.row, &*it.mark.tests[0].id)).collect()
    }

    #[test]
    fn a_line_shows_what_matters_most() {
        let look = |states: &[State]| {
            let tests: Vec<_> = states.iter().map(|state| ("a", *state)).collect();
            mark(0, 0, &tests).look("run", false).names[0]
        };
        assert_eq!(look(&[State::Unset]), "testing-run-icon");
        assert_eq!(look(&[State::Unset; 2]), "testing-run-all-icon");
        assert_eq!(look(&[State::Unset, State::Passed]), "testing-passed-icon");
        assert_eq!(look(&[State::Failed, State::Passed]), "testing-failed-icon");
        assert_eq!(look(&[State::Failed, State::Errored]), "testing-error-icon");
        assert_eq!(look(&[State::Failed, State::Running]), "spinning-loading");
        assert_eq!(
            look(&[State::Queued, State::Skipped]),
            "testing-queued-icon"
        );
        let mut old = mark(0, 0, &[("a", State::Passed), ("b", State::Passed)]);
        old.tests[1].retired = true;
        assert_eq!(old.look("run", false).color, "testing.iconPassed.retired");
        // Alt shows what a click does then.
        assert_eq!(old.look("run", true).names[0], "testing-debug-all-icon");
        assert_eq!(old.look("debug", true).names[0], "testing-run-all-icon");
        assert_eq!(old.words(), "a (Passed), b (Passed)");
    }

    #[test]
    fn alt_debugs_or_runs() {
        let click = |setting| [false, true].map(|alt| Click::new(setting, alt));
        let [run, debug, coverage] = ["run", "debug", "coverage"].map(Click::Run);
        assert_eq!(click("run"), [run, debug]);
        assert_eq!(click("debug"), [debug, run]);
        assert_eq!(click("runWithCoverage"), [coverage, debug]);
        assert_eq!(click("contextMenu"), [Click::Menu; 2]);
        assert_eq!(click("anything"), [run, debug]);
    }

    #[test]
    fn tests_stay_where_the_text_has_moved_them() {
        let text = Rope::from("one\ntwo\nthree\n");
        let new = || {
            let all = [("b", 1), ("c", 2)];
            Vec::from(all.map(|(id, line)| mark(line, 0, &[(id, State::Unset)])))
        };
        let marks = placed(new(), &[], true, &text);
        assert_eq!(rows(&marks), [(1, "b"), (2, "c")]);
        assert!(on(&marks, 0).is_none() && on(&marks, 2).is_some());

        // A line is new, and the extension doesn't know it yet.
        let edits = document::Tracked::new([(0..0, 5)]);
        let text = Rope::from("zero\none\ntwo\nthree\n");
        let moved = followed(&marks, &edits, &text);
        assert_eq!(rows(&moved), [(2, "b"), (3, "c")]);
        assert_eq!(rows(&placed(new(), &moved, false, &text)), rows(&moved));
        assert_eq!(rows(&placed(new(), &moved, true, &text)), rows(&marks));
        // Others go where they say, and never behind the end.
        let other = vec![mark(90, 5, &[("d", State::Unset)])];
        assert_eq!(rows(&placed(other, &moved, false, &text)), [(4, "d")]);
    }

    #[test]
    fn names_are_no_markdown() {
        assert_eq!(literal("adds *two* `1`"), "adds \\*two\\* \\`1\\`");
    }
}
