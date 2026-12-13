//! Merge sorted base-relative changes from the two immutable comparison panes.
//! An overlap gives the user a diff3 block, never a guessed winner.
use super::*;
use std::ops::Range;

#[derive(Debug)]
struct Edit {
    side: usize,
    old: Range<usize>,
    new: Range<usize>,
}

fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn marked(out: &mut String, label: &str, body: &str) {
    out.push_str(label);
    out.push('\n');
    out.push_str(body);
    if !body.is_empty() && !body.ends_with('\n') {
        out.push('\n');
    }
}

pub(super) fn merge(base: &str, current: &str, incoming: &str, views: &[Pane]) -> String {
    let original = lines(base);
    let inputs = [lines(current), lines(incoming)];
    let mut edits = vec![];
    for (side, (_, _, view)) in views[1..].iter().enumerate() {
        edits.extend(view.line_changes().into_iter().map(|[a, b, c, d]| Edit {
            side,
            old: a - 1..b - 1,
            new: c - 1..d - 1,
        }));
    }
    // Insertions at the start of a changed range come before its replacement.
    // Same-point insertions are reviewed together.
    edits.sort_by_key(|e| (e.old.start, e.old.end));
    let mut out = String::new();
    let mut at = 0;
    let mut i = 0;
    while i < edits.len() {
        let begin = edits[i].old.start;
        let mut end = edits[i].old.end;
        out.extend(original[at..begin].iter().copied());
        let mut j = i + 1;
        while let Some(next) = edits.get(j) {
            let touching_eof = next.old.start == end
                && end == original.len()
                && edits[i..j].iter().any(|edit| {
                    edit.old.end == end
                        && edit.new.end == inputs[edit.side].len()
                        && !edit.new.is_empty()
                        && !inputs[edit.side][edit.new.end - 1].ends_with('\n')
                });
            if next.old.start >= end && !(begin == end && next.old == edits[i].old) && !touching_eof
            {
                break;
            }
            end = end.max(next.old.end);
            j += 1;
        }
        let base_text = original[begin..end].concat();
        let [left, right] = [0, 1].map(|side| {
            let mut part = String::new();
            let mut pos = begin;
            for edit in edits[i..j].iter().filter(|e| e.side == side) {
                part.extend(original[pos..edit.old.start].iter().copied());
                part.extend(inputs[side][edit.new.clone()].iter().copied());
                pos = edit.old.end;
            }
            part.extend(original[pos..end].iter().copied());
            part
        });
        if left == right || right == base_text {
            out.push_str(&left);
        } else if left == base_text {
            out.push_str(&right);
        } else {
            marked(&mut out, "<<<<<<< Current", &left);
            marked(&mut out, "||||||| Base", &base_text);
            marked(&mut out, "=======", &right);
            out.push_str(">>>>>>> Incoming");
            if end < original.len() || left.ends_with('\n') && right.ends_with('\n') {
                out.push('\n')
            }
        }
        at = end;
        i = j;
    }
    out.extend(original[at..].iter().copied());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plan(base: &str, current: &str, incoming: &str) -> String {
        merge(
            base,
            current,
            incoming,
            &panes(Some(base.into()), current.into(), incoming.into()),
        )
    }
    #[test]
    fn combines_disjoint_edits_without_conflict_or_losing_the_last_line() {
        assert_eq!(plan("a\nb\nc", "A\nb\nc", "a\nB\nc"), "A\nB\nc");
        assert_eq!(
            plan("a\nb\nc\n", "a\nc\n", "a\nb\nc\nextra\n"),
            "a\nc\nextra\n"
        );
        assert_eq!(plan("a\n", "a\nb\n", "A\n"), "A\nb\n");
        assert_eq!(plan("a\n", "one\na\n", "b\n"), "one\nb\n");
        assert_eq!(plan("", "new", "new"), "new");
        assert_eq!(plan("all\n", "", ""), "");
        assert_eq!(plan("a\n", "a\nλ\n", "a\nλ\n"), "a\nλ\n");
    }
    #[test]
    fn competing_insertions_deletions_and_transitive_overlaps_preserve_both_choices() {
        for (base, left, right) in [
            ("", "a\n", "b\n"),
            ("a\nb\nc\nd\ne\n", "A\nb\nC\nd\ne\n", "replacement\nd\ne\n"),
            ("a\nb\n", "a\n", "a\nchanged\n"),
            ("a\n", "a\nx\n", "a\ny\n"),
        ] {
            let draft = plan(base, left, right);
            let list = markers::parse(&draft, 7).unwrap();
            assert_eq!(list.len(), 1, "{draft:?}");
            assert_eq!(list[0].apply(&draft, true, false), left);
            assert_eq!(list[0].apply(&draft, false, true), right);
        }
        let draft = plan("a\n", "one", "a\ntwo\n");
        assert_eq!(markers::parse(&draft, 7).unwrap().len(), 1);
    }
}
