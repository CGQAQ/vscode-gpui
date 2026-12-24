//! The bytes that a value stands for. The user can change them if the
//! debugger can write.
use super::*;
use base64::prelude::*;
use developer::tool::Kind;
use gpui::{Keystroke, ScrollStrategy};
use gpui_kit::component::native_menu::NativeMenu;
use memory_range::number;

pub(in crate::workbench) const VIEW: &str = "workbench.debug.viewlet.action.viewMemory";
/// How many bytes a row has.
pub(in crate::workbench) const WIDTH: usize = 16;
/// How many bytes come at once.
const PAGE: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Want {
    First,
    /// So many bytes before the first one.
    Before(usize),
    After,
    /// The same bytes again.
    Again,
}

#[derive(Default)]
pub(in crate::workbench) struct Memory {
    /// The value or the address that the user asked for.
    pub title: String,
    reference: String,
    /// The address of the reference, once somebody names it.
    address: Option<u64>,
    /// Where the first byte is, from the reference.
    start: i64,
    /// What nobody can read is none.
    pub bytes: Vec<Option<u8>>,
    asked: Option<(u64, Want)>,
    last: u64,
    is_over: [bool; 2],
    /// Something changed while the debugger was asked.
    is_old: bool,
    /// The first row on the screen.
    top: usize,
    anchor: usize,
    head: usize,
    /// The user types letters instead of digits.
    pub in_text: bool,
    digit: Option<u8>,
    pub message: Option<String>,
}

impl Memory {
    fn open(&mut self, title: &str, reference: &str) {
        let address = number(reference);
        // Rows start at round addresses, so that columns mean something.
        let skipped = address.map_or(0, |address| address as usize % WIDTH);
        *self = Self {
            title: title.to_owned(),
            reference: reference.to_owned(),
            address,
            start: -(skipped as i64),
            anchor: skipped,
            head: skipped,
            last: self.last,
            ..Self::default()
        };
    }

    pub(super) fn close(&mut self) {
        *self = Self {
            last: self.last,
            ..Self::default()
        };
    }

    /// No answer comes any more.
    pub(super) fn forget(&mut self) {
        self.asked = None;
        self.is_old = false;
        self.digit = None;
    }

    pub(in crate::workbench) fn is_open(&self) -> bool {
        !self.reference.is_empty()
    }

    /// The address of a byte, or its distance from the reference.
    pub(in crate::workbench) fn place(&self, at: usize) -> u64 {
        let offset = self.start + at as i64;
        match self.address {
            Some(address) => address.wrapping_add_signed(offset),
            None => offset as u64,
        }
    }

    pub(in crate::workbench) fn selected(&self) -> Range<usize> {
        let (from, to) = (self.anchor.min(self.head), self.anchor.max(self.head));
        from..(to + 1).min(self.bytes.len())
    }

    pub(in crate::workbench) fn head(&self) -> usize {
        self.head
    }

    /// The first digit of a byte that the user still types.
    pub(in crate::workbench) fn digit(&self) -> Option<u8> {
        self.digit
    }

    fn ask(&mut self, want: Want) -> Option<Value> {
        if !self.is_open() {
            return None;
        }
        let len = self.bytes.len() as i64;
        let (offset, count) = match want {
            Want::First => (self.start, PAGE),
            Want::Before(count) => (self.start - count as i64, count),
            Want::After => (self.start + len, PAGE),
            Want::Again => (self.start, self.bytes.len()),
        };
        if count == 0 {
            return None;
        }
        self.last += 1;
        self.asked = Some((self.last, want));
        Some(json!({"type":"debug","action":"readMemory","id":self.last,
            "reference":self.reference,"offset":offset,"count":count}))
    }

