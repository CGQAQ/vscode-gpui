//! The menus of a notebook: those of its cells, its outputs and its toolbar.
//! `menus/table.txt` has the entries as VS Code registers them. The app adds a
//! few that VS Code only has in the command palette.
use super::*;
use crate::workbench::{
    locale::{NativeMenu, translated},
    menus::{
        items::{Fact, Items, flag},
        rows::{self, Tool},
    },
    view::{icon, tool_button},
};
use gpui::{Div, Pixels, Point, Stateful};
use options::Options;
use std::{borrow::Cow, collections::HashMap};

const CELL: &str = "NotebookCellTitle";
const RUNS: &str = "NotebookCellExecute";
const OUTPUT: &str = "NotebookOutputToolbar";
const TOOLBAR: &str = "NotebookToolbar";
/// The title of the menu of a cell in the one of its text.
const IN_TEXT: &str = "Notebook Cell";
/// The groups whose entries are buttons on the cell.
const BUTTONS: [&str; 2] = ["inline/cell", "inline/output"];

const ABOVE: &str = "notebook.cell.executeCellsAbove";
const BELOW: &str = "notebook.cell.executeCellAndBelow";
const SPLIT: &str = "notebook.cell.split";
const CLEAR: &str = "notebook.cell.clearOutputs";
const SELECT_ALL: &str = "selectAllCells";

/// The name of a picture for themes, and the usual one.
fn art(command: &str) -> (&'static str, char) {
    match command {
        ABOVE => ("notebook-execute-above", '\u{ebbd}'),
        BELOW => ("notebook-execute-below", '\u{ebbe}'),
        outline::RUN => ("notebook-execute", '\u{eb2c}'),
        "notebook.cell.edit" => ("notebook-edit", '\u{ea73}'),
        "notebook.cell.quitEdit" => ("notebook-stop-edit", '\u{eab2}'),
        SPLIT => ("notebook-split-cell", '\u{eb57}'),
        _ => ("notebook-clear", '\u{eabf}'),
    }
}

/// The command for a button of the toolbar in the table.
pub(super) fn listed(command: &'static str) -> &'static str {
    match command {
        "addCode" => "notebook.cell.insertCodeCellBelow",
        "addMarkdown" => "notebook.cell.insertMarkdownCellBelow",
        command => command,
    }
}

impl Notebook {
    /// Whether something can run a cell, or could after an installation.
    pub(super) fn can_run(&self) -> bool {
        self.has_kernels() || self.kernel.missing
    }

    pub(super) fn has_kernels(&self) -> bool {
        self.kernel.kernels + self.kernel.sources > 0
    }

    fn kernel_facts(&self) -> Vec<Fact> {
        let number = |count: usize| Cow::from(count.to_string());
        vec![
            ("notebookEditorFocused", flag(true)),
            ("notebookKernelCount", number(self.kernel.kernels)),
            ("notebookKernelSourceCount", number(self.kernel.sources)),
            ("notebookMissingKernelExtension", flag(self.kernel.missing)),
        ]
    }

    /// What the menus of a cell ask for.
    fn cell_facts(&self, cell: &Cell, options: &Options) -> Vec<Fact> {
        let editable = flag(!self.is_interactive());
        let kind = if cell.markup { "markup" } else { "code" };
        let lines = match cell.look.lines {
            Some(true) => "on",
            Some(false) => "off",
            None => "inherit",
        };
        let edits = cell.markup && cell.look.editing;
        let mut facts = self.kernel_facts();
        facts.extend([
            ("notebookEditable", editable.clone()),
            ("notebookCellEditable", editable),
            ("notebookCellType", kind.into()),
            ("notebookCellLineNumbers", lines.into()),
            ("notebookCellMarkdownEditMode", flag(edits)),
            ("notebookCellInputIsCollapsed", flag(cell.look.input)),
            ("notebookCellHasOutputs", flag(cell.has_output())),
            (
                "notebookUseConsolidatedOutputButton",
                flag(options.output_button),
            ),
        ]);
        facts
    }

    /// Commands that would do nothing for the cell now. `heads` tells whether
    /// a section starts with it.
    fn waiting(&self, cell: &Cell, heads: bool) -> Vec<&'static str> {
        let mut waiting = vec![];
        if self.kernel.busy {
            waiting.extend([ABOVE, BELOW]);
        }
        if self.kernel.busy || !heads {
            waiting.push(outline::RUN);
        }
        if !cell.shows_text() {
            waiting.push(SPLIT);
        }
        waiting
    }

    fn position(&self, handle: u64) -> Option<usize> {
        self.cells.iter().position(|cell| cell.handle == handle)
    }

    /// Entries that VS Code doesn't have in the menu of a cell.
    fn own_entries(&self, cell: &Cell, options: &Options, items: &mut Items) {
        let mut own = vec![match cell.look.input {
            true => ("5_collapse", "notebook.cell.expandCellInput"),
            false => ("5_collapse", "notebook.cell.collapseCellInput"),
        }];
        if cell.has_output() {
            own.push(match cell.look.output {
                true => ("5_collapse", "notebook.cell.expandCellOutput"),
                false => ("5_collapse", "notebook.cell.collapseCellOutput"),
            });
            own.push(("5_collapse", "notebook.cell.toggleOutputScrolling"));
            // Otherwise there is a button for it.
            if options.output_button || !self.has_kernels() {
                own.push(("5_collapse", CLEAR));
            }
        }
        own.push(("z_delete", "notebook.cell.delete"));
        for (order, (group, id)) in own.into_iter().enumerate() {
            if self.does(id) {
                let title = translated(parts::title(id));
                items.push((group, order as f64), title, Box::new(Cmd(id)), true);
            }
        }
    }

    /// Whether a command of a cell makes sense in this kind of notebook.
    fn does(&self, id: &str) -> bool {
        !self.is_interactive() || interactive::allows(id)
    }
}

