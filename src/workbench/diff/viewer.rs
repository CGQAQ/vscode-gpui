//! The Accessible Diff Viewer of VS Code: the changes as plain lines with both
//! line numbers, one group after the other. It covers a comparison while it is
//! open, and the cursor of the comparison goes along.
use super::*;
use crate::workbench::locale::phrase;
use gpui::FocusHandle;

mod keys;
#[cfg(feature = "smoke")]
pub(in crate::workbench) mod probe;
mod view;

pub(in crate::workbench) use keys::{NEXT, PREVIOUS, handles};

/// Unchanged lines around a change. Changes with less than twice as many
/// lines between them are one group.
const AROUND: usize = 3;

/// Changes that are shown together, and what they change in each text.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Group {
    changes: Range<usize>,
    old: Range<usize>,
    new: Range<usize>,
}

/// A line of the viewer. All numbers count from zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// Which group this is and where it is.
    Header,
    Same {
        old: usize,
        new: usize,
    },
    Removed {
        change: usize,
        line: usize,
    },
    Added {
        change: usize,
        line: usize,
    },
}

/// The group that is shown.
struct Page {
    model: Arc<Model>,
    groups: Rc<[Group]>,
    ix: usize,
    lines: Vec<Line>,
    /// No less than the characters of the longest line.
    columns: usize,
}

/// It is open while it has a place for the keyboard.
#[derive(Default)]
pub(super) struct Viewer {
    focus: RefCell<Option<FocusHandle>>,
    page: RefCell<Option<Rc<Page>>>,
    /// The chosen line of the group.
    line: Cell<usize>,
    /// The line of the modified text where the cursor is.
    at: Cell<usize>,
    scroll: UniformListScrollHandle,
    x: Cell<Pixels>,
}

fn groups(model: &Model) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (ix, change) in model.changes.iter().enumerate() {
        let (old, new) = change.ranges();
        match groups.last_mut() {
            Some(last) if new.start - last.new.end < 2 * AROUND => {
                last.changes.end = ix + 1;
                last.old.end = old.end;
                last.new.end = new.end;
            }
            _ => groups.push(Group {
                changes: ix..ix + 1,
                old,
                new,
            }),
        }
    }
    groups
}

/// The removed lines of a change come before its added ones.
fn lines(model: &Model, group: &Group) -> Vec<Line> {
    let same = |old: Range<usize>, new: usize| {
        let both = old.zip(new..);
        both.map(|(old, new)| Line::Same { old, new })
    };
    let before = AROUND.min(group.old.start).min(group.new.start);
    let mut last = (group.old.start - before, group.new.start - before);
    let mut lines = vec![Line::Header];
    for change in group.changes.clone() {
        let (old, new) = model.changes[change].ranges();
        lines.extend(same(last.0..old.start, last.1));
        last = (old.end, new.end);
        lines.extend(old.map(|line| Line::Removed { change, line }));
        lines.extend(new.map(|line| Line::Added { change, line }));
    }
    let rest = (model.old.len() - last.0).min(model.new.len() - last.1);
    lines.extend(same(last.0..last.0 + AROUND.min(rest), last.1));
    lines
}

/// What a screen reader says about the changed lines of a side.
fn counted(lines: &Range<usize>) -> String {
    let text = match lines.len() {
        0 => "no lines changed".to_owned(),
        1 => "1 line changed".to_owned(),
        count => format!("{count} lines changed"),
    };
    phrase(&text).into_owned()
}

impl Page {
    /// The first group that is not above a line of the modified text.
    fn at(model: Arc<Model>, line: usize) -> Option<Self> {
        let groups: Rc<[Group]> = groups(&model).into();
        // Removed lines have their place at the line below them.
        let ends = |group: &Group| group.new.end.max(group.new.start + 1);
        let ix = groups.iter().position(|group| line < ends(group));
        Self::new(model, groups, ix.unwrap_or(0))
    }

    fn new(model: Arc<Model>, groups: Rc<[Group]>, ix: usize) -> Option<Self> {
        let lines = lines(&model, groups.get(ix)?);
        let columns = lines.iter().map(|line| match *line {
            Line::Header => 0,
            Line::Same { new, .. } | Line::Added { line: new, .. } => model.new.most_columns(new),
            Line::Removed { line, .. } => model.old.most_columns(line),
        });
        let columns = columns.max().unwrap_or(0);
        Some(Self {
            model,
            groups,
            ix,
            lines,
            columns,
        })
    }

