//! Messages that a program wants to show outside of its terminal. They come
//! with the sequence `OSC 99` of the terminal kitty.
use super::*;
use std::{collections::BTreeMap, time::Duration};

/// What one message can have, in bytes. A program can send it in pieces.
const MOST: usize = 64 * 1024;
/// So many messages can wait for their next piece.
const WAITING: usize = 32;

/// When a message is worth a look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum When {
    #[default]
    Always,
    /// The user is in another window.
    Unfocused,
    /// And the terminal cannot be seen.
    Invisible,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    /// The name that the program gave it.
    pub id: Option<String>,
    title: String,
    body: String,
    buttons: String,
    /// A click on it shows the terminal.
    pub focus: bool,
    /// The program wants to know about a click, and about the end.
    pub report: bool,
    pub reports_end: bool,
    /// 0 is for the list only, 2 is a warning that always shows.
    pub urgency: Option<i64>,
    /// It goes away after this time.
    pub lasts: Option<Duration>,
    pub when: When,
}

impl Message {
    fn new(id: Option<String>) -> Self {
        Self {
            id,
            title: String::new(),
            body: String::new(),
            buttons: String::new(),
            focus: true,
            report: false,
            reports_end: false,
            urgency: None,
            lasts: None,
            when: When::Always,
        }
    }

    /// What there is to read, if there is anything.
    pub fn text(&self) -> Option<String> {
        let (title, body) = (without_links(&self.title), without_links(&self.body));
        match (title.trim().is_empty(), body.trim().is_empty()) {
            (false, false) => Some(format!("{title}: {body}")),
            (false, true) => Some(title),
            (true, false) => Some(body),
            (true, true) => None,
        }
    }

    /// The buttons with their numbers, which count empty ones too.
    pub fn buttons(&self) -> Vec<(usize, String)> {
        let labels = self.buttons.split('\u{2028}').zip(1..);
        let named = labels.filter(|(label, _)| !label.is_empty());
        named
            .map(|(label, number)| (number, label.to_owned()))
            .collect()
    }

    fn set(&mut self, facts: &Facts) {
        if let Some(actions) = facts.last("a") {
            (self.focus, self.report) = (true, false);
            for action in actions.split(',') {
                match action {
                    "focus" => self.focus = true,
                    "-focus" => self.focus = false,
                    "report" => self.report = true,
                    "-report" => self.report = false,
                    _ => {}
                }
            }
        }
        if let Some(end) = facts.last("c") {
            self.reports_end = end == "1";
        }
        if let Some(urgency) = facts.last("u").and_then(whole) {
            self.urgency = Some(urgency);
        }
        if let Some(lasts) = facts.last("w").and_then(whole) {
            let lasts = u64::try_from(lasts).ok().filter(|time| *time > 0);
            self.lasts = lasts.map(Duration::from_millis);
        }
        match facts.last("o") {
            Some("always") => self.when = When::Always,
            Some("unfocused") => self.when = When::Unfocused,
            Some("invisible") => self.when = When::Invisible,
            _ => {}
        }
    }

    /// The program hears that someone chose the message or a button of it.
    pub fn chosen(&self, button: Option<usize>) -> String {
        let button = button.map_or(String::new(), |number| number.to_string());
        report(&self.id, "", &button)
    }

    pub fn ended(&self) -> String {
        report(&self.id, ":p=close", "")
    }
}

fn report(id: &Option<String>, about: &str, text: &str) -> String {
    let id = id.as_deref().unwrap_or("0");
    format!("\x1b]99;i={id}{about};{text}\x1b\\")
}

/// A link in Markdown keeps its words. The rest can become another link, so
/// look again until there is none.
fn without_links(text: &str) -> String {
    static LINK: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\[([^\]]+)\]\(([^)]+)\)").unwrap());
    let mut text = text.to_owned();
    loop {
        let next = LINK.replace_all(&text, "$1").into_owned();
        if next == text {
            return text;
        }
        text = next;
    }
}

/// The number at the start of a text.
fn whole(text: &str) -> Option<i64> {
    let text = text.trim_start();
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let digits = digits.len()
        - digits
            .trim_start_matches(|ch: char| ch.is_ascii_digit())
            .len();
    let sign = text.len() - text.strip_prefix(['-', '+']).unwrap_or(text).len();
    text[..sign + digits].parse().ok()
}

