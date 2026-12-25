//! VS Code's own unit tests of its editor as examples. scripts/conform ran
//! them there and wrote down what each command did to a text and its cursors.
//! Here the commands of the app get the same texts.
use super::*;
use gpui::{AsyncApp, InputHandler as _};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

const LINES: &str = include_str!("conform/lines.json");
const SMART: &str = include_str!("conform/smart.json");
const TYPING: &str = include_str!("conform/typing.json");
const SNIPPETS: &str = include_str!("conform/snippets.json");
/// Cases that end in another way here, with the reason.
const KNOWN: &str = include_str!("conform/differences.json");

/// Line and column in UTF-16 units: where a selection starts, and its cursor.
type Places = Vec<[usize; 4]>;

#[derive(Deserialize)]
struct Cases {
    languages: Vec<Language>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Language {
    name: String,
    rules: Option<host::LanguageRules>,
    comments: Option<host::CommentSyntax>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    language: Option<usize>,
    #[serde(default)]
    options: BTreeMap<String, Value>,
    #[serde(default = "four_spaces")]
    tabs: (usize, bool),
    text: String,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    /// The text and the selections, unless they stay as they are.
    text: Option<String>,
    from: Option<Places>,
    run: String,
    #[serde(default)]
    args: Value,
    /// What the command makes of them: all of the text, or where it changes,
    /// how much is gone there and what is new.
    to: Option<String>,
    put: Option<(usize, usize, String)>,
    at: Places,
    /// What the test had, with parts that are not in the case, such as the
    /// tokens of a line.
    or: Option<Other>,
}

impl Step {
    /// The text after the command.
    fn result(&self, text: &str) -> String {
        if let Some(to) = &self.to {
            return to.replace("\r\n", "\n");
        }
        let Some((at, gone, new)) = &self.put else {
            return text.to_owned();
        };
        let mut units: Vec<u16> = text.encode_utf16().collect();
        units.splice(*at..at + gone, new.encode_utf16());
        String::from_utf16(&units).unwrap()
    }
}

#[derive(Deserialize)]
struct Other {
    text: String,
    at: Places,
}

fn four_spaces() -> (usize, bool) {
    (4, true)
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("conform");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("note.txt"), "Text\n").unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("note.txt").into()],
        extensions: vec![],
    }
}

fn state(app: &Workbench, cx: &App) -> (String, Places) {
    let editor = app.tabs[app.active].doc().unwrap().editor.read(cx);
    let places = editor.selections().into_iter().map(|(range, reversed)| {
        let [a, b] = [range.start, range.end].map(|at| Pos::at(editor.text(), at));
        let (a, b) = if reversed { (b, a) } else { (a, b) };
        [a.line, a.character, b.line, b.character]
    });
    (editor.text().to_string(), places.collect())
}

fn place(
    app: &mut Workbench,
    places: &Places,
    id: &str,
    w: &mut Window,
    cx: &mut Context<Workbench>,
) {
    let editor = app.tabs[app.active].doc().unwrap().editor.clone();
    editor.update(cx, |state, cx| {
        let byte = |line, character| Pos { line, character }.byte(state.text());
        let ranges = places.iter().map(|&[line, column, to_line, to_column]| {
            let (a, b) = (byte(line, column), byte(to_line, to_column));
            (a.min(b)..a.max(b), a > b)
        });
        let mut ranges: Vec<_> = ranges.collect();
        // The newest cursor is the active one here, and the oldest is known.
        let (first, last) = (ranges[0].clone(), ranges[ranges.len() - 1].clone());
        if multi_cursor::is_command(id) {
            ranges.rotate_right(1);
        }
        state.set_selections(ranges, cx);
        let made = state.selections();
        let rank = |one: &(std::ops::Range<usize>, bool)| {
            let before = made.iter().filter(|other| other.0.end < one.0.end);
            before.count().min(made.len() - 1)
        };
        let made = multi_cursor::Made::first(made.clone(), rank(&first), rank(&last));
        app.echoes.keep(editor.entity_id(), made);
    });
    w.focus(&editor.focus_handle(cx), cx);
}

