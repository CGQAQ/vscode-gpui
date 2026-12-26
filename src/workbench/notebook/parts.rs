//! What a cell shows beside the editor of its text: small buttons, formatted
//! Markdown, and lines in place of parts that are collapsed or folded.
use super::*;
use crate::workbench::locale::{NativeMenu, Tooltip};
use crate::workbench::view::roles::{self, Spoken as _};
use crate::workbench::{browsers::web_link, view::tool_button};
use gpui::{
    ClickEvent, Div, ElementId, MouseButton, Pixels, Point, Role, Stateful, div, point, px, rgb,
};
use gpui_kit::component::text::TextView;
use options::Options;
use std::fmt::Display;

/// The space between cells. Buttons that insert a cell appear in it.
const GAP: f32 = 14.;
/// Between the edge of the notebook and what has the keyboard.
const ROOM: Pixels = px(48.);

const CODE_BELOW: &str = "notebook.cell.insertCodeCellBelow";
const MARKDOWN_BELOW: &str = "notebook.cell.insertMarkdownCellBelow";
const CODE_ON_TOP: &str = "notebook.cell.insertCodeCellAtTop";
const MARKDOWN_ON_TOP: &str = "notebook.cell.insertMarkdownCellAtTop";

const EDIT: char = '\u{ea73}';
const DONE: char = '\u{eab2}';
const SPLIT: char = '\u{eb57}';
const ABOVE: char = '\u{ebbd}';
const BELOW: char = '\u{ebbe}';

/// Lets the keyboard reach what is in the chosen cell. The others get this
/// when they are chosen.
#[derive(Clone, Copy)]
pub(super) struct Keys<'a> {
    pub app: &'a Workbench,
    pub view: &'a str,
}

impl Keys<'_> {
    fn id(&self, id: impl Display) -> SharedString {
        format!("in-cell-{}-{id}", self.view).into()
    }

    /// Whether this has the keyboard.
    pub fn at(&self, id: impl Display) -> bool {
        self.app.reached(&self.id(id))
    }
}

/// A button or a link that Tab reaches in the chosen cell.
pub(super) fn by_key(
    keys: Option<Keys>,
    id: impl Display,
    button: Stateful<Div>,
    cx: &App,
) -> Stateful<Div> {
    match keys {
        Some(keys) => keys.app.in_header_as(keys.id(id), button, cx),
        None => button,
    }
}

pub(super) fn row() -> Div {
    div().flex().items_center()
}

/// The title of a command without the name of its group.
pub(super) fn title(id: &str) -> &'static str {
    let row = COMMANDS.iter().find(|row| row.0 == id);
    row.map_or("", |row| {
        let title = row.1.trim_start_matches("Notebook: ");
        let title = title.trim_start_matches("Interactive Window: ");
        title.trim_start_matches("REPL: ")
    })
}

/// Run a command for a cell when its button is clicked.
pub(super) fn runs(
    button: Stateful<Div>,
    command: &'static str,
    handle: Option<u64>,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    button.on_click(cx.listener(move |app, _, w, cx| {
        cx.stop_propagation();
        let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
            return;
        };
        let index = handle.map(|handle| book.cells.iter().position(|c| c.handle == handle));
        if index != Some(None) {
            app.cell_action(command, index.flatten(), w, cx);
        }
    }))
}

fn tool(
    command: &'static str,
    handle: u64,
    glyph: &[u8],
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let tint = crate::theme::palette(cx).text;
    let button = tool_button((command, handle), title(command), cx).child(
        gpui::svg()
            .data(glyph)
            .size(px(16.))
            .flex_shrink_0()
            .text_color(rgb(tint)),
    );
    runs(button, command, Some(handle), cx)
}

/// The buttons for a cell that VS Code has in its toolbar.
pub(super) fn tools(
    app: &Workbench,
    cell: &Cell,
    options: &Options,
    runnable: bool,
    cx: &mut Context<Workbench>,
) -> Vec<Stateful<Div>> {
    let mut found = Vec::new();
    if runnable && !cell.markup && !options.run_menu {
        found.push(("notebook.cell.executeCellsAbove", ABOVE));
        found.push(("notebook.cell.executeCellAndBelow", BELOW));
    }
    if cell.markup && cell.look.editing {
        found.push(("notebook.cell.quitEdit", DONE));
    } else if cell.markup {
        found.push(("notebook.cell.edit", EDIT));
    }
    if cell.shows_text() {
        found.push(("notebook.cell.split", SPLIT));
    }
    let tools = found.into_iter();
    tools
        .map(|(command, glyph)| {
            let button = tool(command, cell.handle, icons::drawn(glyph), cx);
            app.beside_text(command, button, cx)
        })
        .collect()
}

