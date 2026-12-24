//! The reports of the shell integration in what a shell writes. The extension
//! host always hears of commands, but gets the output only while an extension
//! wants it.

const START: &[u8] = b"\x1b]633;";
/// A longer report is none.
const MOST: usize = 64 * 1024;
const ESCAPE: u8 = 0x1b;
const BELL: u8 = 0x07;

#[derive(Default)]
pub(super) struct Frames {
    /// The beginning of a report whose rest did not come yet.
    part: Vec<u8>,
}

impl Frames {
    /// What the host gets of these bytes: all of them, or only the reports.
    pub fn pick(&mut self, data: &[u8], all: bool) -> Vec<u8> {
        if all {
            let mut whole = std::mem::take(&mut self.part);
            whole.extend_from_slice(data);
            return whole;
        }
        let mut told = vec![];
        let mut rest = data;
        while let Some((&byte, next)) = rest.split_first() {
            if self.part.is_empty() {
                let Some(at) = rest.iter().position(|byte| *byte == ESCAPE) else {
                    break;
                };
                self.part.push(ESCAPE);
                rest = &rest[at + 1..];
                continue;
            }
            rest = next;
            self.add(byte, &mut told);
        }
        told
    }

    fn add(&mut self, byte: u8, told: &mut Vec<u8>) {
        let len = self.part.len();
        if len < START.len() {
            if byte == START[len] {
                self.part.push(byte);
            } else {
                self.begin(byte);
            }
        } else if len > START.len() && self.part[len - 1] == ESCAPE {
            // A report can also end with an escape and a backslash.
            if byte == b'\\' {
                self.part[len - 1] = BELL;
                told.append(&mut self.part);
            } else {
                self.part = vec![ESCAPE];
                self.add(byte, told);
            }
        } else if len >= MOST {
            self.begin(byte);
        } else {
            self.part.push(byte);
            if byte == BELL {
                told.append(&mut self.part);
            }
        }
    }

    fn begin(&mut self, byte: u8) {
        self.part.clear();
        if byte == ESCAPE {
            self.part.push(byte);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reports_are_told_in_any_pieces() {
        let text = b"a\x1b[1mb\x1b]633;A\x07$ \x1b]633;B\x07\x1b]0;title\x07\x1b\x1b]633;C\x1b\\ls\x1b]633;D;1\x07";
        let told = b"\x1b]633;A\x07\x1b]633;B\x07\x1b]633;C\x07\x1b]633;D;1\x07";
        for size in [1, 2, 3, 7, text.len()] {
            let mut frames = Frames::default();
            let parts = text.chunks(size).map(|part| frames.pick(part, false));
            assert_eq!(parts.collect::<Vec<_>>().concat(), told, "{size}");
        }
    }

    #[test]
    fn a_report_that_began_goes_on_when_all_is_wanted() {
        let mut frames = Frames::default();
        assert!(frames.pick(b"secret\x1b]633;P;Cw", false).is_empty());
        assert_eq!(
            frames.pick(b"d=/a\x07out", true),
            b"\x1b]633;P;Cwd=/a\x07out"
        );
        assert_eq!(frames.pick(b"plain", true), b"plain");
        assert!(frames.pick(b"plain", false).is_empty());
    }

    #[test]
    fn a_report_without_an_end_is_given_up() {
        let mut frames = Frames::default();
        frames.pick(START, false);
        assert!(frames.pick(&vec![b'x'; 2 * MOST], false).is_empty());
        assert!(frames.part.len() <= MOST);
        assert!(frames.pick(b"\x1b[0m", false).is_empty());
        assert_eq!(frames.pick(b"\x1b]633;C\x07", false), b"\x1b]633;C\x07");
    }
}