/// As the keyboard would, one character after the other.
fn type_in(app: &Workbench, text: &str, w: &mut Window, cx: &mut Context<Workbench>) {
    let editor = app.tabs[app.active].doc().unwrap().editor.clone();
    type_next(editor, cx.weak_entity(), text.to_owned(), w, cx);
}

/// Types one character. The next one comes when others know of this one.
fn type_next(
    editor: Entity<EditorState>,
    app: gpui::WeakEntity<Workbench>,
    text: String,
    w: &mut Window,
    cx: &mut App,
) {
    let Some(ch) = text.chars().next() else {
        return;
    };
    w.defer(cx, move |w, cx| {
        if ch == '\n' {
            w.dispatch_keystroke(keystroke("enter", cx), cx);
        } else {
            let mut input = typing::interceptor(&editor, app.clone(), Default::default());
            input.replace_text_in_range(None, &ch.to_string(), w, cx);
        }
        type_next(editor, app, text[ch.len_utf8()..].to_owned(), w, cx);
    });
}

/// As a key would.
fn run(app: &mut Workbench, id: &str, args: &Value, w: &mut Window, cx: &mut Context<Workbench>) {
    // These say what the command does anyway. With them it would take a way
    // through the extension host.
    let usual = *args == json!({}) || args["selectBrackets"] == true;
    let args = if usual { &Value::Null } else { args };
    if id == "type" {
        let text = args["text"].as_str().or_else(|| args[0].as_str());
        type_in(app, text.unwrap_or_default(), w, cx);
    } else if let Some(key) = match id {
        "jumpToNextSnippetPlaceholder" => Some("tab"),
        "jumpToPrevSnippetPlaceholder" => Some("shift-tab"),
        _ => None,
    } {
        app.snippet_key(&gpui::Keystroke::parse(key).unwrap(), w, cx);
    } else if id == "editor.action.selectToBracket" && args["selectBrackets"] == false {
        let options = line_commands::Options {
            exclude_brackets: true,
            ..Default::default()
        };
        app.line_command(id, options, w, cx);
    } else if let Some(command) = COMMANDS.iter().find(|command| command.0 == id)
        && args.is_null()
    {
        app.command(&Cmd(command.0), w, cx);
    } else {
        let args = Some(args.clone()).filter(|args| !args.is_null());
        app.invoke_binding(id, args, None, w, cx);
    }
}

/// The text with "|" for a cursor, "<" or ">" next to it for a selection.
fn shown(text: &str, places: &Places) -> String {
    let mut lines: Vec<Vec<u16>> = text
        .split('\n')
        .map(|s| s.encode_utf16().collect())
        .collect();
    let mut marks = vec![];
    for &[line, column, to_line, to_column] in places {
        let forward = (line, column) <= (to_line, to_column);
        marks.push(((to_line, to_column), "|"));
        if (line, column) != (to_line, to_column) {
            marks.push(((line, column), if forward { "<" } else { ">" }));
        }
    }
    marks.sort();
    for ((line, column), mark) in marks.into_iter().rev() {
        let Some(line) = lines.get_mut(line) else {
            continue;
        };
        let at = column.min(line.len());
        line.splice(at..at, mark.encode_utf16());
    }
    let lines: Vec<_> = lines
        .iter()
        .map(|line| String::from_utf16_lossy(line))
        .collect();
    lines.join("\n")
}

type Place = [usize; 2];

/// The selections in the order of the text. GPUI makes one of those that
/// touch each other, and then the direction of the others is lost.
fn joined(places: &Places) -> Vec<(Place, Place, Option<bool>)> {
    let mut joined: Vec<(Place, Place, Option<bool>)> = vec![];
    for [line, column, to_line, to_column] in sorted_ends(places) {
        let (a, b) = ([line, column], [to_line, to_column]);
        let (start, end) = (a.min(b), a.max(b));
        match joined.last_mut() {
            Some(last) if start <= last.1 => {
                if (start, end) != (last.0, last.1) {
                    last.2 = None;
                }
                last.1 = last.1.max(end);
            }
            _ => joined.push((start, end, Some(a > b))),
        }
    }
    joined
}

