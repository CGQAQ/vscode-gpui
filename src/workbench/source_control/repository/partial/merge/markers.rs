//! Find complete merge/diff3/zdiff3 blocks. A damaged delimiter is an error
//! until the user edits it manually.
use anyhow::{Result, bail, ensure};

/// How many conflicts a text still has.
pub(in crate::workbench) fn count(text: &str, size: usize) -> Result<usize> {
    let mut count = 0;
    let mut start = false;
    let mut base = false;
    let mut separator = false;
    let invalid = "Incomplete or nested conflict markers. Finish editing the result manually.";
    for line in text.lines() {
        let Some(&ch @ (b'<' | b'>' | b'=' | b'|')) = line.as_bytes().first() else {
            continue;
        };
        let n = line.bytes().take_while(|&b| b == ch).count();
        if n < size && n < 7 {
            continue;
        }
        if ch == b'=' && !start && !line[n..].trim().is_empty() {
            continue;
        }
        ensure!(n == size, invalid);
        match ch {
            b'<' if !start => start = true,
            b'|' if start && !base && !separator => base = true,
            b'=' if start && !separator && line[n..].trim().is_empty() => separator = true,
            b'>' if separator => {
                count += 1;
                (start, base, separator) = (false, false, false);
            }
            _ => bail!(invalid),
        }
    }
    ensure!(!start, invalid);
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiple_blocks_custom_sizes_and_base_are_distinct() {
        let text = "before\n<<<< A\nα\n|||| base\nancestor\n====\nβ\n>>>> B\nbetween\n<<<< A\n====\nγ\n>>>> B";
        assert_eq!(count(text, 4).unwrap(), 2);
        assert_eq!(count(&text.replace('\n', "\r\n"), 4).unwrap(), 2);
        assert_eq!(count(text, 7).unwrap(), 0);
        assert_eq!(count("before\nTitle\n=====\n", 7).unwrap(), 0);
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
            assert!(count(text, 7).is_err());
        }
    }
}
