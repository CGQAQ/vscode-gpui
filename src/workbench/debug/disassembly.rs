//! The instructions of a program, with the lines of code that they belong to.
use super::*;
use developer::tool::Kind;
use gpui::ScrollStrategy;
use gpui_kit::component::native_menu::NativeMenu;
use host::debug::Instruction;
use memory_range::number;

pub(in crate::workbench) const OPEN: &str = "debug.action.openDisassemblyView";
const SOURCE: &str = "debug.action.toggleDisassemblyViewSourceCode";
const COPY: &str = "editor.debug.action.copyAddress";
const SHOW_SOURCE: &str = "debug.disassemblyView.showSourceCode";
/// How many instructions come at once when the user scrolls.
const MORE: i64 = 50;

pub(super) fn handles(id: &str) -> bool {
    matches!(id, OPEN | SOURCE | COPY)
}

/// Without a row it would mean nothing.
pub(super) fn needs_row(id: &str) -> bool {
    id == COPY
}

#[derive(Debug)]
pub(in crate::workbench) struct Entry {
    pub address: u64,
    /// What the debugger was asked for.
    reference: Rc<str>,
    pub item: Instruction,
}

/// A row of the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Line {
    Source { entry: usize, line: usize },
    Code(usize),
}

#[derive(Clone, Debug, PartialEq)]
enum Want {
    /// The place of a reference.
    Place {
        reference: String,
        takes_focus: bool,
    },
    Before,
    After,
}

#[derive(Default)]
pub(in crate::workbench) struct Disassembly {
    pub entries: Vec<Entry>,
    /// The addresses of references that the debugger was asked for.
    bases: HashMap<String, u64>,
    asked: Option<(u64, Want)>,
    last: u64,
    /// The debugger had nothing more at the start and at the end.
    is_over: [bool; 2],
    /// The first row on the screen.
    top: usize,
    pub message: Option<String>,
}

impl Disassembly {
    pub(super) fn clear(&mut self) {
        *self = Self {
            last: self.last,
            ..Self::default()
        };
    }

    /// No answer comes any more.
    pub(super) fn forget(&mut self) {
        self.asked = None;
    }

    pub(in crate::workbench) fn address(&self, reference: &str) -> Option<u64> {
        self.bases
            .get(reference)
            .copied()
            .or_else(|| number(reference))
    }

    fn index(&self, address: u64) -> Option<usize> {
        let found = self.entries.binary_search_by_key(&address, |e| e.address);
        found.ok()
    }

    fn ask(&mut self, want: Want) -> Option<Value> {
        let (reference, first, count) = match &want {
            Want::Place { reference, .. } => {
                let near = if self.entries.is_empty() { 4 } else { 1 } * MORE;
                (reference.as_str(), -near, 2 * near)
            }
            Want::Before => {
                let first = self.entries.first()?;
                (&*first.reference, first.item.step - MORE, MORE)
            }
            Want::After => {
                let last = self.entries.last()?;
                (&*last.reference, last.item.step + 1, MORE)
            }
        };
        self.last += 1;
        let event = json!({"type":"debug","action":"disassemble","id":self.last,
            "reference":reference,"first":first,"count":count});
        self.asked = Some((self.last, want));
        Some(event)
    }

    /// Put new instructions where they belong. They replace what was between them.
    fn receive(&mut self, reference: &str, base: Option<&str>, items: Vec<Instruction>) -> bool {
        if let Some(base) = base.and_then(number) {
            self.bases.insert(reference.to_owned(), base);
        }
        let name: Rc<str> = reference.into();
        let mut fresh: Vec<Entry> = vec![];
        for item in items {
            // An instruction that does not exist can have any address.
            if let Some(address) = number(&item.address)
                && fresh.last().is_none_or(|last| last.address < address)
            {
                fresh.push(Entry {
                    address,
                    reference: name.clone(),
                    item,
                });
            }
        }
        let (Some(first), Some(last)) = (fresh.first(), fresh.last()) else {
            return false;
        };
        let start = self.entries.partition_point(|e| e.address < first.address);
        let end = self.entries.partition_point(|e| e.address <= last.address);
        let grows = fresh.len() > end - start;
        self.entries.splice(start..end, fresh);
        grows
    }

    /// A line of code stands above the first of its instructions.
    pub(in crate::workbench) fn lines(&self, with_source: bool) -> Vec<Line> {
        let mut lines = vec![];
        let mut last = None;
        for (entry, Entry { item, .. }) in self.entries.iter().enumerate() {
            if with_source
                && let Some(first) = item.line
                && (item.path.is_some() || item.uri.is_some())
            {
                let place = Some((&item.path, &item.uri, first));
                if last != place {
                    let rows = first..=item.end_line.unwrap_or(first);
                    lines.extend(rows.map(|line| Line::Source { entry, line }));
                    last = place;
                }
            }
            lines.push(Line::Code(entry));
        }
        lines
    }

