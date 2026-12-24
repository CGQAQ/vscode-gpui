//! The buttons for terminals, in the header of the panel and above editors.
//! Most of them wait behind the three dots until somebody wants them.
use super::*;
use crate::workbench::terminals::editor;
use gpui::ClickEvent;
use std::sync::LazyLock;

/// A command, its title, and its picture.
type Tool = (&'static str, &'static str, &'static str, char);

const SCROLL: [Tool; 2] = [
    (
        "workbench.action.terminal.scrollToPreviousCommand",
        "Scroll to Previous Command",
        "arrow-up",
        '\u{eaa1}',
    ),
    (
        "workbench.action.terminal.scrollToNextCommand",
        "Scroll to Next Command",
        "arrow-down",
        '\u{ea9a}',
    ),
];
const RUN: [Tool; 3] = [
    (
        "workbench.action.terminal.clear",
        "Clear Terminal",
        "clear-all",
        '\u{eabf}',
    ),
    (
        "workbench.action.terminal.runActiveFile",
        "Run Active File",
        "run",
        '\u{eb2c}',
    ),
    (
        "workbench.action.terminal.runSelectedText",
        "Run Selected Text",
        "selection",
        '\u{eb85}',
    ),
];
/// Not in VS Code, which has it in the menu of a terminal only.
const TO_EDITOR: Tool = (
    editor::TO_EDITOR,
    "Move Terminal into Editor Area",
    "arrow-up-right",
    '\u{eb8d}',
);
/// These only stand in the menu.
const RECENT: [(&str, &str); 2] = [
    (
        "workbench.action.terminal.goToRecentDirectory",
        "Go to Recent Directory...",
    ),
    (
        "workbench.action.terminal.runRecentCommand",
        "Run Recent Command...",
    ),
];
const NEW: &str = "New Terminal";
const ARROW: &str = "terminal-offers";

fn art(sign: char) -> &'static [u8] {
    static ART: LazyLock<Vec<(char, Vec<u8>)>> = LazyLock::new(|| {
        let tools = SCROLL.iter().chain(&RUN).chain([&TO_EDITOR]);
        tools
            .map(|tool| (tool.3, icons::codicon(tool.3).unwrap_or_default()))
            .collect()
    });
    let mut known = ART.iter();
    known
        .find(|(known, _)| *known == sign)
        .map_or(&[], |(_, art)| art)
}

fn recent(menu: NativeMenu) -> NativeMenu {
    let items = RECENT.into_iter();
    items.fold(menu, |menu, (id, title)| {
        menu.menu(title, Box::new(Cmd(id)))
    })
}

impl Workbench {
    /// A plus, which splits with Alt, and an arrow for its menu.
    fn new_terminal_button(&self, bar: &Bar, above: bool, cx: &mut Context<Self>) -> Option<Div> {
        let (id, split) = match above {
            true => (editor::NEW, "workbench.action.terminal.split"),
            false => ("terminalNew", "terminalSplitPanel"),
        };
        let color = theme::palette(cx).icon;
        let plus = tool_button(id, NEW, cx)
            .child(icon(self.product_icons.get("add", icons::ADD), 16., color))
            .on_click(cx.listener(move |app, event: &ClickEvent, w, cx| {
                let splits = event.modifiers().alt;
                app.command(&Cmd(if splits { split } else { id }), w, cx);
            }));
        let plus = self.on_bar(bar, id, NEW, plus, cx)?;
        let glyph = (self.product_icons).get("chevron-down", icons::CHEVRON_DOWN);
        let mut arrow = tool_button(ARROW, "Launch Profile...", cx)
            .w(px(16.))
            .child(icon(glyph, 12., color))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.open_menu(ARROW, app.new_terminal_menu(above), w, cx);
            }));
        let name = bar.id_of(&mut arrow);
        let arrow = self.in_header_as(name, arrow, cx);
        Some(row().flex_shrink_0().child(plus).child(arrow))
    }

    fn more_terminal_tools(
        &self,
        bar: &Bar,
        tools: impl IntoIterator<Item = Tool>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let tools = tools.into_iter().filter_map(|(id, title, name, sign)| {
            let button = tool(id, self.product_icons.get(name, art(sign)), title, cx);
            self.on_bar(bar, id, title, button, cx)
        });
        tools.collect()
    }

    /// All of them for the header of the panel.
    pub(super) fn terminal_tools(&self, bar: &Bar, cx: &mut Context<Self>) -> Div {
        let own = self.header_has_terminal_actions();
        let new = self.new_terminal_button(bar, false, cx);
        let split = own.then(|| {
            let glyph = (self.product_icons).get("split-horizontal", icons::SPLIT);
            let (id, title) = ("terminalSplitPanel", "Split Terminal");
            self.on_bar(bar, id, title, tool(id, glyph, title, cx), cx)
        });
        let kill = own.then(|| {
            let glyph = self.product_icons.get("trash", icons::TRASH);
            let button = tool_button("kill", "Kill Terminal", cx)
                .child(icon(glyph, 16., theme::palette(cx).icon))
                .on_click(cx.listener(|app, _, w, cx| app.close_terminal(w, cx)));
            let id = "workbench.action.terminal.kill";
            self.on_bar(bar, id, "Kill Terminal", button, cx)
        });
        let moves = self.may_move_terminal().then_some(TO_EDITOR);
        let more = SCROLL.into_iter().chain(RUN).chain(moves);
        row()
            .children(new)
            .children(split.flatten())
            .children(kill.flatten())
            .children(self.more_terminal_tools(bar, more, cx))
            .child(self.terminal_rest(bar, cx))
    }

    /// The three dots of the panel.
    fn terminal_rest(&self, bar: &Bar, cx: &mut Context<Self>) -> Stateful<Div> {
        let bar = bar.clone();
        let glyph = self.product_icons.get("ellipsis", icons::ELLIPSIS);
        let button = tool_button("tab-hidden", "More Actions...", cx)
            .child(icon(glyph, 16., theme::palette(cx).icon))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.open_menu("tab-hidden", recent(bar.above()), w, cx);
            }));
        self.in_header(button, cx)
    }

    /// The buttons above the terminal of an editor.
    pub(super) fn terminal_title_tools(
        &self,
        tools: Div,
        bar: &Bar,
        cx: &mut Context<Self>,
    ) -> Div {
        if !matches!(self.tabs.get(self.active), Some(Tab::Terminal(_))) {
            return tools;
        }
        tools
            .children(self.new_terminal_button(bar, true, cx))
            .children(self.more_terminal_tools(bar, RUN, cx))
    }

    /// What the menu above the terminal of an editor has besides its buttons.
    pub(in crate::workbench) fn terminal_title_menu(menu: NativeMenu) -> NativeMenu {
        let items = SCROLL.into_iter();
        items.fold(recent(menu.separator()), |menu, (id, title, ..)| {
            menu.menu(title, Box::new(Cmd(id)))
        })
    }

    /// The buttons above the terminal of an editor, for the menu that has the
    /// hidden ones.
    pub(in crate::workbench) fn terminal_title_names()
    -> impl Iterator<Item = (&'static str, &'static str)> {
        let more = RUN.into_iter().map(|(id, title, ..)| (id, title));
        std::iter::once((editor::NEW, NEW)).chain(more)
    }
}
