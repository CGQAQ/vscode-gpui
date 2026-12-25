//! What VS Code makes of the same cells. The cases come from
//! `scripts/conform-parts.mjs`.
use super::{Shown, entries::*};
use crate::{document::Pos, host::Symbol};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn all() -> Value {
    serde_json::from_str(include_str!("../cases/outline.json")).unwrap()
}

fn string(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// Spaces and line breaks count as one space.
fn words(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Code without a line of text has no name in VS Code if it has symbols.
fn label(name: &str) -> String {
    match words(name) {
        name if name.is_empty() => "empty cell".into(),
        name => name,
    }
}

/// Cases that end in another way here, with the reason.
fn known() -> BTreeMap<String, String> {
    let known = include_str!("../cases/outline-differences.json");
    serde_json::from_str(known).unwrap()
}

#[test]
fn cells_have_the_headings_of_vs_code() {
    let (all, mut known) = (all(), known());
    let mut wrong = vec![];
    for case in all["cases"].as_array().unwrap() {
        let text = string(&case["text"]);
        let level = level(text).unwrap_or(7);
        let entries = match read(text) {
            Part::Headings(headings) => json!(headings),
            Part::Text(name) => json!([(7, name)]),
            Part::Code(..) => unreachable!(),
        };
        let own = json!({"level": level, "entries": entries});
        let entries = case["entries"].as_array().unwrap().iter();
        let entries: Vec<_> = entries
            .map(|entry| json!([entry[0], words(string(&entry[1]))]))
            .collect();
        let theirs = json!({"level": case["level"], "entries": entries});
        if (own != theirs) != known.remove(text).is_some() {
            wrong.push(format!("{text:?}\n  VS Code {theirs}\n  app     {own}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(known.is_empty(), "Not in the cases: {known:?}");
}

/// The names in a part of a case.
fn labels(part: &Value) -> Value {
    match part {
        Value::String(name) => label(name).into(),
        Value::Array(items) => items.iter().map(labels).collect(),
        _ => part.clone(),
    }
}

/// Symbols as `[name, children…]`, the way a provider gives them.
fn symbols(items: &[Value], depth: usize, into: &mut Vec<Symbol>) {
    for item in items {
        let at = Pos {
            line: 0,
            character: 0,
        };
        into.push(Symbol {
            body: Some((at, at)),
            name: string(&item[0]).into(),
            kind: 11,
            detail: None,
            container: None,
            start: at,
            end: at,
            depth,
            deprecated: false,
        });
        symbols(&item.as_array().unwrap()[1..], depth + 1, into);
    }
}

#[test]
fn outlines_show_what_they_show_in_vs_code() {
    let all = all();
    let mut wrong = vec![];
    for case in all["books"].as_array().unwrap() {
        let parts = case["cells"].as_array().unwrap().iter().map(|cell| {
            let cell = cell.as_array().unwrap();
            match string(&cell[0]) {
                "markdown" => read(string(&cell[1])),
                _ => {
                    let mut found = vec![];
                    symbols(&cell[2..], 0, &mut found);
                    code(string(&cell[1]), found)
                }
            }
        });
        let parts: Vec<_> = parts.collect();
        let entries = entries(parts.iter());
        let on = |name| case["on"].as_array().unwrap().contains(&json!(name));
        let shown = Shown {
            headings_only: on("headings"),
            code: on("code"),
            symbols: on("symbols"),
            code_in_crumbs: on("crumbs"),
        };
        let pane = entries.iter().filter(|entry| !shown.hides(entry.kind));
        let pane: Vec<_> = pane.map(|entry| (entry.depth, &*entry.name)).collect();
        let list = listed(&entries, on("all"));
        let list: Vec<_> = list.iter().map(|entry| &*entry.name).collect();
        // The first entry of the selected cell, with what is around it.
        let focus = case["focus"].as_u64().unwrap() as usize;
        let at = entries.iter().position(|entry| cell_at(entry).0 == focus);
        let at = at.unwrap();
        let mut path = vec![&entries[at]];
        for entry in entries[..at].iter().rev() {
            if entry.depth < path[path.len() - 1].depth {
                path.push(entry);
            }
        }
        let active = path.iter().find(|entry| !shown.hides(entry.kind));
        let crumbs = path.iter().rev();
        let crumbs = crumbs.filter(|entry| !shown.hides_in_crumbs(entry.kind));
        let crumbs: Vec<_> = crumbs.map(|entry| &*entry.name).collect();
        let own = json!({"pane": pane, "list": list, "crumbs": crumbs,
            "active": active.map(|entry| &*entry.name)});
        for (part, own) in own.as_object().unwrap() {
            let theirs = labels(&case[part]);
            if *own != theirs {
                let cells = &case["cells"];
                let on = &case["on"];
                wrong.push(format!(
                    "{cells} {on} {part}\n  VS Code {theirs}\n  app     {own}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