/// The arrow of a heading whose section can be folded.
pub(super) fn arrow(handle: u64, folded: bool, cx: &mut Context<Workbench>) -> Stateful<Div> {
    if folded {
        tool("notebook.unfold", handle, icons::CHEVRON_RIGHT, cx)
    } else {
        tool("notebook.fold", handle, icons::CHEVRON_DOWN, cx)
    }
}

/// The commands that run other cells too, beside the button for one, and what
/// extensions add to them.
pub(super) fn run_arrow(
    book: &str,
    (index, handle): (usize, u64),
    own: bool,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let book = book.to_owned();
    let tint = crate::theme::palette(cx).text;
    tool_button(("run-menu", handle), "More...", cx)
        .child(
            gpui::svg()
                .data(icons::CHEVRON_DOWN)
                .size(px(16.))
                .text_color(rgb(tint)),
        )
        .on_click(cx.listener(move |app, _, w, cx| {
            cx.stop_propagation();
            app.pick_cell(handle, w, cx);
            let list = || match own {
                true => menu(&[
                    "notebook.cell.executeCellsAbove",
                    "notebook.cell.executeCellAndBelow",
                ]),
                false => NativeMenu::new(),
            };
            let menu = app.cell_run_menu(&book, (index, handle), list());
            app.open_menu("cell-run", menu.unwrap_or_else(list), w, cx);
        }))
}

pub(super) fn menu(commands: &[&'static str]) -> NativeMenu {
    commands.iter().fold(NativeMenu::new(), |menu, id| {
        if id.is_empty() {
            menu.separator()
        } else {
            menu.menu(title(id), Box::new(Cmd(id)))
        }
    })
}

/// The commands in the menu of a cell. An empty name is a line.
fn choices(cell: &Cell, several: bool, copied: bool) -> Vec<&'static str> {
    let mut list = Vec::new();
    if cell.is_formatted() {
        list.extend(["notebook.cell.edit", ""]);
    }
    list.extend(["notebook.cell.cut", "notebook.cell.copy"]);
    if copied {
        list.push("notebook.cell.paste");
    }
    list.push("");
    if several {
        list.push("notebook.cell.joinSelected");
    } else {
        list.extend(["notebook.cell.joinAbove", "notebook.cell.joinBelow"]);
    }
    list.push(if cell.markup {
        "notebook.cell.changeToCode"
    } else {
        "notebook.cell.changeToMarkdown"
    });
    list.extend(["notebook.cell.moveUp", "notebook.cell.moveDown", ""]);
    list.push(if cell.look.input {
        "notebook.cell.expandCellInput"
    } else {
        "notebook.cell.collapseCellInput"
    });
    if cell.has_output() {
        list.push(if cell.look.output {
            "notebook.cell.expandCellOutput"
        } else {
            "notebook.cell.collapseCellOutput"
        });
        list.push("notebook.cell.toggleOutputScrolling");
        list.push("notebook.cell.clearOutputs");
    }
    list.extend([
        "notebook.cell.toggleLineNumbers",
        "",
        "notebook.cell.delete",
    ]);
    list
}

/// Select a cell with a click, and edit it with two. The right button opens
/// its menu.
pub(super) fn selects(
    part: Stateful<Div>,
    handle: u64,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    part.on_click(cx.listener(move |app, event: &ClickEvent, w, cx| {
        let modifiers = event.modifiers();
        if event.click_count() > 1 && !modifiers.modified() {
            app.pick_cell(handle, w, cx);
            app.cell_action("notebook.cell.edit", None, w, cx);
        } else {
            app.select_cell_header(handle, modifiers.shift, modifiers.secondary(cx), w, cx);
        }
    }))
    .on_mouse_down(
        MouseButton::Right,
        cx.listener(move |app, _, w, cx| {
            cx.stop_propagation();
            app.pick_cell(handle, w, cx);
            app.show_cell_menu(handle, w.mouse_position(), w, cx);
        }),
    )
}

