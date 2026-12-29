//! Which symbols fit what was typed: their names and, behind a space, what
//! they are in. This follows `gotoSymbolQuickAccess.ts` and
//! `symbolsQuickAccess.ts` of Code - OSS.
use super::super::{
    completions::score::{Scorer, Word},
    picker::Choice,
    quick_access::fuzzy::{self, Marks},
};
use crate::host::Symbol;
use std::cmp::Reverse;

/// In the list of a file, VS Code compares names with an icon in front.
const ICON: &str = "$(symbol-class) ";

/// Compares many symbols with one text.
pub struct Finder {
    empty: bool,
    /// Letters in front of the text that say what kind of list it is.
    skipped: usize,
    whole: Word,
    /// The first word if there are several, and the others.
    name: Option<Word>,
    around: Vec<Word>,
    icon: bool,
    scorer: Scorer,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub score: i32,
    pub name: Marks,
    pub around: Marks,
}

impl Finder {
    /// For the symbols of a folder.
    pub fn new(typed: &str) -> Self {
        let word = |text: &str| Word::new(&fuzzy::cleaned(text));
        let words = typed.split(' ').map(word).filter(|word| word.len() > 0);
        let mut words: Vec<_> = words.collect();
        let name = (words.len() > 1).then(|| words.remove(0));
        Self {
            empty: typed.is_empty(),
            skipped: 0,
            whole: word(typed),
            around: if name.is_some() { words } else { vec![] },
            name,
            icon: false,
            scorer: Scorer::new(true, false),
        }
    }

    /// For the symbols of a file. A colon in front puts them in groups.
    pub fn in_file(typed: &str) -> Self {
        let skipped = usize::from(typed.starts_with(':'));
        Self {
            empty: typed.len() <= skipped,
            skipped,
            icon: true,
            ..Self::new(typed)
        }
    }

    /// How well a symbol fits, if it does. `around` is what it is in.
    pub fn find(&mut self, name: &str, around: &str) -> Option<Found> {
        if self.empty {
            return Some(Found::default());
        }
        let front = match self.icon {
            true => name.len() - name.trim_start().len(),
            false => 0,
        };
        let name = if self.icon { name.trim() } else { name };
        let word = match self.icon {
            true => Word::new(&format!("{ICON}{name}")),
            false => Word::new(name),
        };
        self.scorer.start = if self.icon { ICON.len() } else { 0 };
        let mut fits = |typed: &Word| {
            let score = self.scorer.score(typed, self.skipped, &word)?;
            let mut marks = fuzzy::marks(name, &score.places);
            for mark in &mut marks {
                *mark = mark.start + front..mark.end + front;
            }
            Some((score.value, marks))
        };
        // A name can have several words itself.
        let whole = fits(&self.whole).map(|(score, name)| Found {
            score,
            name,
            around: vec![],
        });
        let (None, Some(first)) = (&whole, &self.name) else {
            return whole;
        };
        let (mut score, name) = fits(first)?;
        self.scorer.start = 0;
        let word = Word::new(around);
        let mut marks = vec![];
        for typed in &self.around {
            let found = self.scorer.score(typed, 0, &word)?;
            score += found.value;
            marks.extend(fuzzy::marks(around, &found.places));
        }
        Some(Found {
            score,
            name,
            around: fuzzy::joined(marks),
        })
    }
}

/// The rows for the symbols of a file, the best first. `sorted` is false for
/// the cells of a notebook, which keep their order.
pub fn rows(symbols: &[Symbol], typed: &str, sorted: bool) -> Vec<Choice> {
    let grouped = typed.starts_with(':');
    let mut finder = Finder::in_file(typed);
    let mut found: Vec<_> = (symbols.iter().enumerate())
        .filter_map(|(index, symbol)| {
            let container = symbol.container.as_deref().unwrap_or("");
            Some((index, symbol, finder.find(&symbol.name, container)?))
        })
        .collect();
    if sorted {
        found.sort_by_key(|(_, _, found)| Reverse(found.score));
    }
    let mut titles = vec![];
    if grouped {
        found.sort_by_key(|(_, symbol, _)| symbol.kinds());
        for part in found.chunk_by(|(_, a, _), (_, b, _)| a.kind == b.kind) {
            titles.push(Some(format!("{} ({})", part[0].1.kinds(), part.len())));
            titles.resize(titles.len() + part.len() - 1, None);
        }
    } else if !found.is_empty() {
        titles.push(Some(format!("symbols ({})", found.len())));
    }
    titles.resize(found.len(), None);
    let rows = found.into_iter().zip(titles);
    rows.map(|((index, symbol, found), title)| {
        let texts = [symbol.container.as_deref(), symbol.detail.as_deref()];
        let texts = texts.into_iter().flatten().filter(|text| !text.is_empty());
        let marks = |marks: Marks| if symbol.deprecated { vec![] } else { marks };
        Choice {
            index,
            glyph: symbol.glyph(),
            title: symbol.name.clone(),
            detail: texts.collect::<Vec<_>>().join(" · "),
            marks: marks(found.name),
            detail_marks: marks(found.around),
            struck: symbol.deprecated,
            group: title.map(Into::into),
            ..Default::default()
        }
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(name: &str, kind: u32, container: &str) -> Symbol {
        let text = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        serde_json::from_value(serde_json::json!({
            "name": name, "kind": kind, "container": text(container),
            "start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0},
        }))
        .unwrap()
    }

    #[test]
    fn symbols_are_found_by_name_and_by_what_they_are_in() {
        let symbols = [
            symbol("openFile", 5, "Editor"),
            symbol("Open File", 11, ""),
            symbol("reopen", 5, "Window"),
            symbol("Editor", 4, ""),
        ];
        let titles = |typed: &str| {
            let rows = rows(&symbols, typed, true);
            rows.iter().map(|row| row.title.clone()).collect::<Vec<_>>()
        };
        assert_eq!(titles("").len(), 4);
        assert_eq!(titles("open"), ["openFile", "Open File", "reopen"]);
        assert_eq!(titles("open file"), ["openFile", "Open File"]);
        assert_eq!(titles("open win"), ["reopen"]);
        assert_eq!(titles("open edit"), ["openFile"]);
        assert_eq!(titles("zz"), [""; 0]);
        let row = &rows(&symbols, "open win", true)[0];
        assert_eq!(
            (row.marks.first(), row.detail_marks.first()),
            (Some(&(2..6)), Some(&(0..3)))
        );
    }

    #[test]
    fn a_colon_puts_symbols_in_groups() {
        let symbols = [
            symbol("b", 11, ""),
            symbol("A", 4, ""),
            symbol("ab", 11, ""),
            symbol("x", 20, ""),
        ];
        let rows = |typed: &str| {
            let rows = rows(&symbols, typed, true);
            let group = |row: &Choice| row.group.as_deref().unwrap_or_default().to_owned();
            let rows = rows
                .iter()
                .map(|row| format!("{}|{}", group(row), row.title));
            rows.collect::<Vec<_>>()
        };
        assert_eq!(rows("b"), ["symbols (2)|b", "|ab"]);
        assert_eq!(rows(":b"), ["functions (2)|b", "|ab"]);
        let all = [
            "classes (1)|A",
            "functions (2)|b",
            "|ab",
            "properties (1)|x",
        ];
        assert_eq!(rows(":"), all);
    }
}
