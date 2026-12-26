//! Outputs that extensions of "another computer" draw. Their scripts are only
//! over there, and the pages of the outputs are here.
use super::*;
use crate::{remote, workbench::distant::Reach};
use gpui::AsyncApp;

/// The folder as the window knows it, and the other side.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let path = there.join("files").to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), there)
}

/// What draws an output. It uses another module, a picture and a file beside
/// it, and looks for files that are none of its business.
fn module(greeting: &str) -> String {
    let script = r#"import { sentence } from './parts/words.mjs';
export const activate = () => ({
  async renderOutputItem(item, element) {
    const at = name => new URL(name, import.meta.url);
    const read = async name => {
      try {
        const answer = await fetch(at(name));
        return answer.ok ? (await answer.text()).trim() : 'refused';
      } catch { return 'refused'; }
    };
    const picture = new Image();
    picture.src = at('./parts/a%20bird.png');
    const size = await picture.decode().then(() => picture.naturalWidth, () => 0);
    const inside = await read('./parts/data.txt');
    const outside = await Promise.all(['../../../files/notes.txt', '../code-gpui.text-notebook-0.1.0/package.json'].map(read));
    const text = document.createElement('p');
    text.textContent = [sentence('GREETING', item.text()), size, inside, ...outside].join(' | ');
    element.append(text, picture);
  },
});
"#;
    script.replace("GREETING", greeting)
}

const MIME: &str = "application/vnd.there.birds";

fn notebook() -> String {
    let data = base64::Engine::encode(&base64::prelude::BASE64_STANDARD, "three birds");
    let cell = json!({"language": "plaintext", "text": "birds",
        "outputs": [[{"mime": MIME, "base64": data}]]});
    json!({ "cells": [cell] }).to_string()
}

pub(super) fn launch(cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Trust Workspace");
    let (folder, there) = folder();
    let files = there.join("files");
    fs::create_dir_all(&files).unwrap();
    fs::write(files.join("notes.txt"), "a secret\n").unwrap();
    fs::write(files.join("birds.gpnb"), notebook()).unwrap();
    let chart = r#"["application/vnd.test.chart"]"#;
    fs::write(files.join("metrics.gpchart"), chart).unwrap();

    let installed = there.join("server/extensions");
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (from, name, parts) in [
        (
            "examples/notebook-extension",
            "code-gpui.text-notebook-0.1.0",
            &["package.json", "extension.js"][..],
        ),
        (
            "host/test/notebook-renderer-fixture",
            "test.notebook-renderer-1.0.0",
            &["package.json", "extension.cjs", "chart.mjs"],
        ),
        (
            "host/test/notebook-renderer-inheritance",
            "test.notebook-renderer-inheritance-1.0.0",
            &[
                "package.json",
                "extension.cjs",
                "static.mjs",
                "kernel.mjs",
                "decorate.mjs",
                "format.mjs",
                "broken.mjs",
            ],
        ),
    ] {
        fs::create_dir_all(installed.join(name)).unwrap();
        for part in parts {
            let from = here.join(from).join(part);
            fs::copy(from, installed.join(name).join(part)).unwrap();
        }
    }
    let birds = installed.join("there.birds-1.0.0");
    fs::create_dir_all(birds.join("parts")).unwrap();
    let renderer = json!({"id": "there.birds", "displayName": "Birds",
        "entrypoint": "./main.mjs", "mimeTypes": [MIME]});
    let manifest = json!({"publisher": "there", "name": "birds", "version": "1.0.0",
        "engines": {"vscode": "^1.90.0"}, "contributes": {"notebookRenderer": [renderer]}});
    let words = "export const sentence = (greeting, text) => greeting + ', ' + text;\n";
    for (name, text) in [
        ("package.json", manifest.to_string()),
        ("main.mjs", module("Hello")),
        ("parts/words.mjs", words.into()),
        ("parts/data.txt", "inside\n".into()),
    ] {
        fs::write(birds.join(name), text).unwrap();
    }
    let bird = image::RgbaImage::from_pixel(160, 90, image::Rgba([60, 120, 200, 255]));
    bird.save(birds.join("parts/a bird.png")).unwrap();
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![here.join("host/test/remote-fixture")],
        disable_extensions: false,
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    let (folder, there) = &folder();
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    // What the page of the first output says.
    macro_rules! wait_for_page {
        ($wanted:expr) => {{
            let wanted: &str = $wanted;
            let mut said = String::new();
            for _ in 0..375 {
                draw(cx, "");
                let (tell, told) = std::sync::mpsc::channel();
                view.read_with(cx, |app, _| {
                    let book = app.tabs.get(app.active).and_then(Tab::book);
                    if let Some(book) = book.filter(|book| !book.sketch().is_empty()) {
                        book.ask_page(0, "document.body.innerText", tell);
                    }
                });
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
                if let Ok(text) = told.try_recv() {
                    said = text;
                }
                if said.contains(wanted) {
                    break;
                }
            }
            let parts = view.read_with(cx, |app, _| {
                let book = app.tabs.get(app.active).and_then(Tab::book);
                book.map(|book| book.parts_of(0, app))
            });
            assert!(said.contains(wanted), "{said} {parts:?}");
        }};
    }
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Here);
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !app.trust.prompting);
    let birds = &folder.join("birds.gpnb");
    wait_for!(|app: &Workbench, _: &App| app.is_settled()
        && app.is_loaded("code-gpui.text-notebook")
        && app.is_loaded("there.birds")
        && app.workspace.position(birds).is_some());

    // A script with files of its own.
    update(cx, &|app, w, cx| app.open_notebook(birds, w, cx));
    wait_for_page!("Hello, three birds | 160 | inside | refused | refused");
    draw(cx, "remote-renderers");
    #[cfg(windows)]
    {
        let (tell, told) = async_channel::bounded(1);
        view.read_with(cx, |app, _| {
            let done = move || {
                let _ = tell.try_send(());
            };
            let book = app.tabs[app.active].book().unwrap();
            let path = Path::new("target/smoke/remote-renderers-page.png");
            book.picture_page(0, path, done);
        });
        told.recv().await.unwrap();
    }

    // The next page has a new version of the script.
    let main = there.join("server/extensions/there.birds-1.0.0/main.mjs");
    fs::write(main, module("Good morning")).unwrap();
    update(cx, &|app, w, cx| app.command(&Cmd("close"), w, cx));
    wait_for!(|app: &Workbench, _: &App| app.tabs.is_empty());
    update(cx, &|app, w, cx| app.open_notebook(birds, w, cx));
    wait_for_page!("Good morning, three birds | 160 | inside");

    // One script extends another. Scripts of a kernel run first, and an
    // extension over there hears what the page did.
    let metrics = &folder.join("metrics.gpchart");
    update(cx, &|app, w, cx| app.open_notebook(metrics, w, cx));
    wait_for!(|app: &Workbench, _: &App| {
        let mut lines = app.output.iter();
        lines.any(|line| line.contains("Decorated 70%"))
    });
    wait_for_page!("70%");
    draw(cx, "remote-renderers-chart");
    println!(
        "Verified extensions of another computer that draw outputs: modules that use others, pictures of their own, scripts of a kernel, messages, new versions of a file, and nothing outside of their folder."
    );
}