fn sorted_ends(places: &Places) -> Places {
    let mut places = places.clone();
    places.sort_by_key(|&[a, b, c, d]| [a, b].min([c, d]));
    places
}

fn is_same(before: usize, found: &Places, wanted: &Places) -> bool {
    let (found, wanted) = (joined(found), joined(wanted));
    let same = found.len() == wanted.len();
    let some_met = wanted.len() < before;
    let mut pairs = found.iter().zip(&wanted);
    same && pairs.all(|(a, b)| {
        let way = some_met || a.2.is_none() || b.2.is_none() || a.2 == b.2;
        a.0 == b.0 && a.1 == b.1 && way
    })
}

fn sorted(places: &Places) -> Places {
    let mut places = places.clone();
    places.sort();
    places
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let own = std::env::var("CODE_GPUI_CONFORM_CASES").ok();
    let sources: Vec<String> = match &own {
        Some(paths) => paths
            .split(';')
            .map(|path| fs::read_to_string(path).unwrap())
            .collect(),
        // Expand Selection asks the extension host as soon as there is one,
        // and that only knows the settings in files.
        None => [SMART, LINES, TYPING, SNIPPETS].map(String::from).into(),
    };
    let mut counts = BTreeMap::<String, (usize, usize)>::new();
    let mut differences = vec![];
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.settings.user["editor.quickSuggestions"] = json!(false);
            app.settings.user["editor.suggestOnTriggerCharacters"] = json!(false);
            app.new_file(w, cx);
        })
        .unwrap();
    draw(cx, "");
    let user = view.read_with(cx, |app, _| app.settings.user.clone());
    for source in sources {
        let Cases { languages, cases } = serde_json::from_str(&source).unwrap();
        for case in cases {
            let language = case.language.map(|ix| &languages[ix]);
            // The extension host finds the words of some languages.
            let has_words = case.options.contains_key("editor.wordSegmenterLocales");
            if has_words {
                view.downgrade()
                    .update_in(cx, |app, w, cx| {
                        assert!(app.host.is_some() || app.start_host(w, cx));
                    })
                    .unwrap();
                wait_until!(view, cx, |app: &Workbench, _: &App| app
                    .developer
                    .marks
                    .has(developer::startup::READY));
            }
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    let mut wanted = user.clone();
                    for (key, value) in &case.options {
                        wanted[key] = value.clone();
                    }
                    if app.settings.user != wanted {
                        app.settings.user = wanted;
                        app.apply_settings(cx);
                    }
                    let name = language.map_or("plaintext", |language| &language.name);
                    if let Some(language) = language {
                        app.language_rules
                            .change(name.into(), language.rules.clone());
                        match &language.comments {
                            Some(own) => app.comment_syntax.insert(name.into(), own.clone()),
                            None => app.comment_syntax.remove(name),
                        };
                        app.brackets.forget_rules();
                    }
                    app.set_mode(app.active, name.into(), false, cx);
                    let doc = app.tabs[app.active].doc_mut().unwrap();
                    let indent = document::indentation::Indent {
                        tab_size: case.tabs.0,
                        insert_spaces: case.tabs.1,
                        indent_size: None,
                    };
                    doc.apply_indent(indent, app.host.as_ref(), cx);
                    let editor = doc.editor.clone();
                    // Nothing to undo is left of the case before.
                    editor.update(cx, |state, cx| {
                        state.set_value(case.text.replace("\r\n", "\n"), w, cx);
                        cx.emit(InputEvent::Change);
                    });
                    app.sync_brackets(w, cx);
                })
                .unwrap();
            let mut text = case.text.replace("\r\n", "\n");
            let mut at = vec![[0; 4]];
            let fields = case.steps.iter().any(|step| step.run.contains("nippet"));
            let mut strayed = false;
            for step in &case.steps {
                if strayed && matches!(step.run.as_str(), "undo" | "redo") {
                    // There is something else to undo.
                    break;
                }
                let start = step.text.as_ref().unwrap_or(&text).replace("\r\n", "\n");
                let result = step.result(&start);
                let from = step.from.as_ref().unwrap_or(&at);
                let cursors = from.len();
                if joined(from).len() < cursors {
                    // No editor here can be like that.
                    text = result;
                    at.clone_from(&step.at);
                    if fields {
                        // Nor can it go on from there.
                        break;
                    }
                    continue;
                }
                view.downgrade()
                    .update_in(cx, |app, w, cx| {
                        let from = step.from.as_ref().unwrap_or(&at);
                        let (now, places) = state(app, cx);
                        if now != start {
                            let editor = app.tabs[app.active].doc().unwrap().editor.clone();
                            editor.update(cx, |state, cx| state.replace_all(start, w, cx));
                        }
                        if step.from.is_some()
                            || step.text.is_some()
                            || now != text
                            || sorted(&places) != sorted(from)
                        {
                            place(app, from, &step.run, w, cx);
                        }
                    })
                    .unwrap();
                let before = view.read_with(cx, state);
                view.downgrade()
                    .update_in(cx, |app, w, cx| {
                        run(app, &step.run, &step.args, w, cx);
                    })
                    .unwrap();
                let changes = sorted(&before.1) != sorted(&step.at) || result != before.0;
                let is_snippet = step.run == "editor.action.insertSnippet";
                // A snippet can also leave everything as it is.
                if changes && has_words || is_snippet {
                    let is_ready = view.read_with(cx, |app, _| {
                        app.developer.marks.has(developer::startup::READY)
                    });
                    // The first snippet starts the extension host.
                    let most = if is_ready && !changes { 40 } else { 1000 };
                    for _ in 0..most {
                        if view.read_with(cx, state) != before {
                            break;
                        }
                        let pause = Duration::from_millis(20);
                        cx.background_executor().timer(pause).await;
                    }
                }
                let (now, places) = view.read_with(cx, state);
                text = result;
                at.clone_from(&step.at);
                let count = counts.entry(step.run.clone()).or_default();
                count.0 += 1;
                let is = |to: &str, at: &Places| now == to && is_same(cursors, &places, at);
                let or = step.or.as_ref();
                let is_usual = is(&text, &at);
                if is_usual || or.is_some_and(|or| is(&or.text, &or.at)) {
                    count.1 += 1;
                    strayed = !is_usual;
                    continue;
                }
                let difference = format!(
                    "✖ {} · {} {}\n--- before\n{}\n--- VS Code\n{}\n--- app\n{}\n",
                    case.name,
                    step.run,
                    step.args,
                    shown(&before.0, &before.1),
                    shown(&text, &at),
                    shown(&now, &places),
                );
                differences.push((case.name.clone(), difference));
                if fields {
                    // They are other ones now.
                    break;
                }
            }
        }
    }
    draw(cx, "");
    for (id, (all, same)) in &counts {
        println!("{same:>5} of {all:>5} {id}");
    }
    let report = std::env::temp_dir().join("conform.txt");
    let texts: Vec<_> = differences.iter().map(|(_, text)| text.as_str()).collect();
    fs::write(&report, texts.join("\n")).unwrap();
    println!("{} differences in {}", texts.len(), report.display());
    if own.is_some() {
        return;
    }
    let known: BTreeMap<String, String> = serde_json::from_str(KNOWN).unwrap();
    let found: BTreeSet<_> = differences.into_iter().map(|(name, _)| name).collect();
    let new: Vec<_> = found
        .iter()
        .filter(|name| !known.contains_key(*name))
        .collect();
    let gone: Vec<_> = known.keys().filter(|name| !found.contains(*name)).collect();
    assert!(new.is_empty(), "Not in differences.json: {new:#?}");
    assert!(
        gone.is_empty(),
        "These agree now, take them out of differences.json: {gone:#?}"
    );
    println!("Verified the commands of the editor with the unit tests of VS Code.");
}