    fn line_of(&self, address: u64, lines: &[Line]) -> Option<usize> {
        let index = self.index(address)?;
        lines.iter().position(|line| *line == Line::Code(index))
    }
}

impl Debugger {
    /// The addresses of the first frame and of the one that the user chose.
    pub(in crate::workbench) fn frame_addresses(&self) -> [Option<u64>; 2] {
        let address = |frame: Option<&Frame>| {
            let reference = frame?.instruction.as_deref()?;
            self.disassembly.address(reference)
        };
        [address(self.frames.first()), address(self.active_frame())]
    }

    /// Whether the debugger can show instructions for the chosen frame.
    pub(super) fn can_disassemble(&self) -> bool {
        self.supports_disassembly
            && self.status == Status::Paused
            && (self.active_frame()).is_some_and(|frame| frame.instruction.is_some())
    }

    pub(in crate::workbench) fn frame_disassembles(&self, frame: &Frame) -> bool {
        self.supports_disassembly && frame.instruction.is_some()
    }

    pub(super) fn offers_disassembly(&self) -> bool {
        self.supports_disassembly && self.status == Status::Paused
    }
}

impl Workbench {
    pub(in crate::workbench) fn disassembly_context(
        &self,
    ) -> impl Iterator<Item = (&'static str, bool)> {
        let debug = &self.debug;
        let has_pointer = (debug.active_frame()).is_some_and(|frame| frame.instruction.is_some());
        [
            ("disassembleRequestSupported", debug.supports_disassembly),
            ("disassemblyViewFocus", self.in_disassembly()),
            (
                "focusedStackFrameHasInstructionPointerReference",
                has_pointer,
            ),
            ("canViewMemory", debug.chosen_memory().is_some()),
            (
                "loadedScriptsSupported",
                (debug.active_session()).is_some_and(|session| session.loaded_sources),
            ),
        ]
        .into_iter()
    }

    /// Whether steps go through instructions, because the user looks at them.
    pub(in crate::workbench) fn in_disassembly(&self) -> bool {
        matches!(self.tabs.get(self.active), Some(Tab::Tool(page)) if page.kind == Kind::Disassembly)
    }

