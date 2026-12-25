//! Commands and searches in notebooks as VS Code runs them.
//! `scripts/conform-parts.mjs` ran its commands and wrote down what each one
//! left. Here the commands of the app get the same cells.
use super::*;
use gpui::AsyncApp;
use std::collections::{BTreeMap, BTreeSet};

const CELLS: &str = include_str!("../notebook/cases/cells.json");
const FIND: &str = include_str!("../notebook/cases/find.json");
/// Cases that end in another way here, with the reason.
const KNOWN: &str = include_str!("../notebook/cases/differences.json");

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-cases");
    fs::create_dir_all(&base).unwrap();
    let cells = json!({"cells": [{"language": "markdown", "text": "# Cases"}]});
    fs::write(base.join("cases.gpnb"), cells.to_string()).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/notebook-extension"),
        ],
    }
}

fn book(app: &Workbench) -> &notebook::Notebook {
    let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
        panic!("No notebook is in front");
    };
    book
}

/// What a case and its first steps are, to tell cases from each other.
fn name(case: &Value, steps: usize) -> String {
    let steps = case["steps"].as_array().unwrap()[..steps].iter();
    let steps: Vec<_> = steps
        .map(|step| match step["on"].as_u64() {
            Some(on) => format!("{} on {on}", step["run"]),
            None => step["run"].to_string(),
        })
        .collect();
    let parts = ["cells", "at", "fold", "typing"].into_iter();
    let parts = parts.filter(|part| !case[part].is_null());
    let parts: Vec<_> = parts.map(|part| case[part].to_string()).collect();
    format!("{} {}", parts.join(" "), steps.join(", "))
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let own = std::env::var("CODE_GPUI_CONFORM_CASES").ok();
    let sources: Vec<String> = match &own {
        Some(paths) => { paths.split(';') }
            .map(|path| fs::read_to_string(path).unwrap())
            .collect(),
        None => [CELLS, FIND].map(String::from).into(),
    };
    let path = root.with_file_name("notebook-cases").join("cases.gpnb");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app
        .extensions
        .is_empty());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .notebook_index(&path)
        == Some(app.active));
    draw(cx, "");
    let mut counts = BTreeMap::<String, (usize, usize)>::new();
    let mut differences = vec![];
    for source in sources {
        let source: Value = serde_json::from_str(&source).unwrap();
        for case in source["cases"].as_array().unwrap() {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.stage_cells(case, w, cx))
                .unwrap();
            draw(cx, "");
            let mut state = view.read_with(cx, |app, _| book(app).staged());
            let steps = case["steps"].as_array().unwrap();
            let searches = steps[0]["run"].is_object();
            for (number, step) in steps.iter().enumerate() {
                let on = step["on"].as_u64().map(|on| on as usize);
                let (ran, how) = match &step["run"] {
                    Value::String(id) => id.split_once(' ').unwrap_or((id, "")),
                    _ => ("find", ""),
                };
                let before = view.read_with(cx, |app, _| book(app).staged());
                view.downgrade()
                    .update_in(cx, |app, w, cx| match ran {
                        "find" => app.staged_search(&step["run"], w, cx),
                        "drop" => app.staged_drop(how, w, cx),
                        "next" | "previous" => app.staged_step(ran == "previous", w, cx),
                        _ => app.staged_action(ran, on, w, cx),
                    })
                    .unwrap();
                draw(cx, "");
                let mut now = view.read_with(cx, |app, _| book(app).staged());
                if searches {
                    now["found"] = view.read_with(cx, |app, _| book(app).staged_match());
                }
                for (part, value) in step.as_object().unwrap() {
                    if !matches!(part.as_str(), "run" | "on") {
                        state[part] = value.clone();
                    }
                }
                let wanted = notebook::staged::expected(&state);
                let parts = now.as_object().unwrap().keys();
                // The keyboard is in the box while someone searches.
                let parts = parts.filter(|part| !(searches && *part == "typing"));
                let other: Vec<_> = parts.filter(|part| now[*part] != wanted[*part]).collect();
                let count = counts.entry(ran.to_owned()).or_default();
                count.0 += 1;
                if other.is_empty() {
                    count.1 += 1;
                    continue;
                }
                let name = name(case, number + 1);
                let mut difference = format!("✖ {name}\n  before {before}\n");
                for part in other {
                    difference += &format!(
                        "  {part}\n    VS Code {}\n    app     {}\n",
                        wanted[part], now[part]
                    );
                }
                differences.push((name, difference));
                // The steps after it begin with something else.
                break;
            }
        }
    }
    for (id, (all, same)) in &counts {
        println!("{same:>5} of {all:>5} {id}");
    }
    let report = std::env::temp_dir().join("notebook-cases.txt");
    let texts: Vec<_> = differences.iter().map(|(_, text)| text.as_str()).collect();
    fs::write(&report, texts.join("\n")).unwrap();
    println!("{} differences in {}", texts.len(), report.display());
    if own.is_some() {
        return;
    }
    let known: BTreeMap<String, String> = serde_json::from_str(KNOWN).unwrap();
    let found: BTreeSet<_> = differences.into_iter().map(|(name, _)| name).collect();
    let new: Vec<_> = { found.iter() }
        .filter(|name| !known.contains_key(*name))
        .collect();
    let gone: Vec<_> = known.keys().filter(|name| !found.contains(*name)).collect();
    assert!(new.is_empty(), "Not in differences.json: {new:#?}");
    assert!(
        gone.is_empty(),
        "These agree now, take them out of differences.json: {gone:#?}"
    );
    println!("Verified the commands and searches of notebooks with those of VS Code.");
}