/// `key=value` pairs. A key can come more than once.
struct Facts<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Facts<'a> {
    fn read(text: &'a str) -> Self {
        let pairs = text.split(':').filter_map(|pair| pair.split_once('='));
        Self(pairs.filter(|(key, _)| !key.is_empty()).collect())
    }

    fn first(&self, key: &str) -> Option<&'a str> {
        let mut own = self.0.iter().filter(|(own, _)| *own == key);
        own.next().map(|(_, value)| *value)
    }

    fn last(&self, key: &str) -> Option<&'a str> {
        let mut own = self.0.iter().rev().filter(|(own, _)| *own == key);
        own.next().map(|(_, value)| *value)
    }
}

/// What the workbench has to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Show(Box<Message>),
    Close(String),
}

#[derive(Default)]
pub(super) struct Notes {
    pub on: bool,
    /// They wait for more.
    parts: BTreeMap<String, Message>,
    news: Vec<Note>,
    /// The names of those that can be seen now.
    pub shown: Vec<String>,
}

impl Notes {
    /// Take a report of a program, and maybe answer it.
    pub fn osc(&mut self, params: &[&[u8]]) -> Option<String> {
        let [b"99", facts, text @ ..] = params else {
            return None;
        };
        if !self.on {
            return None;
        }
        let facts = String::from_utf8_lossy(facts);
        let facts = Facts::read(&facts);
        let id = facts.first("i").unwrap_or_default();
        let id = id
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric() || "_-+.".contains(*ch));
        let id = Some(id.collect::<String>()).filter(|id| !id.is_empty());
        let kind = facts.last("p").filter(|kind| !kind.is_empty());
        let kind = kind.unwrap_or("title");
        match kind {
            "?" => {
                let about = ":p=?:a=report,focus:c=1:o=always,unfocused,invisible\
                    :p=title,body,buttons,close,alive,?:u=0,1,2:w=1";
                return Some(report(&id, about, ""));
            }
            "alive" => return Some(report(&id, ":p=alive", &self.shown.join(","))),
            "close" => {
                if let Some(id) = id {
                    self.parts.remove(&id);
                    self.news.push(Note::Close(id));
                }
                return None;
            }
            _ => {}
        }
        let key = id.clone().unwrap_or_default();
        if self.parts.len() >= WAITING && !self.parts.contains_key(&key) {
            return None;
        }
        let part = self.parts.entry(key.clone());
        let message = part.or_insert_with(|| Message::new(id));
        message.set(&facts);
        let text = text.join(&b';');
        let text = match facts.first("e") {
            Some("1") => decoded(&text),
            _ => String::from_utf8_lossy(&text).into_owned(),
        };
        let place = match kind {
            "title" => &mut message.title,
            "body" => &mut message.body,
            "buttons" => &mut message.buttons,
            _ => return None,
        };
        if place.len() + text.len() <= MOST {
            place.push_str(&text);
        }
        if facts.first("d") != Some("0")
            && message.text().is_some()
            && let Some(message) = self.parts.remove(&key)
        {
            self.news.push(Note::Show(Box::new(message)));
        }
        None
    }
}

