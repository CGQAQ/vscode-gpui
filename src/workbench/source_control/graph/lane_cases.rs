//! What VS Code draws for the same histories. The cases come from
//! `scripts/conform-parts.mjs`.
use super::{Look, lanes::*};
use crate::workbench::source_control::repository::graph::{Commit, Kind as Named, Ref, Refs};
use serde_json::Value;

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn color(color: Color) -> String {
    match color {
        Color::Head => "head".into(),
        Color::Remote => "remote".into(),
        Color::Base => "base".into(),
        Color::Other(number) => number.to_string(),
    }
}

fn path(steps: &[Step]) -> String {
    let mut from = (0., 0.);
    let steps = steps.iter().map(|step| {
        let (line, to) = match *step {
            Step::Move(x, y) => (format!("M {x} {y}"), (x, y)),
            Step::Line(x, y) if x == from.0 && y != from.1 => (format!("V {y}"), (x, y)),
            Step::Line(x, y) => (format!("H {x}"), (x, y)),
            Step::Arc(size, clockwise, x, y) => {
                let turn = u8::from(clockwise);
                (format!("A {size} {size} 0 0 {turn} {x} {y}"), (x, y))
            }
        };
        from = to;
        line
    });
    steps.collect::<Vec<_>>().join(" ")
}

fn row(node: &Node) -> String {
    let short = |id: &str| match id {
        "scm-graph-incoming-changes" => "incoming".to_owned(),
        "scm-graph-outgoing-changes" => "outgoing".to_owned(),
        id => id.to_owned(),
    };
    let lanes = |lanes: &[Lane]| {
        let lanes = lanes.iter();
        let lanes = lanes.map(|lane| format!("{} {}", short(&lane.to), color(lane.color)));
        lanes.collect::<Vec<_>>().join(", ")
    };
    let kind = match node.kind {
        Kind::Head => "HEAD",
        Kind::Commit => "node",
        Kind::Incoming => "incoming",
        Kind::Outgoing => "outgoing",
    };
    let names = node.names.iter().map(|(name, own)| match own {
        Some(own) => format!("{} {}", name.id, color(*own)),
        None => name.id.clone(),
    });
    let lines = strokes(node).into_iter();
    let lines = lines.map(|(own, steps)| format!("{} {}", color(own), path(&steps)));
    [
        short(&node.commit.id),
        kind.to_owned(),
        lanes(&node.above),
        lanes(&node.below),
        names.collect::<Vec<_>>().join(", "),
        format!(
            "{} {}",
            WIDTH * (node.column() + 1) as f32,
            color(node.color())
        ),
        node.width().to_string(),
        lines.collect::<Vec<_>>().join(", "),
    ]
    .join("|")
}

#[test]
fn histories_look_as_in_vs_code() {
    let all: Value = serde_json::from_str(include_str!("cases/lanes.json")).unwrap();
    let mut wrong = vec![];
    for case in all["cases"].as_array().unwrap() {
        let list = |name: &str| case[name].as_array().into_iter().flatten().map(text);
        let commits = case["commits"].as_array().unwrap().iter().map(|commit| {
            let commit = commit.as_array().unwrap();
            let mut ids = text(&commit[0]).split(' ');
            let id = ids.next().unwrap();
            let names = commit[1..].iter().map(text).map(|name| Ref {
                id: name.into(),
                name: name.into(),
                kind: Named::Branch,
                commit: id.into(),
            });
            Commit {
                id: id.into(),
                parents: ids.map(Into::into).collect(),
                refs: names.collect(),
                ..Default::default()
            }
        });
        let commits: Vec<_> = commits.collect();
        let find = |id: &str| {
            let mut names = commits.iter().flat_map(|commit| &commit.refs);
            names.find(|name| name.id == id).cloned()
        };
        let refs = Refs {
            head: find("main"),
            remote: find("origin"),
            base: find("base"),
            ..Default::default()
        };
        let look = Look {
            // Without a branch there is no other one that belongs to it.
            shown: { refs.current().into_iter() }
                .filter(|_| refs.head.is_some())
                .chain(list("chosen").filter_map(find))
                .collect(),
            refs,
            common: case["common"].as_str().map(String::from),
            incoming: list("hide").all(|name| name != "incoming"),
            outgoing: list("hide").all(|name| name != "outgoing"),
        };
        let own: Vec<_> = nodes(&commits, &look).iter().map(row).collect();
        let theirs: Vec<_> = list("rows").collect();
        if own != theirs {
            let (own, theirs) = (own.join("\n    "), theirs.join("\n    "));
            let commits = &case["commits"];
            wrong.push(format!(
                "{commits}\n  VS Code\n    {theirs}\n  app\n    {own}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
