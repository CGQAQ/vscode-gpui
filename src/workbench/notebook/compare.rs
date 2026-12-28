//! Two versions of a notebook, cell by cell. The host reads both and finds the
//! cells that belong together. The changes in their texts are found here, as in
//! other files.
use super::*;
use crate::host::notebook::{
    Compared, ComparedCell, ComparedItem, ComparedKind as Kind, Difference, Preview,
};
use diff::{DiffEditor, Prepared, Rules};
use gpui::{ListAlignment, ListOffset, ListState, px};
use gpui_kit::component::input::Rope;
use preview::{Budget, Drawing, Part};
use rows::Row;
use std::{
    cell::{Cell as Flag, RefCell},
    ops::Range,
};

mod commands;
mod overview;
#[cfg(feature = "smoke")]
mod probe;
mod rows;
mod view;
pub(in crate::workbench) use commands::handles;

/// Without it, only the text of notebooks is compared.
const ENABLED: &str = "notebook.diff.enablePreview";

/// What the host keeps for a comparison as long as someone sees it.
struct Asked {
    version: u64,
    sender: host::Sender,
}

impl Drop for Asked {
    fn drop(&mut self) {
        let event = json!({"type":"notebook","op":"forget","version":self.version});
        let _ = self.sender.send(event);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Section {
    Input,
    Metadata,
    Outputs,
}

/// What the user opened, folded and switched. The rest follows the changes.
#[derive(Clone, Copy, Default)]
struct Look {
    open: [Option<bool>; 3],
    as_text: Option<bool>,
}

/// Two texts of a cell that are compared, and whether they differ.
struct Texts {
    diff: DiffEditor,
    code: [Rope; 2],
    changed: bool,
}

/// Cells that belong together, or one that only one side has.
struct Pair {
    kind: Kind,
    /// Where it is in the modified notebook, or else in the original.
    place: (Option<usize>, Option<usize>),
    language: String,
    input: Texts,
    metadata: Texts,
    /// The outputs as text. Some cells have no place for outputs.
    details: Option<Texts>,
    outputs: [Vec<Part>; 2],
    difference: Difference,
    /// Whether the outputs differ in a way that nobody sees.
    looks_same: bool,
    look: Look,
}

/// What the host answered.
struct Shown {
    round: u64,
    metadata: Texts,
    metadata_open: Option<bool>,
    pairs: Vec<Pair>,
}

/// The cells in a comparison of two notebooks.
#[derive(Default)]
pub(in crate::workbench) struct Cells {
    /// The type of the notebooks, as extensions name it.
    pub view_type: String,
    asked: Option<Asked>,
    /// Nothing until the host has read both sides.
    shown: Option<Shown>,
    /// Finds the changes in the texts.
    working: Option<Task<()>>,
    /// What counts as a change, by the language of a cell.
    rules: BTreeMap<String, Rules>,
    list: List,
    opened: BTreeSet<usize>,
    current: Option<Row>,
    inline: bool,
    /// The actions of Git for the text, while nobody sees it.
    partial: Option<source_control::PartialReview>,
}

struct List {
    state: ListState,
    rows: RefCell<Vec<Row>>,
    /// Whether the height of every row is known, not only of those on the screen.
    whole: Flag<bool>,
}

impl Default for List {
    fn default() -> Self {
        Self {
            state: ListState::new(0, ListAlignment::Top, px(300.)),
            rows: RefCell::default(),
            whole: Flag::default(),
        }
    }
}

/// Texts whose changes are found.
type Ready = (Prepared, [Rope; 2]);

/// The texts of a pair, and its pictures.
struct Draft {
    texts: [Option<Ready>; 3],
    drawings: [Vec<(usize, Drawing)>; 2],
}

/// The file or name of a side. The cells of notebooks have addresses too.
fn path_of(address: &str) -> Option<PathBuf> {
    let url = crate::address::parts(address)?;
    if url.fragment().is_some() || url.scheme().starts_with("vscode-notebook-cell") {
        return None;
    }
    diff::commands::place(address).or_else(|| Some(url.path().into()))
}

/// An output that is only text comes without a list of outputs.
fn previews(cell: &mut ComparedCell) -> Vec<Preview> {
    let mut items = std::mem::take(&mut cell.previews);
    if items.is_empty() && !cell.output.is_empty() {
        items.push(Preview {
            text: std::mem::take(&mut cell.output),
            ..Default::default()
        });
    }
    items
}

fn pair(before: &str, after: &str, rules: Rules) -> Ready {
    let code = [before, after].map(diff::cell::code);
    (
        Prepared::with(before.to_owned(), after.to_owned(), rules),
        code,
    )
}

impl ComparedItem {
    fn language(&self) -> &str {
        let cell = self.modified.as_ref().or(self.original.as_ref());
        cell.map_or("", |cell| &cell.language)
    }

    /// One of the texts on both sides, unless its cells have none.
    fn pair(&self, rules: Rules, read: fn(&ComparedCell) -> Option<&str>) -> Option<Ready> {
        let after = self.modified.as_ref();
        let before = match self.kind {
            Kind::Unchanged => after,
            _ => self.original.as_ref(),
        };
        let texts = [before, after].map(|cell| cell.and_then(read));
        let has_text = texts.iter().any(Option::is_some);
        let [before, after] = texts.map(Option::unwrap_or_default);
        has_text.then(|| pair(before, after, rules))
    }
}

impl Compared {
    fn draft(&self, rules: &BTreeMap<String, Rules>) -> (Ready, Vec<Draft>) {
        let budget = Budget::default();
        let of = |language: &str| rules.get(language).copied().unwrap_or(Rules::EXACT);
        let drafts = self.items.iter().map(|item| {
            let rules = of(item.language());
            Draft {
                texts: [
                    item.pair(rules, |cell| Some(&cell.text)),
                    item.pair(rules, |cell| Some(&cell.metadata)),
                    item.pair(rules, |cell| cell.details.as_deref()),
                ],
                drawings: [&item.original, &item.modified].map(|cell| {
                    let items = cell.as_ref().map_or(&[][..], |cell| &cell.previews);
                    preview::drawings(items, &budget)
                }),
            }
        });
        let [before, after] = &self.metadata;
        (pair(before, after, of("")), drafts.collect())
    }
}

fn texts((prepared, code): Ready, changed: bool) -> Texts {
    Texts {
        diff: DiffEditor::new(String::new(), String::new(), String::new(), prepared),
        code,
        changed,
    }
}

impl Pair {
    fn new(mut item: ComparedItem, draft: Draft) -> Self {
        let language = item.language().to_owned();
        let (before, after) = (item.original.as_ref(), item.modified.as_ref());
        let is_other = |read: fn(&ComparedCell) -> &str| match (before, after) {
            (Some(before), Some(after)) => read(before) != read(after),
            _ => false,
        };
        let is_alone = matches!(item.kind, Kind::Insert | Kind::Delete);
        let changed = [
            is_alone || is_other(|cell| &cell.text),
            is_other(|cell| &cell.metadata),
            item.outputs != Difference::Same,
        ];
        let place = (after.map(|cell| cell.index), before.map(|cell| cell.index));
        let [input, metadata, details] = draft.texts;
        let empty = || pair("", "", Rules::EXACT);
        let [first, second] = draft.drawings;
        let parts = |cell: &mut Option<ComparedCell>, drawings| {
            let mut items = cell.as_mut().map(previews).unwrap_or_default();
            preview::parts(&mut items, drawings)
        };
        let outputs = [
            parts(&mut item.original, first),
            parts(&mut item.modified, second),
        ];
        let [before, after] = &outputs;
        let looks_same = item.outputs == Difference::Metadata
            || (item.outputs == Difference::Other
                && before.len() == after.len()
                && before.iter().zip(after).all(|(a, b)| a.looks_like(b)));
        Self {
            kind: item.kind,
            place,
            language,
            input: texts(input.unwrap_or_else(empty), changed[0]),
            metadata: texts(metadata.unwrap_or_else(empty), changed[1]),
            details: details.map(|details| texts(details, changed[2])),
            outputs,
            difference: item.outputs,
            looks_same,
            look: Look::default(),
        }
    }

    fn texts(&self, section: Section) -> Option<&Texts> {
        match section {
            Section::Input => Some(&self.input),
            Section::Metadata => Some(&self.metadata),
            Section::Outputs => self.details.as_ref(),
        }
    }

    fn is_open(&self, section: Section) -> bool {
        let changed = self.texts(section).is_some_and(|texts| texts.changed);
        self.look.open[section as usize].unwrap_or(changed)
    }

    /// Whether the outputs are shown as text. They are if there would be no
    /// difference to see otherwise.
    fn outputs_as_text(&self) -> bool {
        self.look.as_text.unwrap_or(self.looks_same)
    }
}

impl Shown {
    fn is_changed(&self, row: &Row) -> bool {
        match row {
            Row::Metadata => self.metadata.changed,
            Row::Hidden(_) => false,
            Row::Cell(index) => self.pairs[*index].kind != Kind::Unchanged,
        }
    }

    fn kinds(&self) -> Vec<Kind> {
        self.pairs.iter().map(|pair| pair.kind).collect()
    }

    fn all_texts(&self) -> impl Iterator<Item = (&str, &DiffEditor)> {
        let cells = self.pairs.iter().flat_map(|pair| {
            let texts = [
                Some(&pair.input),
                Some(&pair.metadata),
                pair.details.as_ref(),
            ];
            let texts = texts.into_iter().flatten();
            texts.map(|texts| (pair.language.as_str(), &texts.diff))
        });
        [("", &self.metadata.diff)].into_iter().chain(cells)
    }

    /// Keep what the user did to the cells that were shown before.
    fn follow(&mut self, old: &Self) {
        self.metadata_open = old.metadata_open;
        for pair in &mut self.pairs {
            let same = |last: &&Pair| last.place == pair.place && last.kind == pair.kind;
            if let Some(last) = old.pairs.iter().find(same) {
                pair.look = last.look;
            }
        }
    }
}

impl Cells {
    /// Take over what is on the screen until the host has read the new texts.
    fn renewed(self) -> Self {
        Self {
            asked: None,
            working: None,
            partial: None,
            ..self
        }
    }

    /// Bring the rows in line with the cells and the settings. A ruler needs
    /// the height of all.
    fn sync_rows(&self, metadata: bool, ruler: bool) {
        let Some(shown) = &self.shown else { return };
        let next = rows::rows(&shown.kinds(), metadata, &self.opened);
        let mut rows = self.list.rows.borrow_mut();
        let (range, count) = rows::difference(&rows, &next);
        if !range.is_empty() || count > 0 {
            self.list.state.splice(range, count);
            self.list.whole.set(false);
            *rows = next;
        }
        if ruler && !self.list.whole.replace(true) {
            let _ = self.list.state.clone().measure_all();
        }
    }

    /// Whether there are cells that did not change, and whether some are hidden.
    fn unchanged(&self) -> (bool, bool) {
        let runs = (self.shown.as_ref()).map_or(vec![], |shown| rows::runs(&shown.kinds()));
        let is_hidden = |run: &Range<usize>| !self.opened.contains(&run.start);
        (!runs.is_empty(), runs.iter().any(is_hidden))
    }

    /// Show or hide all cells that did not change.
    fn show_unchanged(&mut self, show: bool) {
        self.opened.clear();
        if let Some(shown) = self.shown.as_ref().filter(|_| show) {
            let runs = rows::runs(&shown.kinds()).into_iter();
            self.opened.extend(runs.map(|run| run.start));
        }
    }

    fn take(&mut self, mut next: Shown) {
        let shows_all = self.unchanged() == (true, false);
        let first = match self.shown.take() {
            Some(old) => {
                next.follow(&old);
                let opened = self.opened.iter().filter_map(|index| old.pairs.get(*index));
                let places: Vec<_> = opened.map(|pair| pair.place.0).collect();
                let starts = rows::runs(&next.kinds()).into_iter().map(|run| run.start);
                self.opened = starts
                    .filter(|start| places.contains(&next.pairs[*start].place.0))
                    .collect();
                false
            }
            None => true,
        };
        let is_gone = |row: &Row| matches!(row, Row::Cell(index) if *index >= next.pairs.len());
        if self.current.as_ref().is_some_and(is_gone) {
            self.current = None;
        }
        self.shown = Some(next);
        if shows_all {
            self.show_unchanged(true);
        }
        self.list.state.remeasure();
        if first {
            self.sync_rows(true, false);
            self.go(true);
        }
    }

    /// Go to the next or previous change.
    fn go(&mut self, next: bool) {
        let Some(shown) = &self.shown else { return };
        let rows = self.list.rows.borrow();
        let changed: Vec<_> = rows.iter().map(|row| shown.is_changed(row)).collect();
        let from = (self.current.as_ref()).and_then(|at| rows::find(&rows, at));
        if let Some(index) = rows::step(&changed, from, next) {
            self.current = Some(rows[index].clone());
            self.list.state.scroll_to(ListOffset {
                item_ix: index,
                offset_in_item: px(0.),
            });
        }
    }

    /// Which change the current one is, and how many there are.
    fn count(&self) -> (Option<usize>, usize) {
        let Some(shown) = &self.shown else {
            return (None, 0);
        };
        let rows = self.list.rows.borrow();
        let mut changes = rows.iter().filter(|row| shown.is_changed(row));
        let count = changes.clone().count();
        (
            changes.position(|row| Some(row) == self.current.as_ref()),
            count,
        )
    }
}

#[cfg(feature = "smoke")]
impl DiffEditor {
    /// Whether the cells of both notebooks are on the page.
    pub(in crate::workbench) fn has_cells(&self) -> bool {
        self.cells
            .as_ref()
            .is_some_and(|cells| cells.shown.is_some())
    }
}

impl Workbench {
    /// What kind of notebook a file with this name is.
    pub(in crate::workbench) fn notebook_type(&self, path: &Path) -> Option<String> {
        let is_jupyter = path
            .extension()
            .is_some_and(|end| end.eq_ignore_ascii_case("ipynb"));
        if is_jupyter && self.builtin_languages().notebooks {
            return Some("jupyter-notebook".into());
        }
        media::associated(&self.notebook_files, path)
    }

    /// The type of the notebooks if a comparison can show cells.
    pub(in crate::workbench) fn compared_type(&self, diff: &DiffEditor) -> Option<String> {
        let reads = self.is_trusted()
            && !self.disable_extensions
            && !diff.original.starts_with(super::super::review::COPIED)
            && diff.merge_labels.is_none()
            && diff.conflict.is_none();
        let path = path_of(&diff.modified).filter(|_| reads)?;
        self.notebook_type(&path)
    }

    /// Whether comparisons of notebooks open with cells. A screen reader reads
    /// the text better.
    pub(in crate::workbench) fn prefers_cells(&self, path: Option<&Path>) -> bool {
        self.settings.at(path, ENABLED, "") != false
            && !self.reader_optimized()
            && !path.is_some_and(|path| self.compares_as_text(path))
    }

    fn cells_mut(&mut self, version: u64) -> Option<&mut Cells> {
        self.tabs.iter_mut().find_map(|tab| match tab {
            Tab::Diff(diff, _) if diff.version == version => diff.cells.as_deref_mut(),
            _ => None,
        })
    }

    /// Show the cells in a comparison that was just put in its tab, if its
    /// files are notebooks. `last` was in the tab before.
    pub(in crate::workbench) fn compare_cells(
        &mut self,
        ix: usize,
        last: Option<DiffEditor>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let as_text = last.as_ref().is_some_and(|last| last.as_text);
        let Some(Tab::Diff(diff, _)) = self.tabs.get(ix) else {
            return;
        };
        let path = path_of(&diff.modified);
        let view_type = self.compared_type(diff);
        let view_type = view_type.filter(|_| self.prefers_cells(path.as_deref()));
        let version = diff.version;
        let Some(Tab::Diff(diff, _)) = self.tabs.get_mut(ix) else {
            return;
        };
        diff.as_text = as_text && view_type.is_some();
        let Some(view_type) = view_type.filter(|_| !as_text) else {
            return;
        };
        let mut cells = last
            .and_then(|last| last.cells)
            .map_or_else(Cells::default, |cells| cells.renewed());
        cells.view_type = view_type;
        cells.partial = diff.partial.take();
        diff.show_cells(cells);
        if self.host.is_some() {
            self.ask_for_cells(version);
        } else if !self.start_host(w, cx) {
            self.compare_as_text(version, true);
        }
    }

    /// A comparison with other texts took the place of this one.
    pub(in crate::workbench) fn keep_cells(&mut self, version: u64, last: DiffEditor) {
        let diff = self.tabs.iter_mut().find_map(|tab| match tab {
            Tab::Diff(diff, _) if diff.version == version => Some(diff),
            _ => None,
        });
        let Some(diff) = diff else { return };
        diff.as_text = last.as_text;
        if let Some(cells) = last.cells {
            diff.show_cells(cells.renewed());
            self.ask_for_cells(version);
        }
    }

    fn ask_for_cells(&mut self, version: u64) {
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let event = json!({"type":"notebook", "op":"compare", "version":version,
            "path":path_of(&diff.modified), "original":diff.original, "modified":diff.modified,
            "texts":diff.both_texts()});
        if let Some(cells) = self.cells_mut(version) {
            let _ = sender.send(event);
            cells.asked = Some(Asked { version, sender });
        }
    }

    /// A new extension host reads the notebooks that are compared.
    pub(in crate::workbench) fn ask_for_all_cells(&mut self) {
        let versions = self.tabs.iter().filter_map(|tab| match tab {
            Tab::Diff(diff, _) if diff.cells.is_some() => Some(diff.version),
            _ => None,
        });
        for version in versions.collect::<Vec<_>>() {
            self.ask_for_cells(version);
        }
    }

    /// Switch between the cells and the text of the files.
    pub(in crate::workbench) fn compare_as_text(&mut self, version: u64, as_text: bool) {
        let view_type = (self.comparison(version)).and_then(|diff| self.compared_type(diff));
        let diff = self.tabs.iter_mut().find_map(|tab| match tab {
            Tab::Diff(diff, _) if diff.version == version => Some(diff),
            _ => None,
        });
        let Some(diff) = diff else { return };
        diff.as_text = as_text;
        if as_text {
            diff.partial = diff.cells.take().and_then(|cells| cells.partial);
        } else if let Some(view_type) = view_type {
            let partial = diff.partial.take();
            diff.show_cells(Cells {
                view_type,
                partial,
                ..Default::default()
            });
            self.ask_for_cells(version);
        }
        self.sync_tabs();
    }

    fn rules_of(&self, path: Option<&Path>, language: &str) -> Rules {
        diff::options::Options::new(&self.settings, path, language, false).rules
    }

    /// The host has read both sides of a comparison.
    pub(in crate::workbench) fn notebook_compared(
        &mut self,
        mut compared: Compared,
        cx: &mut Context<Self>,
    ) {
        let version = compared.version;
        let Some(diff) = self.comparison(version).filter(|diff| diff.cells.is_some()) else {
            return;
        };
        if let Some(error) = compared.error.take() {
            let text = format!("{} is compared as text. {error}", diff.title);
            self.compare_as_text(version, true);
            return self.message("warn", text, cx);
        }
        let path = path_of(&diff.modified);
        let languages = compared.items.iter().map(ComparedItem::language);
        let rules: BTreeMap<_, _> = (languages.chain([""]))
            .map(|language| {
                (
                    language.to_owned(),
                    self.rules_of(path.as_deref(), language),
                )
            })
            .collect();
        let work = cx.background_spawn({
            let rules = rules.clone();
            async move {
                let (metadata, drafts) = compared.draft(&rules);
                (compared, metadata, drafts)
            }
        });
        let task = cx.spawn(async move |this, cx| {
            let (compared, metadata, drafts) = work.await;
            let _ = this.update(cx, |app, cx| {
                let Some(cells) = app.cells_mut(version) else {
                    return;
                };
                let [before, after] = &compared.metadata;
                let changed = before != after;
                cells.rules = rules;
                cells.view_type = compared.view_type;
                cells.take(Shown {
                    round: compared.round,
                    metadata: texts(metadata, changed),
                    metadata_open: None,
                    pairs: compared
                        .items
                        .into_iter()
                        .zip(drafts)
                        .map(|(item, draft)| Pair::new(item, draft))
                        .collect(),
                });
                app.sync_tabs();
                cx.notify();
            });
        });
        if let Some(cells) = self.cells_mut(version) {
            cells.working = Some(task);
        }
    }

    /// Compare the texts again if a setting changed what counts as a change.
    fn follow_rules(&self, diff: &DiffEditor, cells: &Cells, cx: &mut Context<Self>) {
        let path = path_of(&diff.modified);
        let same = |(language, rules): (&String, &Rules)| {
            self.rules_of(path.as_deref(), language) == *rules
        };
        if cells.shown.is_none() || cells.rules.iter().all(same) {
            return;
        }
        let version = diff.version;
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |app, cx| app.compare_texts_again(version, cx));
        })
        .detach();
    }

    fn compare_texts_again(&mut self, version: u64, cx: &mut Context<Self>) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let path = path_of(&diff.modified);
        let Some(cells) = &diff.cells else { return };
        let languages = cells.rules.keys();
        let rules: BTreeMap<_, _> = languages
            .map(|language| (language.clone(), self.rules_of(path.as_deref(), language)))
            .collect();
        let (Some(shown), false) = (&cells.shown, rules == cells.rules) else {
            return;
        };
        let texts = shown.all_texts();
        let work: Vec<_> = texts
            .map(|(language, diff)| diff.again(rules[language]))
            .collect();
        let round = shown.round;
        let work =
            cx.background_spawn(async move { work.into_iter().map(|go| go()).collect::<Vec<_>>() });
        cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |app, cx| {
                let shown = app
                    .cells_mut(version)
                    .and_then(|cells| cells.shown.as_ref());
                if let Some(shown) = shown.filter(|shown| shown.round == round) {
                    for ((_, diff), prepared) in shown.all_texts().zip(done) {
                        diff.take(prepared);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        if let Some(cells) = self.cells_mut(version) {
            cells.rules = rules;
        }
    }
}