    /// The next group, or the one before. After the last one comes the first.
    fn turned(&self, next: bool) -> Option<Self> {
        let count = self.groups.len();
        let ix = (self.ix + if next { 1 } else { count - 1 }) % count;
        (ix != self.ix)
            .then(|| Self::new(self.model.clone(), self.groups.clone(), ix))
            .flatten()
    }

    fn group(&self) -> &Group {
        &self.groups[self.ix]
    }

    /// The change that commands are about while a line is chosen.
    fn change(&self, line: Line) -> usize {
        let changes = self.group().changes.clone();
        match line {
            Line::Removed { change, .. } | Line::Added { change, .. } => change,
            Line::Header => changes.start,
            Line::Same { new, .. } => {
                let last = changes.end - 1;
                let ends = |ix: &usize| self.model.changes[*ix].ranges().1.end;
                changes.clone().find(|ix| ends(ix) > new).unwrap_or(last)
            }
        }
    }

    /// Where the cursor of the modified text is for a line.
    fn spot(&self, line: Line) -> usize {
        match line {
            Line::Same { new, .. } | Line::Added { line: new, .. } => new,
            _ => self.model.changes[self.change(line)].ranges().1.start,
        }
    }

    /// The row of the comparison with this line.
    fn row(&self, line: Line, layout: Layout) -> usize {
        let change = &self.model.changes[self.change(line)];
        let start = change.start(layout);
        let old = change.ranges().0;
        match line {
            Line::Header => start,
            Line::Same { new, .. } | Line::Added { line: new, .. } => {
                self.model.modified_row(new, layout).unwrap_or(start)
            }
            Line::Removed { line, .. } => start + line - old.start,
        }
    }

    /// The numbers of a line in both texts.
    fn numbers(line: Line) -> [Option<usize>; 2] {
        match line {
            Line::Header => [None, None],
            Line::Same { old, new } => [Some(old), Some(new)],
            Line::Removed { line, .. } => [Some(line), None],
            Line::Added { line, .. } => [None, Some(line)],
        }
    }

    fn text(&self, line: Line) -> String {
        let model = &self.model;
        match line {
            Line::Header => {
                let Group { old, new, .. } = self.group();
                let place = |lines: &Range<usize>| format!("{},{}", lines.start + 1, lines.len());
                let (ix, count) = (self.ix + 1, self.groups.len());
                format!("{ix}/{count}: @@ -{} +{} @@", place(old), place(new))
            }
            Line::Same { new, .. } => model.new.display(new, false),
            Line::Removed { line, .. } => model.old.display(line, true),
            Line::Added { line, .. } => model.new.display(line, true),
        }
    }

    /// What a screen reader says about a line.
    fn words(&self, line: Line) -> String {
        if line == Line::Header {
            let Group { old, new, .. } = self.group();
            return phrase(&format!(
                "Difference {} of {}: original line {}, {}, modified line {}, {}",
                self.ix + 1,
                self.groups.len(),
                old.start + 1,
                counted(old),
                new.start + 1,
                counted(new),
            ))
            .into_owned();
        }
        let text = match self.text(line) {
            text if text.is_empty() => phrase("blank").into_owned(),
            text => text,
        };
        let words = match line {
            Line::Header => unreachable!(),
            Line::Same { old, new } if old == new => format!("{text} unchanged line {}", new + 1),
            Line::Same { old, new } => {
                format!("{text} original line {} modified line {}", old + 1, new + 1)
            }
            Line::Added { line, .. } => format!("+ {text} modified line {}", line + 1),
            Line::Removed { line, .. } => format!("- {text} original line {}", line + 1),
        };
        phrase(&words).into_owned()
    }
}

impl Viewer {
    pub fn focus(&self) -> Option<FocusHandle> {
        self.focus.borrow().clone()
    }

    pub fn is_open(&self) -> bool {
        self.focus.borrow().is_some()
    }

    fn close(&self) {
        self.focus.take();
        self.page.take();
    }

    fn choose(&self, line: usize) {
        self.line.set(line);
        self.scroll.scroll_to_item(line, ScrollStrategy::Nearest);
    }

