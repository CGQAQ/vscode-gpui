//! Strings and comments of a language without a parser here. The extension host
//! has a TextMate grammar for many of them.
use super::*;
use std::{future::Future, pin::pin, task::Poll, time::Duration};

/// How long the last brackets stay before a guess takes their place, and how
/// long the answer can still replace the guess.
const PATIENCE: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(12)];

pub type Answer = async_channel::Receiver<Option<Vec<u32>>>;

/// Wait for something, but not longer than a timer.
async fn within<T>(work: impl Future<Output = T>, limit: impl Future<Output = ()>) -> Option<T> {
    let (mut work, mut limit) = (pin!(work), pin!(limit));
    std::future::poll_fn(|cx| match work.as_mut().poll(cx) {
        Poll::Ready(done) => Poll::Ready(Some(done)),
        Poll::Pending => limit.as_mut().poll(cx).map(|()| None),
    })
    .await
}

/// The offsets of parts that the host has as lines and UTF-16 columns. A part
/// that the text does not have is left out.
pub fn offsets(text: &str, items: &[u32]) -> Vec<Range<usize>> {
    let mut found = vec![];
    let mut parts = items.as_chunks::<3>().0.iter().peekable();
    let mut start = 0;
    for (row, line) in text.split_inclusive('\n').enumerate() {
        let mut place = (0, 0);
        // The parts of a line have the order of the text.
        let mut column = |wanted: u32| {
            let (mut at, mut units) = place;
            for letter in line[at..].chars() {
                if units >= wanted || letter == '\n' {
                    break;
                }
                at += letter.len_utf8();
                units += letter.len_utf16() as u32;
            }
            place = (at, units);
            start + at
        };
        while let Some(part) = parts.next_if(|part| part[0] as usize <= row) {
            if part[0] as usize != row {
                continue;
            }
            let range = column(part[1])..column(part[2]);
            if !range.is_empty() {
                found.push(range);
            }
        }
        start += line.len();
    }
    found
}

impl Brackets {
    /// Read a text whose grammar the host has. The first time, a guess shows
    /// something until the answer is there.
    pub(super) fn read_with(
        &mut self,
        owner: WeakEntity<Workbench>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let editor = self.editor.entity_id();
        let (text, languages) = (self.text.clone(), self.languages.clone());
        let mut guesses = self.found.pairs.is_empty();
        cx.spawn(async move |this, cx| {
            let ask = |app: &mut Workbench, _: &mut Context<Workbench>| {
                app.ask_layer(editor, |layers| &mut layers.brackets, None, false)
            };
            let answer: Option<Answer> = owner.update(cx, ask).ok().flatten();
            let clock = cx.background_executor().clone();
            let read = |items: Option<Vec<u32>>| {
                let (text, languages) = (text.clone(), languages.clone());
                clock.spawn(async move {
                    let text = text.to_string();
                    let parts = items.map(|items| offsets(&text, &items));
                    find::find_in(&text, &languages, parts.as_deref()).unwrap_or_default()
                })
            };
            let mut items = None;
            if let Some(answer) = answer {
                let mut answer = pin!(answer.recv());
                for limit in PATIENCE {
                    if guesses {
                        let found = read(None).await;
                        let _ = this.update(cx, |this, cx| this.show_early(found, cx));
                    }
                    if let Some(done) = within(answer.as_mut(), clock.timer(limit)).await {
                        items = done.ok().flatten();
                        break;
                    }
                    guesses = !guesses;
                }
            }
            let found = read(items).await;
            let _ = this.update(cx, |this, cx| this.show(found, cx));
        })
    }

    /// Brackets that others may replace soon.
    fn show_early(&mut self, found: Found, cx: &mut Context<Self>) {
        let (edits, reading) = (self.edits.clone(), self.reading.take());
        self.show(found, cx);
        self.edits = edits;
        self.reading = reading;
    }
}

impl Workbench {
    /// The host has its grammars now, or is gone.
    pub(in crate::workbench) fn read_with_grammars(&mut self, on: bool, cx: &mut Context<Self>) {
        self.layers.brackets.restart(on, self.host.as_ref());
        self.brackets.forget_rules();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_the_host_have_offsets() {
        let text = "a 😀(b)\r\nsecond\n\nlast";
        let at = |items: &[u32]| {
            let found = offsets(text, items);
            found
                .into_iter()
                .map(|part| &text[part])
                .collect::<Vec<_>>()
        };
        assert_eq!(at(&[0, 2, 4, 0, 5, 6, 3, 0, 4]), ["😀", "b", "last"]);
        // Behind the end of a line or of the text.
        assert_eq!(at(&[1, 3, 90, 9, 0, 3]), ["ond"]);
        assert_eq!(at(&[0, 4, 7, 1, 0, 2]), ["(b)", "se"]);
        assert_eq!(at(&[]), Vec::<&str>::new());
    }

    #[test]
    fn brackets_in_parts_of_the_host_have_no_partner() {
        let languages = Languages {
            main: "nut".into(),
            tab_size: 4,
            ..Default::default()
        };
        let text = "(a ')' [ b)";
        let pairs = |parts: Option<&[Range<usize>]>| {
            let found = find::find_in(text, &languages, parts).unwrap();
            let pairs = found.pairs.iter();
            pairs
                .map(|pair| {
                    (
                        pair.open.start,
                        pair.close.as_ref().map(|close| close.start),
                    )
                })
                .collect::<Vec<_>>()
        };
        // The guess takes the quotes for a string.
        assert_eq!(pairs(None), [(0, Some(10)), (7, None)]);
        assert_eq!(pairs(Some(std::slice::from_ref(&(7..8)))), [(0, Some(4))]);
    }
}