impl Workbench {
    fn show_cell_menu(
        &self,
        handle: u64,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return;
        };
        let Some(cell) = book.cells.iter().find(|cell| cell.handle == handle) else {
            return;
        };
        let several = book.selection.indices().len() > 1;
        let mut list = choices(cell, several, self.has_copied_cells());
        if book.is_interactive() {
            interactive::keep_allowed(&mut list);
        }
        let menu = menu(&list);
        menu_key::show("cell", menu, at, w, cx);
    }

    /// The menu of the selected cell, if the cells have the keyboard.
    pub(in crate::workbench) fn cell_menu_key(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return false;
        };
        if !book.list.as_ref().is_some_and(|list| list.is_focused(w)) {
            return false;
        }
        let index = book.selection.focus;
        let Some(handle) = book.cells.get(index).map(|cell| cell.handle) else {
            return true;
        };
        if book.top_of(index).is_none() {
            book.scroll.scroll_to_item(index);
        }
        Self::once_drawn(w, cx, move |app, w, cx| {
            let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
                return;
            };
            if let Some(at) = book.top_of(index) {
                app.show_cell_menu(handle, at, w, cx);
            }
        });
        true
    }
}

impl Notebook {
    /// A place in the first line of a cell that is in sight.
    fn top_of(&self, index: usize) -> Option<Point<Pixels>> {
        let view = self.scroll.bounds();
        let cell = self.scroll.bounds_for_item(index)?;
        let (top, bottom) = (cell.top() + self.scroll.offset().y, view.bottom() - px(8.));
        let y = (top + px(30.)).max(view.top() + px(8.));
        let is_seen = top < bottom && top + cell.size.height > view.top();
        is_seen.then(|| point(cell.left() + px(24.), y.min(bottom)))
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    /// The chosen cell, how many are selected, how many there are, and what
    /// has the keyboard.
    pub fn glance(&self, w: &Window, cx: &App) -> (usize, usize, usize, &'static str) {
        let place = match () {
            _ if self.has_list_keys(w) => "list",
            _ if self.in_outputs(w, cx) => "output",
            _ if self.in_text => "text",
            _ => "",
        };
        let selection = &self.selection;
        (
            selection.focus,
            selection.indices().len(),
            self.cells.len(),
            place,
        )
    }

    pub fn name_of_view(&self) -> String {
        self.view.clone()
    }

    pub fn area(&self) -> gpui::Bounds<Pixels> {
        self.scroll.bounds()
    }
}

/// Buttons that insert a cell, which appear under the mouse.
fn insert(handle: Option<u64>, left: bool, keys: Option<Keys>, cx: &mut Context<Workbench>) -> Div {
    let colors = crate::theme::palette(cx);
    let (code, markdown) = match handle {
        Some(_) => (CODE_BELOW, MARKDOWN_BELOW),
        None => (CODE_ON_TOP, MARKDOWN_ON_TOP),
    };
    let mut button = |command: &'static str, label: &'static str| {
        let button = row()
            .id((command, handle.unwrap_or(u64::MAX)))
            .h(px(GAP))
            .px(px(7.))
            .rounded(px(3.))
            .text_size(px(11.))
            .cursor_pointer()
            .bg(rgb(colors.panel))
            .text_color(rgb(colors.text))
            .hover(|s| s.hovered(colors).text_color(rgb(colors.bright)))
            .tooltip(move |w, cx| Tooltip::new(title(command)).build(w, cx))
            .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
            .named(Role::Button, title(command))
            .child(label);
        by_key(keys, command, runs(button, command, handle, cx), cx)
    };
    let row = row().size_full();
    if left {
        return row.child(button(code, "+ Add Code"));
    }
    row.justify_center()
        .gap(px(6.))
        .child(button(code, "+ Code"))
        .child(button(markdown, "+ Markdown"))
}

/// The space below a cell, or above the first one.
pub(super) fn gap(
    handle: Option<u64>,
    options: &Options,
    keys: Option<Keys>,
    cx: &mut Context<Workbench>,
) -> Div {
    let id = SharedString::from(format!("insert-{handle:?}"));
    let gap = div().h(px(GAP)).w_full().group(id.clone());
    if !options.between {
        return gap;
    }
    let Some(keys) = keys else {
        let buttons = insert(handle, options.insert_left, None, cx).invisible();
        return gap.child(buttons.group_hover(id, |s| s.visible()));
    };
    // What isn't drawn gets no keyboard. So these are there without a color.
    let place = if handle.is_some() { "below" } else { "above" };
    let name = format!("cell-insert-{place}-{}", keys.view);
    let buttons = (keys.app).tool_row(name, "Insert Cell", cx, |cx| {
        insert(handle, options.insert_left, Some(keys), cx)
    });
    let commands = [CODE_BELOW, MARKDOWN_BELOW, CODE_ON_TOP, MARKDOWN_ON_TOP];
    let (below, on_top) = commands.split_at(2);
    let own = if handle.is_some() { below } else { on_top };
    let shows = own.iter().any(|command| keys.at(command));
    let buttons = buttons.opacity(if shows { 1. } else { 0. });
    gap.child(buttons.group_hover(id, |s| s.opacity(1.)))
}

/// Markdown as formatted text. It cannot run commands or load anything from
/// the network, and only a click opens a page in the browser.
pub(super) fn markdown(cell: &Cell, find: Option<&find::Find>, cx: &mut Context<Workbench>) -> Div {
    let colors = crate::theme::palette(cx);
    if cell.sent.trim().is_empty() {
        return div()
            .italic()
            .text_color(rgb(colors.dim))
            .child("Empty markdown cell, double-click or press enter to edit.");
    }
    let state = &cell.formatted_text(cx);
    let link = crate::theme::named_color(cx, "textLink.foreground", colors.panel);
    let owner = cx.weak_entity();
    let view = TextView::new(state)
        .selectable(false)
        .text_color(rgb(colors.text))
        .image_source(cell.pictures.source())
        .link(|link, _| web_link(&link.url).map(|url| link.clone().url(url)))
        .link_tooltip(|url, w, cx| Tooltip::new(url.clone()).build(w, cx))
        .on_link_click(move |url, _, w, cx| {
            if let Some(url) = web_link(url) {
                let _ = owner.update(cx, |app, cx| {
                    app.open_page(&url, sites::From::Workspace, false, w, cx)
                });
            }
        });
    let seek = find.map(|find| find.seek.clone());
    let view = view.on_reveal(move |place, _, _| {
        if let Some(seek) = &seek {
            seek.at(place);
        }
    });
    div()
        .w_full()
        .text_color(rgb(link.unwrap_or(colors.link)))
        .child(view)
}

impl Cell {
    /// The parsed text of a Markdown cell.
    pub(super) fn formatted_text(&self, cx: &mut App) -> Entity<TextViewState> {
        let state = self.formatted.get_or_init(|| {
            let text = self.sent.clone();
            cx.new(|cx| TextViewState::markdown(&text, cx))
        });
        state.clone()
    }
}

/// A line that stands for something hidden, and shows it again.
fn placeholder(
    id: impl Into<ElementId>,
    text: SharedString,
    command: &'static str,
    handle: u64,
    keys: Option<Keys>,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let colors = crate::theme::palette(cx);
    let line = row()
        .id(id)
        .named(Role::Button, roles::words([&*text, title(command)]))
        .h(px(24.))
        .px(px(11.))
        .gap(px(8.))
        .rounded(px(4.))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(rgb(colors.dim))
        .hover(|s| s.hovered(colors).text_color(rgb(colors.bright)))
        .tooltip(move |w, cx| Tooltip::new(title(command)).build(w, cx))
        .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
        .child(div().min_w_0().truncate().child(text))
        .child("…");
    by_key(keys, command, runs(line, command, Some(handle), cx), cx)
}

/// The first line in place of a collapsed text.
pub(super) fn collapsed_text(
    cell: &Cell,
    keys: Option<Keys>,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let first = cell.sent.lines().next().unwrap_or("").trim_end();
    let first = SharedString::from(first.to_owned());
    let command = "notebook.cell.expandCellInput";
    let id = ("collapsed", cell.handle);
    placeholder(id, first, command, cell.handle, keys, cx)
}

pub(super) fn collapsed_output(
    handle: u64,
    keys: Option<Keys>,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let command = "notebook.cell.expandCellOutput";
    let text = "Outputs are collapsed".into();
    placeholder(("no-output", handle), text, command, handle, keys, cx)
}

pub(super) fn folded(
    handle: u64,
    count: usize,
    keys: Option<Keys>,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let text = if count == 1 {
        "1 cell hidden".into()
    } else {
        format!("{count} cells hidden").into()
    };
    let command = "notebook.unfold";
    placeholder(("folded", handle), text, command, handle, keys, cx)
}

impl Workbench {
    /// Select a cell for a menu, unless it is among the selected ones.
    fn pick_cell(&mut self, handle: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let index = book.cells.iter().position(|cell| cell.handle == handle);
        if index.is_some_and(|index| book.selection.indices().contains(&index)) {
            book.in_text = false;
            book.focus(&self.focus, w, cx);
        } else {
            self.select_cell_header(handle, false, false, w, cx);
        }
    }

