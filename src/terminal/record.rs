//! Records what happens in a terminal, to look into a fault or to replay it.
use super::*;
use std::time::Instant;

/// What happened, in the form that VS Code uses.
pub struct Record {
    events: Vec<Value>,
    last: Instant,
    /// The first bytes of a letter whose end is still to come.
    rest: Vec<u8>,
    /// An extension or a command sends the next text.
    sent: bool,
    prompt: String,
}

/// Up to where the bytes are whole letters.
fn whole(bytes: &[u8]) -> usize {
    let begins = |byte: &u8| byte & 0xc0 != 0x80;
    let Some(at) = bytes.iter().rposition(begins) else {
        return bytes.len();
    };
    let len = match bytes[at] {
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    };
    if at + len > bytes.len() {
        at
    } else {
        bytes.len()
    }
}

impl Record {
    fn new() -> Self {
        Self {
            events: vec![],
            last: Instant::now(),
            rest: vec![],
            sent: false,
            prompt: String::new(),
        }
    }

    fn add(&mut self, event: Value) {
        self.events.push(event);
        self.last = Instant::now();
    }

    pub(super) fn output(&mut self, bytes: &[u8]) {
        self.rest.extend_from_slice(bytes);
        let bytes: Vec<u8> = self.rest.drain(..whole(&self.rest)).collect();
        if !bytes.is_empty() {
            let text = String::from_utf8_lossy(&bytes);
            self.add(json!({ "type": "output", "data": text }));
        }
    }

    pub(super) fn typed(&mut self, text: &str) {
        let kind = match std::mem::take(&mut self.sent) {
            true => "sendText",
            false => "input",
        };
        self.add(json!({ "type": kind, "data": text }));
    }

    pub(super) fn resized(&mut self, rows: u16, cols: u16) {
        self.add(json!({ "type": "resize", "cols": cols, "rows": rows }));
    }

    pub fn command(&mut self, id: &str) {
        self.add(json!({ "type": "command", "id": id }));
    }

    /// What is typed at the prompt, with a bar for the cursor.
    fn prompt(&mut self, text: String) {
        if self.prompt != text {
            self.add(json!({ "type": "promptInputChange", "data": text }));
            self.prompt = text;
        }
    }

    pub fn idle(&self) -> std::time::Duration {
        self.last.elapsed()
    }

    pub fn text(&self) -> String {
        serde_json::to_string_pretty(&self.events).unwrap_or_default()
    }
}

/// Shared with the workbench, which ends the recording.
pub type Recording = Arc<Mutex<Record>>;

impl Terminal {
    pub fn record(&mut self) -> Recording {
        let mut record = Record::new();
        let (rows, cols) = self.buffer().screen().size();
        record.resized(rows, cols);
        let record = Arc::new(Mutex::new(record));
        self.buffer().record = Some(record.clone());
        record
    }

    pub fn end_record(&self) {
        self.buffer().record = None;
    }

    pub(super) fn sends(&self) {
        if let Some(record) = &self.buffer().record {
            record.lock().unwrap().sent = true;
        }
    }

    pub(super) fn record_prompt(&self) {
        let buffer = self.buffer();
        if let Some(record) = &buffer.record
            && let Some(line) = buffer.callbacks().prompt.line(buffer.screen())
        {
            record.lock().unwrap().prompt(line.with_cursor());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_stay_whole_when_their_bytes_come_apart() {
        let mut record = Record::new();
        let text = "a€😀".as_bytes();
        record.output(&text[..2]);
        record.output(&text[2..6]);
        record.output(&text[6..]);
        let said: Vec<_> = record.events.iter().map(|event| &event["data"]).collect();
        assert_eq!(said, ["a", "€", "😀"]);
        // Bytes that are no text don't wait forever.
        record.output(b"\xff");
        assert_eq!(record.events.len(), 4);
        assert_eq!(whole(b"\x80\x80"), 2);
    }

    #[test]
    fn events_tell_who_wrote_and_what_changed() {
        let mut record = Record::new();
        record.resized(5, 80);
        record.typed("l");
        record.sent = true;
        record.typed("ls\r");
        record.typed("x");
        for text in ["l|", "l|", "ls|"] {
            record.prompt(text.into());
        }
        record.command("workbench.action.terminal.clear");
        assert_eq!(
            serde_json::from_str::<Value>(&record.text()).unwrap(),
            json!([
                { "type": "resize", "cols": 80, "rows": 5 },
                { "type": "input", "data": "l" },
                { "type": "sendText", "data": "ls\r" },
                { "type": "input", "data": "x" },
                { "type": "promptInputChange", "data": "l|" },
                { "type": "promptInputChange", "data": "ls|" },
                { "type": "command", "id": "workbench.action.terminal.clear" },
            ])
        );
    }
}
