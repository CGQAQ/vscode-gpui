//! What functions of VS Code return, compared with those of the app. The tests
//! are beside the functions. `node scripts/conform-functions.mjs matching`
//! writes the examples.
use super::quick_access::fuzzy::Marks;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::fmt::Debug;

pub fn examples<T: DeserializeOwned>(name: &str) -> Vec<T> {
    let all: Value = serde_json::from_str(include_str!("conform/matching.json")).unwrap();
    serde_json::from_value(all[name].clone()).unwrap()
}

/// Fails with the first examples that differ.
pub fn same<T: PartialEq + Debug>(rows: impl Iterator<Item = (String, T, T)>) {
    let (mut count, mut other) = (0, vec![]);
    for (about, own, expected) in rows {
        count += 1;
        if own != expected {
            other.push(format!("{about}\n   own: {own:?}\n  code: {expected:?}"));
        }
    }
    let first = other.iter().take(12).cloned().collect::<Vec<_>>();
    assert!(
        count > 0 && other.is_empty(),
        "{} of {count} differ\n{}",
        other.len(),
        first.join("\n")
    );
}

/// Marks in bytes as pairs of UTF-16 places, as VS Code has them.
pub fn places(text: &str, marks: &Marks) -> Vec<(usize, usize)> {
    let at = |byte: usize| crate::document::units(&text[..byte]);
    let mut places: Vec<(usize, usize)> = vec![];
    for mark in marks {
        match places.last_mut() {
            Some(last) if last.1 == at(mark.start) => last.1 = at(mark.end),
            _ => places.push((at(mark.start), at(mark.end))),
        }
    }
    places
}

type Spans = Vec<(usize, usize)>;

#[test]
fn typed_text_finds_the_same_commands() {
    let rows = examples::<(String, String, Option<Spans>)>("words").into_iter();
    same(rows.map(|(typed, text, expected)| {
        let own = super::quick_access::fuzzy::words(&typed, &text);
        let own = own.map(|marks| places(&text, &marks));
        (format!("{typed:?} in {text:?}"), own, expected)
    }));
}

#[test]
fn typed_text_finds_the_same_rows() {
    type Row = (String, String, Option<Spans>, Option<Spans>);
    let rows = examples::<Row>("texts").into_iter();
    same(rows.map(|(typed, text, whole, loose)| {
        let own = super::quick_input::matching::Query::new(&typed).marks(&text);
        let other = super::quick_input::matching::Query::new(&typed).loose(&text);
        let spans = |marks: Option<Marks>| marks.map(|marks| places(&text, &marks));
        let about = format!("{typed:?} in {text:?}");
        (about, (spans(own), spans(other)), (whole, loose))
    }));
}

#[test]
fn rows_come_in_the_same_order() {
    type Row = (String, Vec<(String, String)>, Vec<usize>);
    let rows = examples::<Row>("picks").into_iter();
    same(rows.map(|(typed, rows, expected)| {
        let query = super::quick_input::matching::Query::new(&typed);
        let fits = |ix: &usize| {
            let (name, detail) = &rows[*ix];
            query.marks(name).is_some() || query.marks(detail).is_some()
        };
        let mut own: Vec<_> = (0..rows.len()).filter(fits).collect();
        own.sort_by_cached_key(|ix| {
            let name = Some(rows[*ix].0.as_str());
            query.rank(name.filter(|name| query.marks(name).is_some()))
        });
        (format!("{typed:?} in {rows:?}"), own, expected)
    }));
}

fn symbol(name: &str, kind: u32, container: Option<String>) -> crate::host::Symbol {
    serde_json::from_value(serde_json::json!({
        "name": name, "kind": kind, "container": container,
        "start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0},
    }))
    .unwrap()
}

