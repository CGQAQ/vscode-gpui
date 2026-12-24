//! Colors the samples that VS Code has for its grammars. The script
//! `scripts/colorize-tests.mjs` makes the folder with them, starts this
//! workflow and compares the colors with those of VS Code.
use super::*;
use diff::colors::Colors;
use gpui::AsyncApp;
use gpui_kit::component::{ActiveTheme, input::RopeExt};
use layers::Spans;

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("CODE_GPUI_COLOR_SAMPLES").expect("no folder with samples"))
}

pub(super) fn launch() -> Launch {
    Launch {
        project: workspace::Project::open(vec![home().join("samples")]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![],
    }
}

fn utf16(text: &str) -> usize {
    text.encode_utf16().count()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let options: Value = serde_json::from_slice(&fs::read(home().join("options.json")).unwrap())
        .expect("options are valid");
    let themes: Vec<String> = serde_json::from_value(options["themes"].clone()).unwrap();
    let mut files: Vec<_> = fs::read_dir(home().join("samples"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    // The settings of the program.
    cx.update(|cx| cx.set_global(MessageProbe::default()));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.host.is_some() || app.start_host(w, cx))
        })
        .unwrap();
    let mut found = vec![json!({}); files.len()];
    for theme in themes {
        let id = theme.clone();
        view.update(cx, |app, cx| {
            app.set_preference(false, "workbench.colorTheme", json!(id), cx)
        });
        draw(cx, "");
        wait_for!(|_: &Workbench, cx: &App| cx.global::<theme::Active>().id == theme);
        for (path, found) in files.iter().zip(&mut found) {
            let opened = view.downgrade().update_in(cx, |app, w, cx| {
                app.open_file(path, None, w, cx) && app.tabs[app.active].text().is_some()
            });
            assert!(opened.unwrap(), "{} does not open", path.display());
            let (editor, language) = view.read_with(cx, |app, _| {
                let doc = app.tabs[app.active].text().unwrap();
                (doc.editor.clone(), doc.language().to_owned())
            });
            let text = editor.read_with(cx, |editor, _| editor.text().clone());
            // What an editor and a comparison ask the extension host. It answers
            // as soon as it knows the grammars.
            let native = document::grammars::is_native(&language);
            let mut spans = None;
            for _ in 0..600 {
                let ask = cx.update(|cx| Spans::ask(&view.downgrade(), &editor, cx));
                if let Some(ask) = ask {
                    spans = ask.await;
                }
                if native || spans.as_ref().is_some_and(|spans| !spans.is_empty()) {
                    break;
                }
                draw(cx, "");
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
            }
            let answered = spans.is_some();
            let mut colors = Colors::default();
            if let Some(parse) = colors.parse(&language, &text) {
                colors.parsed(parse.run());
            }
            colors.set_spans(spans.unwrap_or_default());
            let (syntax, usual) = cx.update(|cx| {
                let usual = theme::palette(cx).editor_text;
                (cx.theme().highlight_theme.clone(), usual)
            });
            let lines: Vec<Value> = (0..text.lines_len())
                .map(|row| {
                    let line = text.slice_line(row).to_string();
                    let line = line.trim_end_matches(['\r', '\n']);
                    let start = text.line_start_offset(row);
                    let range = start..start + line.len();
                    let runs = colors.line(row, range, &syntax);
                    let mut parts = vec![];
                    let mut at = 0;
                    let mut add = |from: usize, to: usize, color: u32| {
                        if from < to {
                            parts.push(json!([utf16(&line[from..to]), format!("#{color:06x}")]));
                        }
                    };
                    for (range, style) in runs.iter() {
                        add(at, range.start, usual);
                        let color = style.color.map(|color| u32::from(color.to_rgb()) >> 8);
                        add(range.start, range.end, color.unwrap_or(usual));
                        at = range.end;
                    }
                    add(at, line.len(), usual);
                    json!(parts)
                })
                .collect();
            found["language"] = json!(language);
            found["native"] = json!(native);
            let names = syntax_tokens::full(&language, &text.to_string()).map(|parts| {
                let own = |slot: String| theme::roles::name(&slot).unwrap_or_default();
                let parts = parts.into_iter();
                parts
                    .map(|(length, slot)| (length, own(slot)))
                    .collect::<Vec<_>>()
            });
            found["names"] = json!(names);
            found["themes"][&theme] = json!({"answered": answered, "lines": lines});
        }
    }
    let found: serde_json::Map<_, _> = files
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .zip(found)
        .collect();
    fs::write(home().join("colors.json"), json!(found).to_string()).unwrap();
    println!("Colored the samples of VS Code.");
}