    /// Take in the answer. Another question can follow from it.
    fn receive(&mut self, want: Want, data: &[u8], unreadable: usize) -> Option<Want> {
        let bytes = data.iter().copied().map(Some);
        match want {
            Want::First if data.is_empty() && self.start < 0 => {
                self.start = 0;
                (self.anchor, self.head) = (0, 0);
                return Some(Want::First);
            }
            Want::First => {
                self.bytes = bytes.collect();
                self.is_over[1] = data.len() < PAGE;
            }
            Want::After => {
                self.bytes.extend(bytes);
                self.is_over[1] = data.len() < PAGE;
            }
            Want::Before(count) if data.len() == count => {
                self.bytes.splice(0..0, bytes);
                self.start -= count as i64;
                self.anchor += count;
                self.head += count;
                self.top += count / WIDTH;
            }
            Want::Before(count) => {
                // The part next to what is there may still be readable.
                let rest = count.saturating_sub(unreadable) / WIDTH * WIDTH;
                if data.is_empty() && unreadable > 0 && rest > 0 {
                    return Some(Want::Before(rest));
                }
                self.is_over[0] = true;
            }
            Want::Again => {
                let len = self.bytes.len();
                self.bytes = bytes.chain(std::iter::repeat(None)).take(len).collect();
            }
        }
        None
    }

    /// Whether a change in the memory touches what is shown.
    fn touches(&self, reference: &str, offset: i64, count: i64) -> bool {
        let (own, other) = if reference == self.reference {
            (Some(self.start), Some(offset))
        } else {
            let start = self.address.map(|a| a as i64 + self.start);
            (start, number(reference).map(|a| a as i64 + offset))
        };
        match (own, other) {
            (Some(own), Some(other)) => {
                other < own + self.bytes.len() as i64 && own < other + count.max(1)
            }
            _ => true,
        }
    }

    /// Where a key leads. Bytes are in rows.
    fn step(&self, key: &str) -> Option<usize> {
        let last = self.bytes.len().checked_sub(1)?;
        let (at, page) = (self.head, 10 * WIDTH);
        Some(match key {
            "left" => at.saturating_sub(1),
            "right" => (at + 1).min(last),
            "up" => at.checked_sub(WIDTH).unwrap_or(at),
            "down" if at + WIDTH <= last => at + WIDTH,
            "down" => at,
            "pageup" => at.checked_sub(page).unwrap_or(at % WIDTH),
            "pagedown" => (at + page).min(last),
            "home" => at / WIDTH * WIDTH,
            "end" => (at / WIDTH * WIDTH + WIDTH - 1).min(last),
            _ => return None,
        })
    }

    /// What typing a character does to the byte: the new byte, if it is complete.
    fn typed(&mut self, letter: char) -> Option<u8> {
        if self.in_text {
            return (letter == ' ' || letter.is_ascii_graphic()).then_some(letter as u8);
        }
        let digit = letter.to_digit(16)? as u8;
        match self.digit.take() {
            Some(first) => Some(first * 16 + digit),
            None => {
                self.digit = Some(digit);
                None
            }
        }
    }
}

/// The selected place as numbers. The lowest byte comes first, as in most
/// computers.
pub(in crate::workbench) fn numbers(bytes: &[Option<u8>]) -> Vec<(&'static str, String)> {
    fn read<const N: usize>(bytes: &[Option<u8>]) -> Option<[u8; N]> {
        let known: Option<Vec<u8>> = bytes.get(..N)?.iter().copied().collect();
        known?.try_into().ok()
    }
    let all = [
        (
            "Int8",
            read(bytes).map(|b| i8::from_le_bytes(b).to_string()),
        ),
        (
            "UInt8",
            read(bytes).map(|b| u8::from_le_bytes(b).to_string()),
        ),
        (
            "Int16",
            read(bytes).map(|b| i16::from_le_bytes(b).to_string()),
        ),
        (
            "UInt16",
            read(bytes).map(|b| u16::from_le_bytes(b).to_string()),
        ),
        (
            "Int32",
            read(bytes).map(|b| i32::from_le_bytes(b).to_string()),
        ),
        (
            "UInt32",
            read(bytes).map(|b| u32::from_le_bytes(b).to_string()),
        ),
        (
            "Int64",
            read(bytes).map(|b| i64::from_le_bytes(b).to_string()),
        ),
        (
            "UInt64",
            read(bytes).map(|b| u64::from_le_bytes(b).to_string()),
        ),
        // This form has an exponent where the number needs one.
        (
            "Float32",
            read(bytes).map(|b| format!("{:?}", f32::from_le_bytes(b))),
        ),
        (
            "Float64",
            read(bytes).map(|b| format!("{:?}", f64::from_le_bytes(b))),
        ),
    ];
    let known = all.into_iter();
    known
        .filter_map(|(name, value)| Some((name, value?)))
        .collect()
}