    /// Select the cell of an output. Text in it can keep the keyboard.
    pub(super) fn touch_output(&mut self, handle: u64, cx: &mut Context<Self>) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(index) = book.cells.iter().position(|cell| cell.handle == handle) else {
            return;
        };
        book.in_text = false;
        let next = Selection::single(index, book.cells.len());
        if book.selection != next {
            book.selection = next;
            let event = book.selection_event();
            self.send(event);
        }
        cx.notify();
    }

    /// A click beside the texts gives the keyboard to the list.
    pub(super) fn touch_list(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if w.default_prevented() {
            return;
        }
        if let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) {
            book.in_text = false;
            book.focus(&self.focus, w, cx);
            w.prevent_default();
            cx.notify();
        }
    }

    /// A key presses a button in the notebook of another group. The commands of
    /// its buttons are for the notebook in front.
    pub(super) fn lead_with(&mut self, view: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ix = self.notebook_view(view).filter(|ix| *ix != self.active);
        if let Some(ix) = ix.filter(|_| self.parts.links.focused(w).is_some()) {
            let at = w.focused(cx);
            self.activate(ix, w, cx);
            if let Some(at) = at {
                w.focus(&at, cx);
            }
        }
    }

    /// Whether a button in the heading of the chosen cell has the keyboard.
    pub(super) fn on_cell_button(&self, book: &Notebook, w: &Window) -> bool {
        let start = format!("notebook-cell-{}-", book.view);
        let id = self.parts.links.focused(w);
        id.is_some_and(|id| id.starts_with(&start))
    }

    /// Tab can go to something in the chosen cell that is out of sight.
    pub(super) fn show_reached(&mut self, view: &str, w: &mut Window, cx: &mut Context<Self>) {
        let links = &self.parts.links;
        let starts = [format!("in-cell-{view}-"), format!("notebook-cell-{view}-")];
        let Some(at) = starts.iter().find_map(|start| links.came_to(start)) else {
            return;
        };
        let Some(ix) = self.notebook_view(view) else {
            return;
        };
        let Some(book) = self.tabs[ix].book() else {
            return;
        };
        let (area, offset) = (book.scroll.bounds(), book.scroll.offset());
        let by = match () {
            _ if at.y < area.top() + ROOM => area.top() + ROOM - at.y,
            _ if at.y > area.bottom() - ROOM / 2. => area.bottom() - ROOM / 2. - at.y,
            _ => return,
        };
        let y = (offset.y + by).clamp(-book.scroll.max_offset().y, px(0.));
        book.scroll.set_offset(point(offset.x, y));
        cx.defer_here(w, |_, _, cx| cx.notify());
    }

    /// Settings that the editors of cells can only take with the window.
    pub(super) fn sync_cells(&mut self, view: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.notebook_view(view) else {
            return;
        };
        let Some(book) = self.tabs[ix].book() else {
            return;
        };
        let options = self
            .settings
            .notebook(book.path.as_deref(), &book.view_type);
        let lanes = self.lanes(book.texts());
        let mut fits = true;
        for (cell, lane) in book.faces().zip(lanes) {
            // The column for breakpoints belongs to that of the numbers.
            let lines = cell.line_numbers(&options) != document::LineNumbers::Off || lane;
            cell.editor
                .update(cx, |state, cx| state.set_line_number(lines, w, cx));
            fits &= (self.debug.places).knows_lane(cell.editor.entity_id(), lane);
        }
        if !fits {
            self.sync_debug_markers(cx);
        }
        if let Tab::Notebook(book) = &mut self.tabs[ix] {
            for event in book.option_events(&options) {
                self.send(event);
            }
        }
        self.sync_pictures(ix, cx);
        self.sync_find(ix, cx);
        self.sync_pages(view, w, cx);
    }
}