    /// Goes on in a comparison that takes the place of this one.
    pub fn next(&self) -> Self {
        Self {
            focus: self.focus.clone(),
            line: self.line.clone(),
            at: self.at.clone(),
            x: self.x.clone(),
            ..Self::default()
        }
    }
}

impl State {
    /// Begin at a line of the modified text. Without changes there is nothing
    /// to show.
    fn open_viewer(&self, at: usize, focus: FocusHandle) -> bool {
        self.leave_move();
        let Some(page) = Page::at(self.model(), at) else {
            return false;
        };
        let viewer = &self.viewer;
        viewer.focus.replace(Some(focus));
        viewer.page.replace(Some(Rc::new(page)));
        viewer.at.set(at);
        viewer.x.set(px(0.));
        viewer.choose(0);
        true
    }

    /// What the open viewer shows. If the texts have changed, it stays where
    /// the cursor is.
    fn page(&self) -> Option<Rc<Page>> {
        let viewer = &self.viewer;
        if !viewer.is_open() {
            return None;
        }
        let model = self.model();
        let shown = viewer.page.borrow().clone();
        if let Some(page) = shown.filter(|page| Arc::ptr_eq(&page.model, &model)) {
            return Some(page);
        }
        let at = viewer.at.get();
        let page = Page::at(model, at).map(Rc::new);
        viewer.page.replace(page.clone());
        let page = page?;
        let lines = page.lines.iter().enumerate().skip(1);
        let line = lines
            .filter(|_| viewer.line.get() > 0)
            .find(|(_, line)| page.spot(**line) >= at)
            .map_or(0, |(ix, _)| ix);
        viewer.choose(line);
        Some(page)
    }

    fn turn_page(&self, next: bool) {
        if let Some(page) = self.page().and_then(|page| page.turned(next)) {
            self.viewer.page.replace(Some(Rc::new(page)));
            self.viewer.x.set(px(0.));
            self.viewer.choose(0);
        }
    }

    /// The chosen line with its group.
    fn read(&self) -> Option<(Rc<Page>, Line)> {
        let page = self.page()?;
        let line = *page.lines.get(self.viewer.line.get())?;
        Some((page, line))
    }

    /// The place of the chosen line in the viewer, and how many there are.
    pub(super) fn viewer_place(&self) -> Option<(usize, usize)> {
        let page = self.page()?;
        Some((self.viewer.line.get(), page.lines.len()))
    }
}