/// Text in base64, with or without the signs at its end.
fn decoded(text: &[u8]) -> String {
    use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
    let text = text.strip_suffix(b"=").unwrap_or(text);
    let text = text.strip_suffix(b"=").unwrap_or(text);
    let bytes = STANDARD_NO_PAD.decode(text).unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

impl Terminal {
    /// Tell the workbench what programs want to show.
    pub(super) fn pass_notes(&mut self, cx: &mut Context<Self>) {
        let news = std::mem::take(&mut self.buffer().notes().news);
        for note in news {
            cx.emit(Wish::Note(note));
        }
    }

    /// Whether a message with this name can be seen now.
    pub fn note_shows(&self, id: &str, shows: bool) {
        let mut buffer = self.buffer();
        let shown = &mut buffer.notes().shown;
        shown.retain(|own| own != id);
        if shows {
            shown.push(id.to_owned());
        }
    }

    /// Answer the program. Nobody typed this.
    pub fn answer_note(&mut self, text: String, cx: &mut Context<Self>) {
        self.tell(text, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes() -> Notes {
        Notes {
            on: true,
            ..Default::default()
        }
    }

    fn send(notes: &mut Notes, text: &str) -> Option<String> {
        let params: Vec<_> = text.split(';').map(str::as_bytes).collect();
        notes.osc(&[&[&b"99"[..]], &params[..]].concat())
    }

    fn message(notes: &mut Notes) -> Message {
        match notes.news.pop() {
            Some(Note::Show(message)) => *message,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_message_can_come_in_pieces() {
        let mut notes = notes();
        for text in [
            "i=a/1:d=0;Hello ",
            "i=a1:d=0:p=body;one; two",
            "i=a1:d=0:p=buttons;Yes\u{2028}\u{2028}No",
        ] {
            assert_eq!(send(&mut notes, text), None);
            assert!(notes.news.is_empty());
        }
        send(&mut notes, "i=a1:e=1:u=2:w=1500:o=unfocused;d29ybGQ=");
        let shown = message(&mut notes);
        assert_eq!(shown.id.as_deref(), Some("a1"));
        assert_eq!(shown.text().unwrap(), "Hello world: one; two");
        let buttons = [(1, "Yes".to_owned()), (3, "No".to_owned())];
        assert_eq!(shown.buttons(), buttons);
        assert_eq!((shown.urgency, shown.when), (Some(2), When::Unfocused));
        assert_eq!(shown.lasts, Some(Duration::from_millis(1500)));
        assert!(notes.parts.is_empty());
        // One without a text waits for it.
        send(&mut notes, "p=body; ");
        assert!(notes.news.is_empty());
        send(&mut notes, ";Now");
        assert_eq!(message(&mut notes).text().unwrap(), "Now");
    }

    #[test]
    fn programs_say_what_they_want_to_hear() {
        let mut notes = notes();
        let mut read = |facts: &str| {
            send(&mut notes, &format!("{facts};text"));
            let read = message(&mut notes);
            (read.focus, read.report, read.reports_end)
        };
        assert_eq!(read(""), (true, false, false));
        assert_eq!(read("a=report"), (true, true, false));
        assert_eq!(read("a=report,-focus:c=1"), (false, true, true));
        assert_eq!(read("a=report:a=-focus:c=1:c=0"), (false, false, false));
        let mut message = Message::new(None);
        assert_eq!(message.chosen(None), "\x1b]99;i=0;\x1b\\");
        message.id = Some("x".into());
        assert_eq!(message.chosen(Some(2)), "\x1b]99;i=x;2\x1b\\");
        assert_eq!(message.ended(), "\x1b]99;i=x:p=close;\x1b\\");
    }

    #[test]
    fn questions_get_an_answer() {
        let mut notes = notes();
        let answer = send(&mut notes, "i=q:p=?;").unwrap();
        assert!(answer.starts_with("\x1b]99;i=q:p=?:a=report,focus:c=1:o="));
        assert!(answer.ends_with(":p=title,body,buttons,close,alive,?:u=0,1,2:w=1;\x1b\\"));
        notes.shown = vec!["a".into(), "b".into()];
        let answer = send(&mut notes, "p=alive;").unwrap();
        assert_eq!(answer, "\x1b]99;i=0:p=alive;a,b\x1b\\");
        send(&mut notes, "i=a:p=close;");
        assert_eq!(notes.news.pop(), Some(Note::Close("a".into())));
        notes.on = false;
        assert_eq!(send(&mut notes, "i=q:p=?;"), None);
        send(&mut notes, ";text");
        assert!(notes.news.is_empty());
    }

    #[test]
    fn a_message_has_no_links() {
        for (text, shown) in [
            ("[a](https://b.example) c", "a c"),
            ("[[ ](http://z)label](command:x)", " label"),
            ("[a] (b)", "[a] (b)"),
        ] {
            assert_eq!(without_links(text), shown);
        }
        for (text, number) in [
            ("12ms", Some(12)),
            (" -1", Some(-1)),
            ("x", None),
            ("-", None),
        ] {
            assert_eq!(whole(text), number);
        }
    }
}