/// The buttons of the cells for one frame. Many cells have the same.
pub(super) struct Tools<'a> {
    app: &'a Workbench,
    book: &'a Notebook,
    options: &'a Options,
    known: HashMap<[bool; 6], Vec<Tool>>,
}

impl<'a> Tools<'a> {
    pub fn new(app: &'a Workbench, book: &'a Notebook, options: &'a Options) -> Self {
        Self {
            app,
            book,
            options,
            known: HashMap::new(),
        }
    }

    fn of(&mut self, cell: &Cell, heads: bool) -> &[Tool] {
        let look = [
            cell.markup,
            cell.look.editing,
            cell.look.input,
            cell.has_output(),
            cell.shows_text(),
            heads,
        ];
        let (app, book, options) = (self.app, self.book, self.options);
        self.known.entry(look).or_insert_with(|| {
            let facts = app.plain_facts().with(book.cell_facts(cell, options));
            let waiting = book.waiting(cell, heads);
            let groups = BUTTONS.into_iter();
            groups
                .flat_map(|group| rows::tools_in(CELL, group, &facts))
                .filter(|tool| !waiting.contains(&tool.id))
                .collect()
        })
    }

    pub fn draw(
        &mut self,
        cell: &Cell,
        heads: bool,
        cx: &mut Context<Workbench>,
    ) -> Vec<Stateful<Div>> {
        let app = self.app;
        let tools = self.of(cell, heads).iter();
        tools
            .map(|tool| {
                let (name, glyph) = art(tool.id);
                let glyph = app.product_icons.get(name, icons::drawn(glyph));
                let button = parts::tool(tool.id, cell.handle, glyph, cx);
                app.beside_text(tool.id, button, cx)
            })
            .collect()
    }
}

/// A button with three dots.
fn dots(
    app: &Workbench,
    id: impl Into<gpui::ElementId>,
    title: &'static str,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let tint = crate::theme::palette(cx).text;
    let glyph = app.product_icons.get("ellipsis", icons::ELLIPSIS);
    tool_button(id, title, cx).child(icon(glyph, 16., tint))
}

/// The button for what a cell has no button for. `width` is the room that
/// those of extensions had.
pub(super) fn more_of_cell(
    app: &Workbench,
    handle: u64,
    width: f32,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    dots(app, ("more-cell", handle), "More Cell Actions", cx).on_click(cx.listener(
        move |app, _, w, cx| {
            cx.stop_propagation();
            // Its commands are for the chosen cell.
            app.pick_cell(handle, w, cx);
            let items = app.cell_items(handle, Some(width), w, cx);
            if let Some(items) = items.filter(|items| !items.is_empty()) {
                app.open_menu("cell-more", items.build(), w, cx);
            }
        },
    ))
}

/// The same for the toolbar. `shown` are the commands that have a button.
pub(super) fn more_of_toolbar(
    app: &Workbench,
    shown: Vec<&'static str>,
    width: f32,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    dots(app, "more-notebook", "More Notebook Actions", cx).on_click(cx.listener(
        move |app, _, w, cx| {
            cx.stop_propagation();
            let items = app.toolbar_items(&shown, width, w, cx);
            if let Some(items) = items.filter(|items| !items.is_empty()) {
                app.open_menu("notebook-more", items.build(), w, cx);
            }
        },
    ))
}

