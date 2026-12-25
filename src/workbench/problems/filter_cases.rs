//! What VS Code shows for the same problems and filters. The cases come from
//! `scripts/conform-parts.mjs`.
use super::{
    filter::{Filter, Text},
    tree::{Row, Tree},
};
use crate::{
    host::{Problem, ProblemCode, RelatedPlace},
    workspace::Project,
};
use serde_json::{Value, json};
use std::path::Path;

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn problem(root: &Path, item: &Value) -> Problem {
    let line = item[2].as_u64().unwrap() as usize - 1;
    let related = item.as_array().unwrap()[6..].iter();
    Problem {
        path: root.join(text(&item[0])),
        severity: text(&item[1]),
        line,
        end_line: line,
        end_character: 8,
        message: text(&item[3]),
        source: item[4].as_str().map(String::from),
        code: item[5].as_str().map(|value| ProblemCode {
            value: value.into(),
            target: None,
        }),
        related: related
            .map(|place| RelatedPlace {
                path: root.join(text(&place[0])),
                message: text(&place[1]),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

/// Places in characters, as JavaScript counts them.
fn marks(line: &str, places: &[std::ops::Range<usize>]) -> Value {
    let units = |at: usize| line[..at].encode_utf16().count();
    let places = places.iter();
    places
        .map(|place| [units(place.start), units(place.end)])
        .collect()
}

/// The rows of the tree: a problem, or a problem with its places.
fn rows(tree: &Tree) -> Vec<Value> {
    let mut rows: Vec<Vec<usize>> = vec![];
    for row in &tree.rows {
        match *row {
            Row::Marker { index, .. } => rows.push(vec![index]),
            Row::Related { place, .. } => rows.last_mut().unwrap().push(place),
            Row::File { .. } | Row::Line { .. } => {}
        }
    }
    let one = |row: Vec<usize>| match row[..] {
        [index] => json!(index),
        _ => json!(row),
    };
    rows.into_iter().map(one).collect()
}

fn marked(text: &Text, name: &str, items: &[Problem], root: &Path) -> Value {
    let Ok(index) = name.parse::<usize>() else {
        let name = root.join(name);
        let name = name.file_name().unwrap().to_str().unwrap();
        return marks(name, &text.in_name(name));
    };
    let problem = &items[index];
    let names = |name: Option<&str>| {
        let name = name.unwrap_or_default();
        json!([marks(name, &text.in_name(name))])
    };
    let lines = problem.message.lines();
    let lines: Vec<_> = lines
        .map(|line| marks(line, &text.in_message(line)))
        .collect();
    let code = problem.code.as_ref().map(|code| code.value.as_str());
    json!([lines, names(problem.source.as_deref()), names(code)])
}

#[test]
fn filters_show_what_they_show_in_vs_code() {
    let all: Value = serde_json::from_str(include_str!("cases.json")).unwrap();
    let root = Path::new("/work");
    let project = Project::single(root.to_owned());
    let items = all["items"].as_array().unwrap().iter();
    let items: Vec<_> = items.map(|item| problem(root, item)).collect();
    let mut wrong = vec![];
    for case in all["cases"].as_array().unwrap() {
        let mut filter = Filter {
            text: text(&case["text"]),
            ..Default::default()
        };
        for kind in case["hidden"].as_array().into_iter().flatten() {
            filter.hidden[kind.as_u64().unwrap() as usize] = true;
        }
        let found = filter.rows(&items, &project, None, |_| false, false);
        let mut tree = Tree::default();
        tree.rebuild(&items, &found, false);
        let mut own = json!({ "rows": rows(&tree) });
        let table = filter.rows(&items, &project, None, |_| false, true);
        own["table"] = json!(table.indices);
        if let Some(expected) = case["marks"].as_object() {
            let text = found.text.as_ref();
            let marked = |name: &String| marked(text.unwrap(), name, &items, root);
            let marks = expected.keys().map(|name| (name.clone(), marked(name)));
            own["marks"] = marks.collect();
        }
        for part in ["rows", "table", "marks"] {
            if own[part] != case[part] {
                let (text, own, theirs) = (&filter.text, &own[part], &case[part]);
                wrong.push(format!("{text:?} {part}: {own}, but {theirs} in VS Code"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
