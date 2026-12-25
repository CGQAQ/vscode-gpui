//! Merges with what VS Code makes of them. `node scripts/conform-parts.mjs
//! merge` writes them.
use super::*;
use serde_json::{Value, json};

fn number(value: &Value) -> usize {
    value.as_u64().unwrap() as usize
}

fn string(value: &Value) -> String {
    value.as_str().unwrap().to_owned()
}

fn states(model: &Model) -> Vec<String> {
    let all = model.states.iter().enumerate();
    all.map(|(ix, state)| {
        let mut name = match state {
            State::Base => "base".into(),
            State::One(side) => ["one", "two"][*side].to_owned(),
            State::Both { first, smart } => {
                format!("both {}{}", first + 1, if *smart { " smart" } else { "" })
            }
            State::Other => "other".into(),
        };
        if !model.done(ix) {
            name += " open";
        }
        name
    })
    .collect()
}

fn block(block: &Block) -> String {
    let pair = |range: &Range<usize>| format!("{},{}", range.start, range.end);
    let mut parts = vec![pair(&block.base)];
    parts.extend(block.sides.iter().map(pair));
    if block.equal {
        parts.push("equal".into());
    } else if block.conflicting() {
        parts.push("conflict".into());
    }
    if block.conflicting() && block.can_combine() {
        parts.push(
            if block.ordered() {
                "ordered"
            } else {
                "combined"
            }
            .into(),
        );
    }
    parts.join(" ")
}

fn step(model: &mut Model, step: &Value) {
    let at = || number(&step["at"]);
    if let Some(side) = step["side"].as_u64() {
        let state = model.states[at()].toggle(side as usize - 1);
        model.set(&[(at(), state)]);
    } else if let Some(first) = step["dumb"].as_u64() {
        let (first, smart) = (first as usize - 1, false);
        model.set(&[(at(), State::Both { first, smart })]);
    } else if let Some(side) = step["all"].as_u64() {
        let all = model.states.iter().enumerate();
        let all = all.map(|(ix, state)| (ix, state.with(side as usize - 1, true, false)));
        model.set(&all.collect::<Vec<_>>());
    } else if step["combined"] == true {
        model.set(&model.combinations());
    } else {
        let (from, to) = (number(&step["type"][0]), number(&step["type"][1]));
        let start = |line| Spot { line, column: 0 };
        let range = model.result.offset(start(from))..model.result.offset(start(to));
        let mut text = model.result.raw().to_owned();
        text.replace_range(range, step["type"][2].as_str().unwrap());
        model.edited(text, false);
        model.compared(compare(&model.base, &model.result, model.advanced));
    }
}

#[test]
fn a_merge_goes_as_in_vs_code() {
    let all: Value = serde_json::from_str(include_str!("cases.json")).unwrap();
    let known = include_str!("differences.json");
    let mut known: HashMap<String, String> = serde_json::from_str(known).unwrap();
    let mut wrong = vec![];
    for case in all["cases"].as_array().unwrap() {
        let name = json!([
            case["base"],
            case["sides"],
            case["open"],
            case["steps"].as_array().map(Vec::len)
        ]);
        let sides = [&case["sides"][0], &case["sides"][1]].map(string);
        let mut model = Model::with(string(&case["base"]), sides, case["legacy"].is_null());
        if let Some(text) = case["open"].as_str() {
            model.open(text.to_owned());
        }
        let blocks: Vec<_> = model.blocks.iter().map(block).collect();
        let mut found = vec![];
        let mut compare = |what: &Value, theirs: Value, own: Value| {
            if theirs != own {
                found.push(format!("{what}\n    VS Code {theirs}\n    app     {own}"));
            }
        };
        compare(&json!("blocks"), case["blocks"].clone(), json!(blocks));
        let mut text = case["start"]["text"].clone();
        let own = |model: &Model| json!([model.result.raw(), states(model)]);
        compare(
            &json!("start"),
            json!([text, case["start"]["states"]]),
            own(&model),
        );
        for next in case["steps"].as_array().unwrap() {
            step(&mut model, next);
            if next["text"].is_string() {
                text = next["text"].clone();
            }
            let mut what = next.clone();
            what.as_object_mut()
                .unwrap()
                .retain(|key, _| key != "text" && key != "states");
            compare(&what, json!([text, next["states"]]), own(&model));
        }
        let name = name.to_string();
        if found.is_empty() == known.remove(&name).is_some() {
            wrong.push(format!("✖ {name}\n  {}", found.join("\n  ")));
        }
    }
    let count = all["cases"].as_array().unwrap().len();
    assert!(
        wrong.is_empty(),
        "{} of {count}\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(known.is_empty(), "Not in the cases: {known:?}");
}
