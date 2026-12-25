//! What a cell shows beside the editor of its text: small buttons, formatted
//! Markdown, and lines in place of parts that are collapsed or folded.
use super::*;
use crate::workbench::locale::{NativeMenu, Tooltip};
use crate::workbench::{browsers::web_link, view::tool_button};
use gpui::{ClickEvent, Div, ElementId, MouseButton, Pixels, Point, Stateful, div, point, px, rgb};
use gpui_kit::component::text::TextView;
use options::Options;

/// The space between cells. Buttons that insert a cell appear in it.
const GAP: f32 = 14.;

const EDIT: char = '\u{ea73}';
const DONE: char = '\u{eab2}';
const SPLIT: char = '\u{eb57}';
const ABOVE: char = '\u{ebbd}';
const BELOW: char = '\u{ebbe}';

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
        .map(|(command, glyph)| tool(command, cell.handle, icons::drawn(glyph), cx))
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

/// Buttons that insert a cell, which appear under the mouse.
fn insert(handle: Option<u64>, left: bool, cx: &mut Context<Workbench>) -> Div {
    let colors = crate::theme::palette(cx);
    let (code, markdown) = match handle {
        Some(_) => (
            "notebook.cell.insertCodeCellBelow",
            "notebook.cell.insertMarkdownCellBelow",
        ),
        None => (
            "notebook.cell.insertCodeCellAtTop",
            "notebook.cell.insertMarkdownCellAtTop",
        ),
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
            .child(label);
        runs(button, command, handle, cx)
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
pub(super) fn gap(handle: Option<u64>, options: &Options, cx: &mut Context<Workbench>) -> Div {
    let id = SharedString::from(format!("insert-{handle:?}"));
    let gap = div().h(px(GAP)).w_full().group(id.clone());
    if !options.between {
        return gap;
    }
    let buttons = insert(handle, options.insert_left, cx).invisible();
    gap.child(buttons.group_hover(id, |s| s.visible()))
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
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let colors = crate::theme::palette(cx);
    let line = row()
        .id(id)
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
    runs(line, command, Some(handle), cx)
}

/// The first line in place of a collapsed text.
pub(super) fn collapsed_text(cell: &Cell, cx: &mut Context<Workbench>) -> Stateful<Div> {
    let first = cell.sent.lines().next().unwrap_or("").trim_end();
    let first = SharedString::from(first.to_owned());
    let command = "notebook.cell.expandCellInput";
    placeholder(("collapsed", cell.handle), first, command, cell.handle, cx)
}

pub(super) fn collapsed_output(handle: u64, cx: &mut Context<Workbench>) -> Stateful<Div> {
    let command = "notebook.cell.expandCellOutput";
    let text = "Outputs are collapsed".into();
    placeholder(("no-output", handle), text, command, handle, cx)
}

pub(super) fn folded(handle: u64, count: usize, cx: &mut Context<Workbench>) -> Stateful<Div> {
    let text = if count == 1 {
        "1 cell hidden".into()
    } else {
        format!("{count} cells hidden").into()
    };
    placeholder(("folded", handle), text, "notebook.unfold", handle, cx)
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
        for cell in book.faces() {
            let lines = cell.look.has_lines(&options);
            cell.editor
                .update(cx, |state, cx| state.set_line_number(lines, w, cx));
        }
        if let Tab::Notebook(book) = &mut self.tabs[ix] {
            for event in book.indent_events() {
                self.send(event);
            }
        }
        self.sync_pictures(ix, cx);
        self.sync_find(ix, cx);
        self.sync_pages(view, w, cx);
    }
}