impl DiffEditor {
    /// Goes on with the viewer of the comparison that was here before.
    pub(in crate::workbench) fn keep_viewer(&mut self, last: &Self) {
        if let Some(state) = Rc::get_mut(&mut self.state) {
            state.viewer = last.state.viewer.next();
        }
        if last.is_live() {
            // The keyboard stays in its side, too.
            self.state.side.set(last.state.side.get());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(count: usize) -> Vec<String> {
        (1..=count).map(|line| format!("line {line}\n")).collect()
    }

    fn model(old: &[String], new: &[String]) -> Arc<Model> {
        Arc::new(Model::new(old.concat(), new.concat()))
    }

    /// Lines 2, 10 and 30 change. Between the first two are seven others.
    fn sample() -> Arc<Model> {
        let old = numbered(40);
        let mut new = old.clone();
        new[29] = String::new();
        new[9] = "ten\nand more\n".into();
        new[1] = "two\n".into();
        model(&old, &new)
    }

    fn page(model: &Arc<Model>, ix: usize) -> Page {
        Page::new(model.clone(), groups(model).into(), ix).unwrap()
    }

    #[test]
    fn near_changes_are_one_group() {
        let old = numbered(20);
        for (gap, count) in [(5, 1), (6, 2)] {
            let mut new = old.clone();
            new[3] = "x\n".into();
            new[4 + gap] = "y\n".into();
            let model = model(&old, &new);
            assert_eq!(model.changes.len(), 2);
            assert_eq!(groups(&model).len(), count, "{gap} lines between");
        }
        assert_eq!(groups(&sample()).len(), 3);
        assert_eq!(groups(&model(&old, &old)), []);
    }

    #[test]
    fn a_group_has_three_lines_around_it_or_less_at_the_ends() {
        let model = sample();
        let first = page(&model, 0);
        assert_eq!(
            first.lines[..5],
            [
                Line::Header,
                Line::Same { old: 0, new: 0 },
                Line::Removed { change: 0, line: 1 },
                Line::Added { change: 0, line: 1 },
                Line::Same { old: 2, new: 2 },
            ]
        );
        assert_eq!(first.lines.len(), 7);
        // Only the original has the removed line.
        let last = page(&model, 2);
        assert_eq!(last.lines.len(), 1 + 3 + 1 + 3);
        assert_eq!(last.lines[3], Line::Same { old: 28, new: 29 });
        assert_eq!(
            last.lines[4],
            Line::Removed {
                change: 2,
                line: 29
            }
        );
        assert_eq!(last.lines[5], Line::Same { old: 30, new: 30 });
        // A new file has nothing else.
        let new = self::model(&[], &numbered(2));
        assert_eq!(page(&new, 0).lines.len(), 3);
    }

    #[test]
    fn a_header_looks_like_one_of_git() {
        let model = sample();
        let second = page(&model, 1);
        assert_eq!(second.text(Line::Header), "2/3: @@ -10,1 +10,2 @@");
        assert_eq!(
            second.words(Line::Header),
            "Difference 2 of 3: original line 10, 1 line changed, \
             modified line 10, 2 lines changed"
        );
        let last = page(&model, 2);
        assert_eq!(last.text(Line::Header), "3/3: @@ -30,1 +31,0 @@");
        assert!(
            last.words(Line::Header)
                .ends_with("modified line 31, no lines changed")
        );
    }

    #[test]
    fn a_line_is_read_with_its_numbers() {
        let old = ["a\n", "\n", "b\n", "c"].map(str::to_owned);
        let new = ["a\n", "\n", "\n", "\tb\n", "c"].map(str::to_owned);
        let model = model(&old, &new);
        let page = page(&model, 0);
        let words = page.lines[1..].iter().map(|line| page.words(*line));
        let words: Vec<_> = words.collect();
        assert_eq!(words[0], "a unchanged line 1");
        assert!(
            words.contains(&"- b original line 3".to_owned()),
            "{words:?}"
        );
        assert!(words.contains(&"+     b modified line 4".to_owned()));
        assert!(words.contains(&"+ blank modified line 3".to_owned()));
        assert_eq!(words.last().unwrap(), "c original line 4 modified line 5");
    }

    #[test]
    fn the_first_page_is_at_the_cursor() {
        let model = sample();
        let at = |line| Page::at(model.clone(), line).unwrap().ix;
        assert_eq!([0, 1, 2, 10, 11].map(at), [0, 0, 1, 1, 2]);
        // Line 31 is the one below the removed line.
        assert_eq!([30, 31, 39].map(at), [2, 0, 0]);
        assert!(Page::at(self::model(&[], &[]), 0).is_none());
    }

    #[test]
    fn pages_go_around() {
        let model = sample();
        let mut page = page(&model, 0);
        for ix in [1, 2, 0] {
            page = page.turned(true).unwrap();
            assert_eq!(page.ix, ix);
        }
        assert_eq!(page.turned(false).unwrap().ix, 2);
        let old = numbered(2);
        let one = self::model(&old, &old[..1]);
        assert!(self::page(&one, 0).turned(true).is_none());
    }

    #[test]
    fn a_line_has_its_row_in_both_layouts() {
        let model = sample();
        for ix in 0..3 {
            let page = page(&model, ix);
            for layout in [Layout::Split, Layout::Unified] {
                for line in &page.lines[1..] {
                    let row = model.row(page.row(*line, layout), layout);
                    let [old, new] = Page::numbers(*line);
                    assert!(old.is_none() || row.old == old, "{line:?} {layout:?}");
                    assert!(new.is_none() || row.new == new, "{line:?} {layout:?}");
                }
            }
        }
    }

    #[test]
    fn commands_are_about_the_change_at_the_line() {
        let old = numbered(12);
        let mut new = old.clone();
        new[2] = "x\n".into();
        new[7] = "y\n".into();
        let model = model(&old, &new);
        let page = page(&model, 0);
        let change = |new| page.change(Line::Same { old: new, new });
        assert_eq!([0, 1, 4, 6, 8, 10].map(change), [0, 0, 1, 1, 1, 1]);
        assert_eq!(page.change(Line::Header), 0);
        let removed = Line::Removed { change: 1, line: 7 };
        assert_eq!((page.change(removed), page.spot(removed)), (1, 7));
    }
}