pub(in crate::workbench) fn letter(byte: Option<u8>) -> char {
    match byte {
        Some(byte @ 0x20..=0x7e) => byte as char,
        Some(_) => '.',
        None => '?',
    }
}

impl Debugger {
    /// The bytes behind the value that was chosen last.
    pub(super) fn chosen_memory(&self) -> Option<(&str, &str)> {
        let row = self.chosen_value(self.last_pane)?;
        let reference = self.memory_of(row.item)?;
        Some((row.item.name.as_str(), reference))
    }

    pub(in crate::workbench) fn memory_of<'a>(&self, item: &'a Variable) -> Option<&'a str> {
        let reference = item.memory.as_deref()?;
        (self.supports_memory && self.status == Status::Paused).then_some(reference)
    }
}

impl Workbench {
    pub(super) fn view_memory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let found = self.debug.chosen_memory();
        if let Some((title, reference)) =
            found.map(|(name, memory)| (name.to_owned(), memory.to_owned()))
        {
            self.debug.memory.open(&title, &reference);
            self.show_tool(Kind::Memory, window, cx);
            self.ask_bytes(Want::First);
        }
    }

    fn ask_bytes(&mut self, want: Want) {
        if self.debug.session_id.is_some()
            && let Some(mut event) = self.debug.memory.ask(want)
        {
            event["sessionId"] = json!(self.debug.session_id);
            self.send(event);
        }
    }

    pub(super) fn receive_memory(
        &mut self,
        (id, offset, address): (u64, i64, Option<&str>),
        data: &str,
        unreadable: i64,
        message: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.debug.memory;
        let Some((_, want)) = state.asked.take_if(|(asked, _)| *asked == id) else {
            return;
        };
        let data = BASE64_STANDARD.decode(data).unwrap_or_default();
        if state.address.is_none()
            && let Some(address) = address.and_then(number)
        {
            state.address = Some(address.wrapping_add_signed(-offset));
        }
        let top = state.top;
        let next = state.receive(want, &data, unreadable.max(0) as usize);
        if want == Want::First || message.is_some() {
            state.message = message;
        }
        let moved = state.top - top;
        let again = std::mem::take(&mut state.is_old).then_some(Want::Again);
        if moved > 0
            && let Some(page) = self.tool_page(Kind::Memory)
        {
            let row = top + moved;
            page.scroll.scroll_to_item_strict(row, ScrollStrategy::Top);
        }
        if let Some(want) = next.or(again) {
            self.ask_bytes(want);
        }
        cx.notify();
    }

    /// Read what is shown again.
    pub(in crate::workbench) fn refresh_memory(&mut self) {
        if self.debug.memory.asked.is_some() {
            self.debug.memory.is_old = true;
        } else if self.debug.supports_memory {
            let is_empty = self.debug.memory.bytes.is_empty();
            self.ask_bytes(if is_empty { Want::First } else { Want::Again });
        }
    }

    pub(super) fn memory_changed(&mut self, reference: &str, offset: i64, count: i64) {
        if self.debug.memory.touches(reference, offset, count) {
            self.refresh_memory();
        }
    }

    /// The rows on the screen. Close to an end more bytes come.
    pub(in crate::workbench) fn saw_memory(&mut self, seen: &Range<usize>, count: usize) {
        let state = &mut self.debug.memory;
        state.top = seen.start;
        if state.asked.is_some() || state.bytes.is_empty() || !self.debug.supports_memory {
            return;
        }
        if seen.end + seen.len() > count && !state.is_over[1] {
            self.ask_bytes(Want::After);
        } else if seen.start == 0 && !state.is_over[0] {
            self.ask_bytes(Want::Before(PAGE));
        }
    }

    pub(in crate::workbench) fn select_byte(
        &mut self,
        at: usize,
        in_text: bool,
        extends: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.debug.memory;
        state.digit = None;
        state.in_text = in_text;
        state.head = at.min(state.bytes.len().saturating_sub(1));
        if !extends {
            state.anchor = state.head;
        }
        let row = state.head / WIDTH;
        if let Some(page) = self.tool_page(Kind::Memory) {
            page.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
            window.focus(&page.focus, cx);
        }
        cx.notify();
    }

    /// Keys of the view. Tells whether it used the key.
    pub(in crate::workbench) fn memory_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let state = &mut self.debug.memory;
        if state.bytes.is_empty() {
            return false;
        }
        let modifiers = key.modifiers;
        let is_plain = !modifiers.control && !modifiers.alt && !modifiers.platform;
        let name = key.key.as_str();
        if modifiers.secondary(cx) && !modifiers.alt && !modifiers.shift && name == "c" {
            self.copy_bytes(cx);
            return true;
        }
        if name == "menu" || name == "f10" && modifiers == gpui::Modifiers::shift() {
            let position = self.tool_page(Kind::Memory).map(|page| {
                let bounds = page.scroll.0.borrow().base_handle.bounds();
                bounds.origin + gpui::point(gpui::px(60.), gpui::px(30.))
            });
            self.memory_menu(position.unwrap_or_default(), window, cx);
            return true;
        }
        if !is_plain {
            return false;
        }
        if let Some(at) = state.step(name) {
            let in_text = state.in_text;
            self.select_byte(at, in_text, modifiers.shift, window, cx);
            return true;
        }
        if name == "escape" {
            let was = state.digit.take().is_some();
            cx.notify();
            return was;
        }
        let mut letters = key.key_char.as_deref().unwrap_or_default().chars();
        let (Some(letter), None) = (letters.next(), letters.next()) else {
            return false;
        };
        if letter.is_control() {
            return false;
        }
        if !self.debug.supports_writes {
            let text = match self.debug.status {
                Status::Paused => "This debugger cannot change the memory.",
                _ => "Pause the program to change its memory.",
            };
            self.message("info", text, cx);
            return true;
        }
        let at = state.head;
        state.anchor = at;
        if let Some(byte) = state.typed(letter) {
            self.write_byte(at, byte);
            let state = &mut self.debug.memory;
            let in_text = state.in_text;
            self.select_byte(at + 1, in_text, false, window, cx);
        }
        cx.notify();
        true
    }

    fn write_byte(&mut self, at: usize, byte: u8) {
        let state = &mut self.debug.memory;
        // The answer reads the bytes again, whatever comes of it.
        state.bytes[at] = Some(byte);
        let event = json!({"type":"debug","action":"writeMemory","reference":state.reference,
            "offset":state.start + at as i64,"data":BASE64_STANDARD.encode([byte]),
            "sessionId":self.debug.session_id});
        self.send(event);
    }

    /// The selected bytes as digits, or as text if the letters are selected.
    fn copy_bytes(&mut self, cx: &mut Context<Self>) {
        let state = &self.debug.memory;
        let bytes = state.bytes[state.selected()].iter();
        let text = if state.in_text {
            bytes.map(|byte| letter(*byte)).collect()
        } else {
            let digits = bytes.map(|byte| byte.map_or("??".into(), |byte| format!("{byte:02x}")));
            digits.collect::<Vec<_>>().join(" ")
        };
        self.copy_text(text, cx);
    }

    pub(in crate::workbench) fn memory_menu(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        NativeMenu::new()
            .menu("Copy", Box::new(MemoryAction::Copy))
            .menu("Copy Address", Box::new(MemoryAction::CopyAddress))
            .separator()
            .menu("Go to Address…", Box::new(MemoryAction::GoTo))
            .show(position, window, cx);
    }

    pub(in crate::workbench) fn memory_action(
        &mut self,
        action: &MemoryAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            MemoryAction::Copy => self.copy_bytes(cx),
            MemoryAction::CopyAddress => {
                let state = &self.debug.memory;
                let text = format!("{:#x}", state.place(state.head));
                self.copy_text(text, cx);
            }
            MemoryAction::GoTo => {
                let texts = ["Enter the address to show", "Address, such as 0x1234"];
                let check = |text: &str| match number(text.trim()) {
                    Some(_) => None,
                    None => Some("The address must be a number, such as 0x1234 or 4660.".into()),
                };
                let done = |app: &mut Self, text: &str, _: &mut Context<Self>| {
                    if let Some(address) = number(text.trim()) {
                        let reference = format!("{address:#x}");
                        app.debug.memory.open(&reference, &reference);
                        app.ask_bytes(Want::First);
                    }
                };
                self.ask_line(texts, None, check, done, window, cx);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) enum MemoryAction {
    Copy,
    CopyAddress,
    GoTo,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(reference: &str, len: usize) -> Memory {
        let mut state = Memory::default();
        state.open("a", reference);
        state.receive(Want::First, &vec![7; len], 0);
        state
    }

    #[test]
    fn rows_start_at_round_addresses_and_grow_at_both_ends() {
        let mut state = Memory::default();
        assert_eq!(state.ask(Want::First), None);
        state.open("a", "0x2004");
        let event = state.ask(Want::First).unwrap();
        assert_eq!(
            (&event["offset"], &event["count"]),
            (&json!(-4), &json!(1024))
        );
        assert_eq!(state.receive(Want::First, &[1; PAGE], 0), None);
        assert_eq!((state.place(0), state.place(state.head)), (0x2000, 0x2004));
        assert_eq!(state.ask(Want::After).unwrap()["offset"], 1020);
        state.receive(Want::After, &[2; 16], PAGE - 16);
        assert_eq!((state.bytes.len(), state.is_over), (1040, [false, true]));
        // Only the last 32 bytes before the first one can be read.
        let next = state.receive(Want::Before(PAGE), &[], PAGE - 32);
        assert_eq!(next, Some(Want::Before(32)));
        assert_eq!(state.receive(Want::Before(32), &[3; 32], 0), None);
        assert_eq!((state.place(0), state.place(state.head)), (0x1fe0, 0x2004));
        state.receive(Want::Again, &[4; 8], 0);
        assert_eq!((state.bytes[7], state.bytes[8]), (Some(4), None));
    }

    #[test]
    fn bytes_that_begin_in_the_middle_of_a_row_are_found() {
        let mut state = Memory::default();
        state.open("a", "0x2004");
        assert_eq!(state.receive(Want::First, &[], PAGE), Some(Want::First));
        assert_eq!((state.start, state.head), (0, 0));
        assert_eq!(state.receive(Want::First, &[], PAGE), None);
        assert!(state.bytes.is_empty());
    }

    #[test]
    fn only_changes_of_these_bytes_count() {
        let state = opened("0x2000", 32);
        assert!(state.touches("0x2000", 31, 1));
        assert!(!state.touches("0x2000", 32, 4));
        assert!(state.touches("0x2010", 0, 4));
        assert!(!state.touches("0x1ff0", 0, 16));
        assert!(state.touches("0x1ff0", 0, 17));
        assert!(state.touches("box", 0, 1));
    }

    #[test]
    fn keys_walk_through_the_bytes() {
        let mut state = opened("0x2000", 40);
        state.head = 17;
        let steps = [
            "left", "right", "up", "down", "home", "end", "pageup", "pagedown", "x",
        ];
        let wanted = [16, 18, 1, 33, 16, 31, 1, 39].map(Some);
        assert_eq!(
            steps[..8]
                .iter()
                .map(|key| state.step(key))
                .collect::<Vec<_>>(),
            wanted
        );
        assert_eq!(state.step(steps[8]), None);
        state.head = 30;
        assert_eq!(state.step("down"), Some(30));
    }

    #[test]
    fn two_digits_or_a_letter_make_a_byte() {
        let mut state = opened("0x2000", 4);
        assert_eq!(state.typed('g'), None);
        assert_eq!((state.typed('4'), state.digit), (None, Some(4)));
        assert_eq!((state.typed('F'), state.digit), (Some(0x4f), None));
        state.in_text = true;
        assert_eq!((state.typed('g'), state.typed('ä')), (Some(b'g'), None));
    }

    #[test]
    fn numbers_need_all_of_their_bytes() {
        let bytes = [0xfe, 0xff, 0xff, 0xff].map(Some);
        let found = numbers(&bytes);
        let find = |name| {
            found
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!((find("Int8"), find("UInt8")), (Some("-2"), Some("254")));
        assert_eq!(
            (find("Int32"), find("UInt32")),
            (Some("-2"), Some("4294967294"))
        );
        assert_eq!((find("Int64"), find("Float64")), (None, None));
        let one = 1.5f32.to_le_bytes().map(Some);
        assert!(numbers(&one).contains(&("Float32", "1.5".into())));
        assert_eq!(numbers(&[None, Some(1)]), []);
    }
}
