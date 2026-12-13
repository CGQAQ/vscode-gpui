//! Parse complete merge/diff3/zdiff3 blocks by byte offsets. A damaged
//! delimiter disables automatic acceptance until the user edits it manually.
use anyhow::{Result, bail, ensure};
use std::ops::Range;

#[derive(Debug, Clone)]
pub(in crate::workbench) struct Conflict {
    pub full: Range<usize>,
    current: Range<usize>,
    incoming: Range<usize>,
}

impl Conflict {
    pub fn apply(&self, text: &str, current: bool, incoming: bool) -> String {
        let mut next = text[..self.full.start].to_owned();
        if current {
            next.push_str(&text[self.current.clone()]);
        }
        if incoming {
            next.push_str(&text[self.incoming.clone()]);
        }
        next.push_str(&text[self.full.end..]);
        next
    }
}

pub(in crate::workbench) fn parse(text: &str, size: usize) -> Result<Vec<Conflict>> {
    let mut conflicts = Vec::new();
    let mut start = None;
    let mut base = None;
    let mut separator = None;
    let mut offset = 0;
    let invalid = "Incomplete or nested conflict markers. Finish editing the result manually.";
    for raw in text.split_inclusive('\n') {
        let at = offset;
        offset += raw.len();
        let line = raw.trim_end_matches(['\r', '\n']);
        let Some(&ch @ (b'<' | b'>' | b'=' | b'|')) = line.as_bytes().first() else {
            continue;
        };
        let n = line.bytes().take_while(|&b| b == ch).count();
        if n < size && n < 7 {
            continue;
        }
        if ch == b'=' && start.is_none() && !line[n..].trim().is_empty() {
            continue;
        }
        ensure!(n == size, invalid);
        match ch {
            b'<' if start.is_none() => start = Some((at, offset)),
            b'|' if start.is_some() && base.is_none() && separator.is_none() => base = Some(at),
            b'=' if start.is_some() && separator.is_none() && line[n..].trim().is_empty() => {
                separator = Some((at, offset));
            }
            b'>' if let (Some((first, ours)), Some((middle, theirs))) = (start, separator) => {
                conflicts.push(Conflict {
                    full: first..offset,
                    current: ours..base.unwrap_or(middle),
                    incoming: theirs..at,
                });
                start = None;
                base = None;
                separator = None;
            }
            _ => bail!(invalid),
        }
    }
    ensure!(start.is_none(), invalid);
    Ok(conflicts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiple_blocks_custom_sizes_and_base_are_distinct() {
        let text = "before\n<<<< A\nα\n|||| base\nancestor\n====\nβ\n>>>> B\nbetween\n<<<< A\n====\nγ\n>>>> B";
        let blocks = parse(text, 4).unwrap();
        assert_eq!(blocks.len(), 2);
        let both = blocks[0].apply(text, true, true);
        let remaining = parse(&both, 4).unwrap();
        assert_eq!(
            remaining[0].apply(&both, true, false),
            "before\nα\nβ\nbetween\n"
        );
        assert_eq!(
            remaining[0].apply(&both, false, true),
            "before\nα\nβ\nbetween\nγ\n"
        );
    }

    #[test]
    fn partial_nested_or_mismatched_markers_are_not_a_resolution() {
        for text in [
            "<<<<<<< HEAD\nours",
            "=======\n",
            ">>>>>>> branch",
            "<<<<<<< HEAD\n<<<<<<< HEAD\n=======\n>>>>>>> side\n",
            "<<<<<<< HEAD\n========\n>>>>>>> side",
        ] {
            assert!(parse(text, 7).is_err());
        }
    }
}
