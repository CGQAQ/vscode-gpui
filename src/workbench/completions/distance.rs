//! How far away the same word is, counted in blocks around the cursor. With
//! "editor.suggest.localityBonus" closer words come first.
use super::{
    model::Item,
    place::{byte, is_number},
};
use crate::workbench::auto_indent::Rules;
use std::{
    collections::HashMap,
    ops::Range,
    time::{Duration, Instant},
};

const KEYWORD: u32 = 17;
/// Further away than any block.
const FAR: usize = 2 << 20;
const PATIENCE: Duration = Duration::from_millis(30);

pub struct Around<'a> {
    pub text: &'a str,
    pub caret: usize,
    pub brackets: &'a [[String; 2]],
    /// The part of the word in front of the cursor.
    pub typed: &'a str,
}

impl Around<'_> {
    /// Bytes between and with the brackets around the cursor, from the
    /// closest ones on, and the lines that start with an opening one.
    fn blocks(&self, literal: impl Fn(&Range<usize>) -> bool) -> Vec<Range<usize>> {
        let mut tokens = self.brackets.iter().flatten().collect::<Vec<_>>();
        tokens.sort_by_key(|token| std::cmp::Reverse(token.len()));
        let tokens = tokens.iter().map(|token| regex::escape(token));
        let Ok(pattern) = regex::Regex::new(&tokens.collect::<Vec<_>>().join("|")) else {
            return vec![];
        };
        let pair = |token: &str| {
            let find = |side: usize| self.brackets.iter().position(|pair| pair[side] == token);
            find(0)
                .map(|ix| (ix, true))
                .or(find(1).map(|ix| (ix, false)))
        };
        let start = Instant::now();
        let brackets = pattern
            .find_iter(self.text)
            .take_while(|_| start.elapsed() < PATIENCE)
            .map(|found| found.range())
            .filter(|range| !range.is_empty() && !literal(range));
        let (left, right): (Vec<_>, Vec<_>) = brackets.partition(|range| range.end <= self.caret);
        // Closing brackets that belong to an opening one in front.
        let mut open = vec![0_usize; self.brackets.len()];
        let mut closing = vec![vec![]; self.brackets.len()];
        for range in right.into_iter().filter(|range| range.start >= self.caret) {
            match pair(&self.text[range.clone()]) {
                Some((ix, true)) => open[ix] += 1,
                Some((ix, false)) if open[ix] > 0 => open[ix] -= 1,
                Some((ix, false)) => closing[ix].push(range),
                None => {}
            }
        }
        let mut closed = vec![0_usize; self.brackets.len()];
        let mut blocks = vec![];
        for range in left.into_iter().rev() {
            match pair(&self.text[range.clone()]) {
                Some((ix, false)) => closed[ix] += 1,
                Some((ix, true)) if closed[ix] > 0 => closed[ix] -= 1,
                Some((ix, true)) if !closing[ix].is_empty() => {
                    let end = closing[ix].remove(0);
                    blocks.push(range.end..end.start);
                    blocks.push(range.start..end.end);
                    self.with_heading(range.start..end.end, &mut blocks);
                }
                _ => {}
            }
        }
        blocks
    }

    /// What is in front of a block on its line, or on the line above it.
    fn with_heading(&self, block: Range<usize>, blocks: &mut Vec<Range<usize>>) {
        if !self.text[block.clone()].contains('\n') {
            return;
        }
        let line = |at: usize| self.text[..at].rfind('\n').map_or(0, |ix| ix + 1);
        let first = |from: usize| {
            let rest = &self.text[from..];
            from + rest.len() - rest.trim_start_matches([' ', '\t']).len()
        };
        let start = line(block.start);
        if first(start) != block.start {
            blocks.push(first(start)..block.end);
            blocks.push(start..block.end);
        }
        if start > 0 {
            let above = line(start - 1);
            let text = self.text[above..start - 1].trim_end();
            let indent = first(above) - above;
            if indent == block.start - start && text.trim_start().chars().count() > 1 {
                blocks.push(first(above)..block.end);
                blocks.push(above..block.end);
            }
        }
    }

    pub fn measure(
        &self,
        items: &mut [Item],
        rules: &Rules,
        literal: impl Fn(&Range<usize>) -> bool,
    ) {
        let blocks = self.blocks(literal);
        let Some(near) = blocks.first() else {
            return;
        };
        let mut words = HashMap::<&str, Vec<Range<usize>>>::new();
        let first = self.text[..near.start].rfind('\n').map_or(0, |ix| ix + 1);
        // Like Code - OSS, leave out the last line of the block.
        let last = self.text[..near.end].rfind('\n').unwrap_or(first);
        let mut from = first;
        for whole in self.text[first..last.max(first)].split_inclusive('\n') {
            let line = whole.trim_end_matches(['\r', '\n']);
            for word in rules.words(line) {
                let at = from + byte(line, word.start)..from + byte(line, word.end);
                let word = &self.text[at.clone()];
                if !is_number(word) {
                    words.entry(word).or_default().push(at);
                }
            }
            from += whole.len();
        }
        words.remove(self.typed);
        for item in items {
            item.distance = FAR;
            let Some(places) = words.get(item.data.label.as_str()) else {
                continue;
            };
            if item.data.kind == Some(KEYWORD) {
                continue;
            }
            let after = places.partition_point(|place| place.start < self.caret);
            let best = &places[after.saturating_sub(1)];
            let inside = |block: &&Range<usize>| block.start <= best.start && best.end <= block.end;
            item.distance = blocks.len() - blocks.iter().take_while(inside).count();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        host::Completion,
        workbench::{auto_indent::Languages, completions::model::Model},
    };

    fn pairs() -> Vec<[String; 2]> {
        [["{", "}"], ["(", ")"]]
            .map(|pair| pair.map(String::from))
            .to_vec()
    }

    const TEXT: &str = "function outer(first)\n{\n  second = 1;\n  if (x) {\n    third = 2;\n    \n    last();\n  }\n}\n";

    #[test]
    fn blocks_go_from_the_closest_brackets_to_the_furthest() {
        let brackets = pairs();
        let around = Around {
            text: TEXT,
            caret: TEXT.find("    \n").unwrap() + 4,
            brackets: &brackets,
            typed: "",
        };
        let starts = |block: &Range<usize>| TEXT[block.clone()].split('\n').next().unwrap();
        let blocks = around.blocks(|_| false);
        assert_eq!(
            blocks.iter().map(starts).collect::<Vec<_>>(),
            [
                "",
                "{",
                "if (x) {",
                "  if (x) {",
                "",
                "{",
                "function outer(first)",
                "function outer(first)"
            ]
        );
        // Brackets in a string or comment do not count.
        let inner = [TEXT.find("{\n    third"), TEXT.find("}\n}")];
        let blocks = around.blocks(|range| inner.contains(&Some(range.start)));
        assert_eq!(blocks.len(), 4);
        assert!(TEXT[blocks[0].clone()].contains("second"));
    }

    #[test]
    fn a_word_in_the_same_block_is_closer_than_one_elsewhere() {
        let brackets = pairs();
        let labels = ["second", "third", "last", "unknown"];
        let item = |label: &&str| Completion {
            label: (*label).into(),
            ..Default::default()
        };
        let mut model = Model::new(labels.iter().map(item).collect(), Default::default());
        let rules = Languages::default().get("javascript");
        let caret = TEXT.find("    \n").unwrap() + 4;
        let around = Around {
            text: TEXT,
            caret,
            brackets: &brackets,
            typed: "",
        };
        around.measure(&mut model.items, &rules, |_| false);
        let distances = model
            .items
            .iter()
            .map(|item| item.distance)
            .collect::<Vec<_>>();
        assert_eq!(distances, [FAR, 0, 0, FAR]);
        model.filter("");
        assert_eq!(model.row(0).unwrap().data.label, "third");
        // Without brackets around the cursor every word is as close.
        let outside = Around { caret: 0, ..around };
        model.items[0].distance = 7;
        outside.measure(&mut model.items, &rules, |_| false);
        assert_eq!(model.items[0].distance, 7);
    }
}
