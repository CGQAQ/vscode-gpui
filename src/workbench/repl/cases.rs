//! What the Debug Console of VS Code makes of the same filters, colors and
//! output. The cases come from `scripts/conform-parts.mjs`.
use super::{
    ansi::{Effect, Ink, Pen, Runs, Style, read, shorten_to},
    filter::Filter,
    transcript::{Limits, Transcript},
};
use crate::host::debug::{Group, Output, Place};
use serde_json::{Map, Value, json};

/// What the app shows for the cases where it differs on purpose.
const OTHERS: [(&str, &str); 2] = [
    // The pieces of one line belong together, also inside of a group.
    (
        r#"[["stdout","first global line"],["+","group_1"],["stdout","first line in group"],["stdout","second line in group"],[">","group_2"],["stdout","first line in subgroup"],["stdout","second line in subgroup"],["-"],["stdout","third line in group"],["-"],["stdout","second global line"]]"#,
        r#"[[0,"first global line",1],[0,"group_1",1],[1,"first line in groupsecond line in group",1],[1,"group_2",1],[2,"first line in subgroupsecond line in subgroup",1],[1,"third line in group",1],[0,"second global line",1]]"#,
    ),
    // Lines that look alike count as one, whatever ends them.
    (
        r#"[["stdout","a\r\n"],["stdout","a\r\n"],["stdout","a\n"],["stdout","a\r"],["stdout","\nb"]]"#,
        r#"[[0,"a",4],[0,"b",1]]"#,
    ),
];

const COLORS: [&str; 8] = [
    "Black", "Red", "Green", "Yellow", "Blue", "Magenta", "Cyan", "White",
];
const EFFECTS: [(Effect, &str); 12] = [
    (Effect::Blink, "blink"),
    (Effect::Bold, "bold"),
    (Effect::Dim, "dim"),
    (Effect::DoubleUnderline, "double-underline"),
    (Effect::Hidden, "hidden"),
    (Effect::Italic, "italic"),
    (Effect::Overline, "overline"),
    (Effect::RapidBlink, "rapid-blink"),
    (Effect::StrikeThrough, "strike-through"),
    (Effect::Subscript, "subscript"),
    (Effect::Superscript, "superscript"),
    (Effect::Underline, "underline"),
];

fn ink(ink: Ink) -> Value {
    match ink {
        Ink::Named(color) => {
            let bright = if color < 8 { "" } else { "Bright" };
            json!(format!("{bright}{}", COLORS[color as usize % 8]))
        }
        Ink::Rgb(red, green, blue) => json!(format!("rgb({red}, {green}, {blue})")),
    }
}

/// The words of VS Code for a style.
fn look(style: Style) -> [Value; 2] {
    let effects = EFFECTS.iter().filter(|(effect, _)| style.has(*effect));
    let mut names: Vec<_> = effects.map(|(_, name)| (*name).to_owned()).collect();
    if style.font > 0 {
        names.push(format!("font-{}", style.font));
    }
    names.sort();
    let colors = [
        ("fg", style.text),
        ("bg", style.ground),
        ("line", style.line),
    ];
    let colors = colors
        .into_iter()
        .filter_map(|(name, color)| Some((name.to_owned(), ink(color?))));
    [
        json!(names.join(" ")),
        Value::Object(colors.collect::<Map<_, _>>()),
    ]
}

/// Each letter with its style. Nobody sees the style of a line break.
fn letters((text, runs): &(String, Runs)) -> Value {
    let styled = text.char_indices().map(|(at, letter)| {
        let run = runs.iter().find(|(range, _)| range.contains(&at));
        let [names, colors] = look(run.map(|run| run.1).unwrap_or_default());
        match letter {
            '\n' => json!("\n"),
            _ => json!([letter.to_string(), names, colors]),
        }
    });
    styled.collect()
}

fn wanted(parts: &Value) -> Value {
    let parts = parts.as_array().unwrap().iter();
    let letters = parts.flat_map(|part| {
        let text = part[0].as_str().unwrap().chars();
        text.map(|letter| match letter {
            '\n' => json!("\n"),
            _ => json!([letter.to_string(), part[1], part[2]]),
        })
    });
    letters.collect()
}

fn output(event: &Value) -> Output {
    let text = |at: usize| event[at].as_str().map(str::to_owned);
    let kind = text(0).unwrap();
    let group = match kind.as_str() {
        "+" => Some(Group::Start),
        ">" => Some(Group::StartCollapsed),
        "-" => Some(Group::End),
        _ => None,
    };
    Output {
        text: text(1).unwrap_or_default(),
        stream: Some(if group.is_some() {
            "stdout".into()
        } else {
            kind
        }),
        group,
        styled: true,
        source: text(2).map(|name| Place {
            name,
            line: 3,
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Each line without its end, as the app keeps them.
fn whole_lines(lines: &Value) -> Value {
    let lines = lines.as_array().unwrap().iter();
    let lines = lines.flat_map(|line| {
        let text = line[1].as_str().unwrap().trim_end_matches('\n');
        let parts = text.split('\n');
        parts.map(|part| json!([line[0], part.trim_end_matches('\r'), line[2]]))
    });
    lines.collect()
}

#[test]
fn the_console_agrees_with_vs_code() {
    let all: Value = serde_json::from_str(include_str!("cases.json")).unwrap();
    let shown = all["shown"].as_array().unwrap();
    let mut wrong = vec![];
    for case in all["cases"].as_array().unwrap() {
        let (own, goal) = if let Some(text) = case["filter"].as_str() {
            let filter = Filter::new(text);
            let lines = shown.iter().enumerate();
            let lines = lines.filter(|(_, line)| filter.shows(line.as_str().unwrap()));
            (
                lines.map(|(at, _)| json!(at)).collect(),
                case["shows"].clone(),
            )
        } else if let Some(text) = case["styled"].as_str() {
            let mut text = read(text, &mut Pen::default());
            if let Some(room) = case["room"].as_u64()
                && let Some(short) = shorten_to(&text.0, &text.1, room as usize)
            {
                text = short;
            }
            (letters(&text), wanted(&case["parts"]))
        } else {
            let limits = Limits {
                lines: case["maximumLines"].as_u64().unwrap_or(10_000) as usize,
                collapses: case["collapseIdenticalLines"] != false,
            };
            let mut log = Transcript::default();
            for event in case["events"].as_array().unwrap() {
                log.append("a", &output(event), limits);
            }
            let lines = log.lines().iter();
            let lines =
                lines.map(|line| json!([line.depth, line.text.as_ref() as &str, line.count]));
            (lines.collect(), whole_lines(&case["lines"]))
        };
        let name = case["filter"].as_str().or(case["styled"].as_str());
        let name = name.map_or_else(|| case["events"].to_string(), str::to_owned);
        let other = OTHERS.iter().find(|(case, _)| *case == name);
        let goal = other.map_or(goal, |(_, lines)| serde_json::from_str(lines).unwrap());
        if own != goal {
            wrong.push(format!("{name}\n  own  {own}\n  goal {goal}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