#[test]
fn symbols_of_a_file_are_found_as_in_vs_code() {
    #[derive(Debug, PartialEq, serde::Deserialize)]
    #[serde(untagged)]
    enum Line {
        Group(String),
        Symbol(usize, Spans, Spans),
    }
    type Row = (String, Vec<(String, u32, Option<String>)>, Vec<Line>);
    let rows = examples::<Row>("inFile").into_iter();
    same(rows.map(|(typed, symbols, expected)| {
        let about = format!("{typed:?} in {symbols:?}");
        let symbols = symbols
            .into_iter()
            .map(|(name, kind, text)| symbol(&name, kind, text));
        let symbols: Vec<_> = symbols.collect();
        let mut own = vec![];
        for row in super::symbols::sought::rows(&symbols, typed.trim(), true) {
            own.extend(row.group.map(|group| Line::Group(group.to_string())));
            let marks = places(&row.title, &row.marks);
            own.push(Line::Symbol(
                row.index,
                marks,
                places(&row.detail, &row.detail_marks),
            ));
        }
        (about, own, expected)
    }));
}

#[test]
fn symbols_of_a_folder_are_found_as_in_vs_code() {
    type Symbol = (String, u32, Option<String>, String);
    type Row = (String, Vec<Symbol>, Vec<(usize, i32, Spans, Spans)>);
    let rows = examples::<Row>("inFolder").into_iter();
    same(rows.map(|(typed, symbols, mut expected)| {
        // The host has the code of VS Code for their order.
        expected.sort();
        let mut finder = super::symbols::sought::Finder::new(typed.trim());
        let found = symbols
            .iter()
            .enumerate()
            .filter_map(|(ix, (name, _, around, path))| {
                let path = path.replace('/', std::path::MAIN_SEPARATOR_STR);
                let detail = match around {
                    Some(around) => format!("{around} • {path}"),
                    None => path,
                };
                let found = finder.find(name, &detail)?;
                let around = places(&detail, &found.around);
                Some((ix, found.score, places(name, &found.name), around))
            });
        let own = found.collect();
        (format!("{typed:?} in {symbols:?}"), own, expected)
    }));
}

#[test]
fn suggestions_have_the_same_score() {
    use super::completions::score::{Scorer, Word};
    type Row = (String, String, bool, bool, Option<(i32, Vec<usize>)>);
    let mut scorer = Scorer::new(false, false);
    same(
        examples::<Row>("letters")
            .into_iter()
            .map(|(typed, word, weak, graceful, expected)| {
                (scorer.weak, scorer.graceful) = (weak, graceful);
                let own = scorer.score(&Word::new(&typed), 0, &Word::new(&word));
                let own = own.map(|score| (score.value, score.places));
                (
                    format!("{typed:?} in {word:?} {weak} {graceful}"),
                    own,
                    expected,
                )
            }),
    );
}

#[test]
fn files_come_in_the_same_order() {
    use super::quick_access::fuzzy::{Item, Query, best};
    type Row = (String, Vec<String>, Vec<(String, Spans, Spans)>);
    let own = |text: &str| text.replace('\\', std::path::MAIN_SEPARATOR_STR);
    same(
        examples::<Row>("files")
            .into_iter()
            .map(|(typed, paths, expected)| {
                let paths: Vec<_> = paths.iter().map(|path| own(path)).collect();
                let items = paths.iter().map(|path| {
                    let (detail, title) = path
                        .rsplit_once(std::path::MAIN_SEPARATOR)
                        .unwrap_or(("", path));
                    Item {
                        title,
                        detail,
                        path: Some(path),
                    }
                });
                let items: Vec<_> = items.collect();
                let found = best(
                    items.iter().copied(),
                    &Query::new(&typed),
                    true,
                    100,
                    || false,
                );
                let found = found.into_iter().map(|(ix, score)| {
                    let item = items[ix];
                    (
                        paths[ix].clone(),
                        places(item.title, &score.title),
                        places(item.detail, &score.detail),
                    )
                });
                let expected = expected.into_iter().map(|(path, a, mut b)| {
                    // VS Code also marks what is behind the folder, which nobody sees.
                    let path = own(&path);
                    let folder = path
                        .rsplit_once(std::path::MAIN_SEPARATOR)
                        .unwrap_or_default()
                        .0;
                    let end = crate::document::units(folder);
                    b.iter_mut().for_each(|span| span.1 = span.1.min(end));
                    b.retain(|span| span.0 < span.1);
                    (path, a, b)
                });
                (
                    format!("{typed:?} in {paths:?}"),
                    found.collect::<Vec<_>>(),
                    expected.collect(),
                )
            }),
    );
}