impl Workbench {
    fn front_book(&self) -> Option<(&Notebook, Options)> {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return None;
        };
        let options = (self.settings).notebook(book.path.as_deref(), &book.view_type);
        Some((book, options))
    }

    /// Commands of a menu that have to wait.
    fn cell_waits(&self, book: &Notebook, index: usize) -> Vec<&'static str> {
        let cell = &book.cells[index];
        let mut waiting = book.waiting(cell, book.section(index).is_some());
        if !self.has_copied_cells() {
            waiting.push("notebook.cell.paste");
        }
        if book.selection.indices().len() < 2 {
            waiting.push("notebook.cell.joinSelected");
        }
        waiting
    }

    /// The menu of a cell of the notebook in front. With a `width` it only has
    /// what the cell has no button for.
    pub(in crate::workbench) fn cell_items(
        &self,
        handle: u64,
        width: Option<f32>,
        w: &Window,
        cx: &App,
    ) -> Option<Items> {
        let (book, options) = self.front_book()?;
        let index = book.position(handle)?;
        let cell = &book.cells[index];
        let mut items = Items::default();
        // In an interactive window the button is only there for extensions.
        if width.is_none() || !book.is_interactive() {
            let mut facts = self.facts(3, w, cx).with(book.cell_facts(cell, &options));
            facts.off = self.cell_waits(book, index);
            items.add(CELL, &facts, &|id| {
                book.does(id).then(|| Box::new(Cmd(id)) as _)
            });
            for group in BUTTONS.into_iter().filter(|_| width.is_some()) {
                items.leave_out(group);
            }
            book.own_entries(cell, &options, &mut items);
        }
        self.add_cell_entries(&book.id, (index, handle), width, &mut items);
        Some(items)
    }

    pub(super) fn show_cell_menu(
        &self,
        handle: u64,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(items) = self.cell_items(handle, None, w, cx) {
            menu_key::show("cell", items.build(), at, w, cx);
        }
    }

    /// The commands that run other cells too, for the arrow beside the button
    /// that runs one.
    pub(super) fn run_items(&self, handle: u64) -> NativeMenu {
        let Some((book, options)) = self.front_book() else {
            return NativeMenu::new();
        };
        let cell = book.cells.iter().find(|cell| cell.handle == handle);
        let facts = cell.map(|cell| book.cell_facts(cell, &options));
        let facts = self.plain_facts().with(facts.into_iter().flatten());
        Items::of(RUNS, &facts, &|id| Some(Box::new(Cmd(id)))).build()
    }

    /// The menu of an output.
    pub(super) fn output_items(&self, book: &Notebook, cell: &Cell, index: usize) -> Option<Items> {
        let part = cell.rendered.get(index)?;
        let options = (self.settings).notebook(book.path.as_deref(), &book.view_type);
        let facts = self.plain_facts().with(book.cell_facts(cell, &options));
        let facts = facts.with([
            ("hasHiddenOutputs", flag(cell.hides_outputs())),
            ("notebookCellIsFirstOutput", flag(index == 0)),
            ("notebookCellOutputMimeType", part.mime().to_owned().into()),
        ]);
        let mut items = Items::of(OUTPUT, &facts, &|id| Some(Box::new(Cmd(id))));
        let mut own = |place, id| {
            let title = translated(parts::title(id));
            items.push(place, title, Box::new(Cmd(id)), true);
        };
        if part.choices {
            own(("navigation", 0.), outputs::PICK);
        }
        if !part.is_picture() {
            own(("", 1.), outputs::OPEN);
        }
        Some(items)
    }

    /// What the toolbar of the notebook in front has no button for.
    pub(in crate::workbench) fn toolbar_items(
        &self,
        shown: &[&'static str],
        width: f32,
        w: &Window,
        cx: &App,
    ) -> Option<Items> {
        let (book, _) = self.front_book()?;
        let mut items = Items::default();
        if !book.is_interactive() {
            let facts = self.facts(3, w, cx).with(book.kernel_facts());
            items.add(TOOLBAR, &facts, &|id| {
                (!shown.contains(&id)).then(|| Box::new(Cmd(id)) as _)
            });
            if book.cells.len() > 1 && !shown.contains(&SELECT_ALL) {
                let place = ("navigation/execute", 30.);
                let title = translated("Select All");
                items.push(place, title, Box::new(Cmd(SELECT_ALL)), true);
            }
        }
        self.add_toolbar_entries(&book.id, width, &mut items);
        Some(items)
    }

    /// The menu of a text, if it is that of a cell.
    pub(in crate::workbench) fn text_of_cell(&self) -> Option<TextOfCell<'_>> {
        let (book, options) = self.front_book()?;
        let index = book.selection.focus;
        // The box of an interactive window isn't one of the cells.
        let cell = book.cells.get(index).filter(|_| !book.asks());
        Some(TextOfCell {
            app: self,
            book,
            cell: cell.map(|_| index),
            options,
        })
    }
}

/// A notebook whose text has been clicked.
pub(in crate::workbench) struct TextOfCell<'a> {
    app: &'a Workbench,
    book: &'a Notebook,
    cell: Option<usize>,
    options: Options,
}

impl TextOfCell<'_> {
    /// What conditions ask for, and commands that have to wait.
    pub fn facts(&self) -> (Vec<Fact>, Vec<&'static str>) {
        let Some(index) = self.cell else {
            return (vec![("notebookEditorFocused", flag(false))], vec![]);
        };
        let facts = self.book.cell_facts(&self.book.cells[index], &self.options);
        (facts, self.app.cell_waits(self.book, index))
    }

    pub fn does(&self, id: &str) -> bool {
        !id.starts_with("notebook.") || self.book.does(id)
    }

    /// What is in the menu of the cell and not in the table.
    pub fn fill(&self, items: &mut Items) {
        let Some((index, items)) = self.cell.zip(items.inner(IN_TEXT)) else {
            return;
        };
        let cell = &self.book.cells[index];
        self.book.own_entries(cell, &self.options, items);
        let place = (index, cell.handle);
        (self.app).add_cell_entries(&self.book.id, place, None, items);
    }
}
