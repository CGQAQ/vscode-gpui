//! Output of a task. Very long output loses its beginning, but tests still
//! find their part by the position in all that was written.
use std::ops::Range;

const KEPT: usize = 1 << 20;

#[derive(Default)]
pub(super) struct Log {
    text: String,
    dropped: usize,
}

impl Log {
    pub fn push(&mut self, text: &str) {
        self.text.push_str(text);
        // Not for each line that comes: that would copy all of it each time.
        if self.text.len() > KEPT + KEPT / 4 {
            let from = self.text.ceil_char_boundary(self.text.len() - KEPT);
            let line = self.text[from..].find('\n').map_or(0, |at| at + 1);
            self.text.drain(..from + line);
            self.dropped += from + line;
        }
    }

    pub fn end(&self) -> usize {
        self.dropped + self.text.len()
    }

    pub fn part(&self, range: &Range<usize>) -> &str {
        let at = |byte: usize| {
            let own = byte.saturating_sub(self.dropped).min(self.text.len());
            self.text.floor_char_boundary(own)
        };
        &self.text[at(range.start)..at(range.end)]
    }

    pub fn since(&self, start: usize) -> &str {
        self.part(&(start..self.end()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_log_keeps_its_end_and_the_positions() {
        let mut log = Log::default();
        log.push("first\n");
        log.push("sécond\n");
        assert_eq!(log.part(&(0..6)), "first\n");
        assert_eq!(log.since(6), "sécond\n");
        let line = "x".repeat(1023) + "\n";
        for _ in 0..2000 {
            log.push(&line);
        }
        let end = log.end();
        assert_eq!(end, 6 + 8 + 2000 * 1024);
        log.push("last\n");
        assert_eq!(log.since(end), "last\n");
        assert_eq!(log.part(&(end..end + 4)), "last");
        // What a test wrote at first is gone.
        assert_eq!(log.part(&(0..6)), "");
        let kept = log.since(0);
        assert!(kept.len() >= KEPT && kept.len() <= KEPT + KEPT / 4 + 1024);
        assert!(kept.starts_with('x') && kept.lines().next().unwrap().len() == 1023);
    }
}
