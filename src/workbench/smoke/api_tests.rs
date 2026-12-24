//! Runs the tests that VS Code has for its extension API. The script
//! `scripts/api-tests.mjs` makes the folder with them, starts this workflow
//! and compares what passed with its list.
use super::*;
use gpui::{
    AsyncApp, EventEmitter, FocusHandle, Focusable, PromptButton, PromptResponse, Render, div,
};

struct Answer(FocusHandle);
impl EventEmitter<PromptResponse> for Answer {}
impl Focusable for Answer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.0.clone()
    }
}
impl Render for Answer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("CODE_GPUI_API_TESTS").expect("no folder with the tests"))
}

fn options() -> Value {
    serde_json::from_slice(&fs::read(home().join("out/options.json")).unwrap()).unwrap()
}

pub(super) fn launch(cx: &mut App) -> Launch {
    let log = home().join("out/questions.txt");
    workspace::operations::KEEP
        .set(home().join("out/trash"))
        .unwrap();
    cx.set_global(MessageProbe::default());
    cx.set_prompt_builder(move |_, text, detail, buttons, handle, w, cx| {
        // The editor that Microsoft tests with never saves on its own either.
        let no = |button: &PromptButton| button.label() == "Don't Save";
        let index = (buttons.iter().position(no))
            .or_else(|| buttons.iter().position(|button| !button.is_cancel()))
            .unwrap_or_default();
        let now = fs::read_to_string(home().join("out/now.txt")).unwrap_or_default();
        let names: Vec<_> = buttons.iter().map(PromptButton::label).collect();
        let text = format!("{now}\n  {text} | {detail:?} {names:?} -> {index}\n");
        let file = fs::OpenOptions::new().create(true).append(true).open(&log);
        file.unwrap().write_all(text.as_bytes()).unwrap();
        let view = cx.new(|cx| Answer(cx.focus_handle()));
        let prompt = handle.with_view(view.clone(), w, cx);
        cx.defer(move |cx| view.update(cx, |_, cx| cx.emit(PromptResponse(index))));
        prompt
    });
    let workspace = home().join(match options()["several"] == true {
        true => "testworkspace.code-workspace",
        false => "testWorkspace",
    });
    Launch {
        project: workspace::Project::open(vec![workspace]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![home()],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let results = home().join("out/results.jsonl");
    let minutes = options()["minutes"].as_u64().unwrap();
    let end = std::time::Instant::now() + Duration::from_secs(60 * minutes);
    while std::time::Instant::now() < end {
        draw(cx, "");
        view.update(cx, |app, cx| {
            if let Some(id) = app.tasks.reviewing() {
                app.answer_task(id, true, cx);
            }
            let answer = match &app.picker {
                Some(Picker::Extension {
                    request_id,
                    title: Some(title),
                    ..
                }) => match title.as_str() {
                    "Confirm Workspace Edit" => Some((*request_id, 1)),
                    // With the edits of the listeners, for all that follow too.
                    "Review File Changes" => Some((*request_id, 4)),
                    _ => None,
                },
                _ => None,
            };
            if let Some((id, value)) = answer {
                app.picker = None;
                app.reply(id, true, json!(value));
            }
        });
        let text = fs::read_to_string(&results).unwrap_or_default();
        if text.lines().any(|line| line == r#"{"end":true}"#) {
            println!("Ran the tests of the extension API.");
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    panic!("The tests of the extension API did not end");
}