    /// How far a step goes. Lines need no word for it.
    pub(super) fn granularity(&self, action: &str) -> Option<&'static str> {
        let is_step = matches!(action, "next" | "stepIn" | "stepOut" | "stepBack");
        (is_step && self.in_disassembly()).then_some("instruction")
    }

    pub(in crate::workbench) fn shows_source(&self) -> bool {
        self.settings.get(SHOW_SOURCE, "") != false
    }

    pub(in crate::workbench) fn instruction_rows(&self) -> Vec<String> {
        let entries = self.debug.disassembly.entries.iter();
        entries.map(|entry| entry.address.to_string()).collect()
    }

    /// The row of an address, with the lines of code between them.
    pub(in crate::workbench) fn instruction_line(&self, key: &str) -> Option<usize> {
        let state = &self.debug.disassembly;
        state.line_of(key.parse().ok()?, &state.lines(self.shows_source()))
    }

    fn selected_instruction(&self) -> Option<u64> {
        let page = self.tool_page(Kind::Disassembly)?;
        let address = page.selected.parse().ok()?;
        self.debug.disassembly.index(address).map(|_| address)
    }

    pub(super) fn disassembly_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            OPEN => self.open_disassembly(window, cx),
            SOURCE => {
                let next = !self.shows_source();
                let own = self.settings.workspace.get(SHOW_SOURCE).is_some();
                if let Err(error) = self.write_preference(own, SHOW_SOURCE, json!(next), cx) {
                    let text = format!("Could not change {SHOW_SOURCE}. {error:#}");
                    self.message("error", text, cx);
                }
                cx.notify();
            }
            _ => {
                let state = &self.debug.disassembly;
                let found = self.selected_instruction().and_then(|at| state.index(at));
                if let Some(at) = found {
                    self.copy_text(state.entries[at].item.address.clone(), cx);
                }
            }
        }
    }

    fn open_disassembly(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A menu in Call Stack is for its own row.
        if let Some(stack::StackRow::Frame(id)) = self.debug.stack.chosen
            && Some(id) != self.debug.selected
            && self.debug.stack.is_focused(window)
            && self.debug.offers_disassembly()
        {
            self.show_tool(Kind::Disassembly, window, cx);
            self.select_debug_frame(id);
            return;
        }
        if !self.debug.can_disassemble() {
            let text = "Pause a program whose debugger can show instructions first.";
            // What was there before a program ended can still be read.
            if self.debug.disassembly.entries.is_empty() {
                return self.message("info", text, cx);
            }
        }
        self.show_tool(Kind::Disassembly, window, cx);
        self.follow_frame(true, window, cx);
    }

    /// Show where the chosen frame is.
    pub(super) fn follow_frame(
        &mut self,
        takes_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.debug.can_disassemble()
            && let Some(frame) = self.debug.active_frame()
            && let Some(reference) = frame.instruction.clone()
        {
            self.go_to_instruction(&reference, takes_focus, window, cx);
        }
    }

    pub(super) fn go_to_instruction(
        &mut self,
        reference: &str,
        takes_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tool_page(Kind::Disassembly).is_none() {
            return;
        }
        let address = self.debug.disassembly.address(reference);
        if let Some(address) = address.filter(|at| self.debug.disassembly.index(*at).is_some()) {
            return self.reveal_instruction(address, takes_focus, window, cx);
        }
        let want = Want::Place {
            reference: reference.to_owned(),
            takes_focus,
        };
        self.ask_instructions(want);
    }

    fn ask_instructions(&mut self, want: Want) {
        if self.debug.session_id.is_some()
            && let Some(mut event) = self.debug.disassembly.ask(want)
        {
            event["sessionId"] = json!(self.debug.session_id);
            self.send(event);
        }
    }

    fn reveal_instruction(
        &mut self,
        address: u64,
        takes_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = address.to_string();
        let line = self.instruction_line(&key);
        for tab in &mut self.tabs {
            if let Tab::Tool(page) = tab
                && page.kind == Kind::Disassembly
            {
                if let Some(line) = line {
                    page.scroll.scroll_to_item(line, ScrollStrategy::Center);
                }
                if takes_focus || page.selected.is_empty() {
                    page.selected.clone_from(&key);
                }
                if takes_focus {
                    window.focus(&page.focus, cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn receive_instructions(
        &mut self,
        (id, reference, base): (u64, &str, Option<&str>),
        items: Vec<Instruction>,
        message: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let with_source = self.shows_source();
        let state = &mut self.debug.disassembly;
        let Some((_, want)) = state.asked.take_if(|(asked, _)| *asked == id) else {
            return;
        };
        // What was at the top stays there when rows come above it.
        let old = state.lines(with_source);
        let top = old.get(state.top).copied();
        let place = |entries: &[Entry], line: Line| match line {
            Line::Code(at) => (entries[at].address, None),
            Line::Source { entry, line } => (entries[entry].address, Some(line)),
        };
        let top = top.map(|line| place(&state.entries, line));
        let grows = state.receive(reference, base, items);
        state.message = message;
        match want {
            Want::Place {
                reference,
                takes_focus,
            } => {
                state.is_over = [false; 2];
                if let Some(address) = state.address(&reference) {
                    self.reveal_instruction(address, takes_focus, window, cx);
                }
            }
            Want::After => state.is_over[1] = !grows,
            Want::Before if !grows => state.is_over[0] = true,
            Want::Before => {
                let lines = state.lines(with_source);
                let find = |wanted: (u64, Option<usize>)| {
                    let mut all = lines.iter();
                    all.position(|line| place(&state.entries, *line) == wanted)
                };
                let line = top.and_then(|top| find(top).or_else(|| find((top.0, None))));
                if let (Some(line), Some(page)) = (line, self.tool_page(Kind::Disassembly)) {
                    let scroll = &page.scroll;
                    scroll.scroll_to_item_strict(line, ScrollStrategy::Top);
                }
            }
        }
        cx.notify();
    }

    /// The rows on the screen. Close to an end more of them come.
    pub(in crate::workbench) fn saw_instructions(&mut self, seen: &Range<usize>, count: usize) {
        let state = &mut self.debug.disassembly;
        let page = seen.len();
        let went_up = seen.start < state.top;
        let went_down = seen.start > state.top;
        state.top = seen.start;
        if state.asked.is_some() || state.entries.is_empty() || !self.debug.supports_disassembly {
            return;
        }
        if went_up && seen.start < page && !state.is_over[0] {
            self.ask_instructions(Want::Before);
        } else if went_down && seen.end + page > count && !state.is_over[1] {
            self.ask_instructions(Want::After);
        }
    }

    /// Set or remove the breakpoint of the selected instruction.
    pub(super) fn toggle_selected_instruction(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.in_disassembly() {
            return false;
        }
        if let Some(address) = self.selected_instruction() {
            self.toggle_instruction(address, cx);
        }
        true
    }

    pub(in crate::workbench) fn toggle_instruction(
        &mut self,
        address: u64,
        cx: &mut Context<Self>,
    ) {
        let state = &self.debug.disassembly;
        let Some(entry) = state.index(address).map(|at| &state.entries[at]) else {
            return;
        };
        let known = state.address(&entry.reference);
        // Without a known start the address itself has to do.
        let (reference, offset) = match known {
            Some(base) => (&*entry.reference, address.wrapping_sub(base) as i64),
            None => (entry.item.address.as_str(), 0),
        };
        let event = json!({"type":"debug","action":"toggleInstruction","reference":reference,
            "offset":offset,"address":entry.item.address});
        if self.require_trust(cx) {
            self.send(event);
        }
    }

    pub(super) fn open_instruction_point(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut points = self.debug.instructions.iter();
        if let Some(address) = points.find(|p| p.id == id).map(|p| p.address.clone()) {
            self.show_tool(Kind::Disassembly, window, cx);
            self.go_to_instruction(&address, true, window, cx);
        }
    }

    pub(in crate::workbench) fn instruction_menu(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        NativeMenu::new()
            .menu("Toggle Breakpoint", Box::new(Cmd("debug.toggle")))
            .separator()
            .menu("Copy Address", Box::new(Cmd(COPY)))
            .show(position, window, cx);
    }

    /// Open the code of an instruction in an editor.
    pub(in crate::workbench) fn open_instruction_source(
        &mut self,
        path: &Path,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = Pos {
            line: line.saturating_sub(1),
            character: 0,
        };
        self.open_file(path, Some(place), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(step: i64, address: u64, line: Option<usize>) -> Instruction {
        Instruction {
            step,
            address: format!("{address:#x}"),
            text: "nop".into(),
            path: line.map(|_| "a.c".into()),
            line,
            ..Default::default()
        }
    }

    fn addresses(state: &Disassembly) -> Vec<u64> {
        state.entries.iter().map(|entry| entry.address).collect()
    }

    #[test]
    fn new_instructions_take_their_place_and_wrong_ones_are_left_out() {
        let mut state = Disassembly::default();
        let items = vec![item(0, 0x20, None), item(1, 0x24, None)];
        assert!(state.receive("main", Some("0x20"), items));
        assert_eq!(state.address("main"), Some(0x20));
        assert_eq!(state.address("0x99"), Some(0x99));
        assert_eq!(state.address("boot"), None);
        let mut wrong = item(-3, 0, None);
        wrong.address = "-1".into();
        let before = vec![
            wrong,
            item(-2, 0x18, None),
            item(-1, 0x18, None),
            item(0, 0x20, None),
        ];
        assert!(state.receive("main", None, before));
        assert_eq!(addresses(&state), [0x18, 0x20, 0x24]);
        assert!(!state.receive("main", None, vec![item(0, 0x20, None)]));
        assert!(!state.receive("main", None, vec![]));
    }

    #[test]
    fn more_instructions_continue_from_the_ends() {
        let mut state = Disassembly::default();
        assert_eq!(state.ask(Want::After), None);
        let place = Want::Place {
            reference: "main".into(),
            takes_focus: true,
        };
        let event = state.ask(place.clone()).unwrap();
        assert_eq!(
            (&event["first"], &event["count"]),
            (&json!(-200), &json!(400))
        );
        state.receive("main", None, vec![item(-1, 1, None), item(0, 2, None)]);
        let event = state.ask(Want::Before).unwrap();
        assert_eq!(
            (&event["first"], &event["count"]),
            (&json!(-51), &json!(50))
        );
        let event = state.ask(Want::After).unwrap();
        assert_eq!((&event["first"], &event["count"]), (&json!(1), &json!(50)));
        let event = state.ask(place).unwrap();
        assert_eq!(
            (&event["first"], &event["count"]),
            (&json!(-50), &json!(100))
        );
        assert_eq!(event["id"], 4);
    }

    #[test]
    fn code_stands_once_above_its_instructions() {
        let mut state = Disassembly::default();
        let mut long = item(2, 3, Some(5));
        long.end_line = Some(6);
        let items = vec![item(0, 1, Some(4)), item(1, 2, Some(4)), long];
        state.receive("main", None, items);
        let source = |entry, line| Line::Source { entry, line };
        let wanted = [
            source(0, 4),
            Line::Code(0),
            Line::Code(1),
            source(2, 5),
            source(2, 6),
            Line::Code(2),
        ];
        let lines = state.lines(true);
        assert_eq!(lines, wanted);
        assert_eq!(state.line_of(3, &lines), Some(5));
        assert_eq!(state.lines(false).len(), 3);
    }
}
