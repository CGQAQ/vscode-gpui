//! Diagrams in the cells of a notebook, which the window shows as pictures, in
//! the preview of a Markdown file, and in a tab of their own.
use super::markdown_preview_probe::Page;
use super::*;
use gpui::{AnyWindowHandle, AsyncApp, Modifiers, MouseMoveEvent, PlatformInput};

const FLOW: &str = "flowchart LR\n  A[Write] -->|text| B{Good?}\n  B -->|yes| C[(Keep)]\n  B -->|no| A\n  subgraph Later\n    C --> D((Read))\n  end";
const CELLS: [&str; 5] = [
    "# Diagrams\n\nA block of code is a diagram:\n\n```mermaid\n{FLOW}\n```\n\nand more text.",
    "```mermaid\n---\ntitle: Who asks whom\n---\nsequenceDiagram\n  autonumber\n  participant App\n  actor User\n  User->>App: Open a file\n  activate App\n  App-->>User: Here it is\n  deactivate App\n  Note right of App: It took a moment\n```",
    "::: mermaid\npie title Pets\n  \"Dogs\" : 386\n  \"Cats\" : 85\n:::\n\n- in a list\n\n  ```mermaid\n  classDiagram\n    Animal <|-- Duck\n    Animal : +int age\n    Duck : +swim()\n  ```",
    "Wrong:\n\n```mermaid\nflowchart LR\n  A --> \n```\n\n```js\nconst mermaid = 1;\n```",
    "```mermaid\ngantt\n  dateFormat YYYY-MM-DD\n  section Plan\n  First :a, 2026-01-01, 5d\n  Second :after a, 7d\n```\n\n```mermaid\nmindmap\n  root((Ideas))\n    One\n      Deep\n    Two\n```",
];

fn cells() -> Vec<String> {
    let own = CELLS.iter().map(|text| text.replace("{FLOW}", FLOW));
    own.collect()
}

fn example() -> Value {
    let markup = cells().into_iter().enumerate();
    let mut cells: Vec<Value> = markup
        .map(|(ix, text)| {
            let id = format!("m{ix}");
            json!({"cell_type": "markdown", "id": id, "metadata": {}, "source": text})
        })
        .collect();
    let output = "The plan:\n\n```mermaid\nstateDiagram-v2\n  [*] --> Idle\n  Idle --> Busy : work\n  Busy --> [*]\n```";
    cells.push(
        json!({"cell_type": "code", "execution_count": 1, "id": "code", "metadata": {}, "source": "show()",
            "outputs": [{"output_type": "display_data", "metadata": {}, "data": {"text/markdown": output}}]}),
    );
    json!({"cells": cells, "metadata": {"language_info": {"name": "python"}}, "nbformat": 4, "nbformat_minor": 5})
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("diagrams");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let settings = json!({"git.openRepositoryInParentFolders": "never",
        "markdown-mermaid.controls.show": "always"});
    fs::write(base.join(".vscode/settings.json"), settings.to_string()).unwrap();
    fs::write(base.join("plan.ipynb"), example().to_string()).unwrap();
    fs::write(base.join("plan.md"), cells().join("\n\n")).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![],
    }
}

fn book(app: &Workbench) -> Option<&notebook::Notebook> {
    app.tabs.get(app.active).and_then(Tab::book)
}

/// The page of this kind.
fn pane(app: &Workbench, kind: &str) -> Option<String> {
    let mut panes = app.tabs.iter().filter_map(Tab::pane);
    let pane = panes.find(|pane| pane.view_type.as_deref() == Some(kind))?;
    Some(pane.id.clone())
}

const PREVIEW: &str = "markdown.preview";
const ALONE: &str = "vscode.mermaid-markdown-features.preview";

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let base = workspace::canonicalize(root.with_file_name("diagrams")).unwrap();
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&path, None, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let page = |cx: &mut AsyncApp, kind: &str| Page {
        view,
        id: view.read_with(cx, |app, _| pane(app, kind).unwrap()),
    };

    // Each cell has so many diagrams, and so many that can't be drawn.
    open(cx, "plan.ipynb");
    let counts = |app: &Workbench| book(app).map(notebook::Notebook::diagram_counts);
    let wanted = [(1, 0), (1, 0), (2, 0), (0, 1), (2, 0), (1, 0)];
    wait_for!(|app: &Workbench, _: &App| counts(app).is_some_and(|counts| counts == wanted));
    let pictures = |cx: &mut AsyncApp, name: &str| {
        for part in 0..4 {
            view.update(cx, |app, cx| {
                let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
                    panic!("The notebook is not in front");
                };
                book.scroll_page_to(part as f32 * 560.);
                cx.notify();
            });
            for _ in 0..8 {
                draw(cx, "");
            }
            draw(cx, &format!("{name}-{part}"));
        }
    };
    let images = |app: &Workbench| book(app).unwrap().diagram_images();
    pictures(cx, "diagrams");
    let first = view.read_with(cx, |app, _| images(app));

    // They follow the theme.
    let theme = view.read_with(cx, |app, _| {
        app.settings.get("workbench.colorTheme", "").clone()
    });
    let set_theme = |cx: &mut AsyncApp, name: Value| {
        view.update(cx, |app, cx| {
            app.set_preference(false, "workbench.colorTheme", name, cx)
        });
    };
    set_theme(cx, json!("Light 2026"));
    wait_for!(|app: &Workbench, _: &App| {
        let now = images(app);
        now.len() == first.len() && now.iter().all(|image| !first.contains(image))
    });
    pictures(cx, "diagrams-light");
    set_theme(cx, theme);
    let light = view.read_with(cx, |app, _| images(app));
    wait_for!(|app: &Workbench, _: &App| {
        let now = images(app);
        now.len() == first.len() && now.iter().all(|image| !light.contains(image))
    });

    // One of them in a tab. Its button shows when the mouse is there.
    view.update(cx, |app, cx| {
        book(app).unwrap().scroll_page_to(0.);
        cx.notify();
    });
    for _ in 0..8 {
        draw(cx, "");
    }
    let at = every_menu_probe::place_of("Open Diagram in Editor", || draw(cx, "")).unwrap();
    handle
        .update(cx, |_, w, cx| {
            let event = MouseMoveEvent {
                position: at,
                ..Default::default()
            };
            w.dispatch_event(PlatformInput::MouseMove(event), cx);
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "diagrams-buttons");
    click(cx, at.x.into(), at.y.into(), 1, Modifiers::none());
    wait_for!(|app: &Workbench, _: &App| pane(app, ALONE).is_some());
    let alone = page(cx, ALONE);
    let shown = "document.querySelectorAll('.mermaid.rendered svg').length === 1";
    alone.until(cx, shown).await;
    alone
        .until(
            cx,
            "document.querySelector('svg').textContent.includes('Good?')",
        )
        .await;
    #[cfg(drawn_pages)]
    {
        let scale = "+/scale\\(([\\d.]+)\\)/.exec(document.querySelector('.mermaid-content, .mermaid-wrapper > div').style.transform)?.[1]";
        alone
            .until(cx, &format!("(window.before = {scale}) > 0"))
            .await;
        alone
            .click(cx, "document.querySelector('.zoom-in-btn')", 1)
            .await;
        alone.until(cx, &format!("{scale} > window.before")).await;
        alone.picture(cx, "diagrams-alone").await;
    }
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("close"), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| pane(app, ALONE).is_none());

    // The preview of a file has the same ones.
    open(cx, "plan.md");
    let palette = |app: &Workbench, cx: &App| {
        app.palette_entries(cx)
            .any(|(command, _)| command.id == "markdown.showPreview")
    };
    wait_for!(palette);
    view.read_with(cx, |app, _| app.execute("markdown.showPreview"));
    wait_for!(|app: &Workbench, _: &App| pane(app, PREVIEW).is_some());
    let side = page(cx, PREVIEW);
    side.until(cx, "document.querySelectorAll('.mermaid svg').length === 6 && document.querySelectorAll('.mermaid-error').length === 1")
        .await;
    side.until(cx, "document.querySelector('#code-csp-warning') === null")
        .await;
    side.until(cx, "[...document.querySelectorAll('.mermaid svg')].every(it => it.getBoundingClientRect().height > 60)").await;
    draw(cx, "diagrams-preview");
    #[cfg(drawn_pages)]
    {
        for part in 0..3 {
            side.until(cx, &format!("(scrollTo(0, {part} * 700), true)"))
                .await;
            side.picture(cx, &format!("diagrams-page-{part}")).await;
        }
        // Its menu opens a tab with it.
        side.until(cx, "(scrollTo(0, 0), true)").await;
        let (_, items) = side
            .menu(cx, "document.querySelector('.mermaid svg')")
            .await;
        let titles: Vec<_> = items.iter().map(|(title, _)| title.as_str()).collect();
        let own = ["Open Diagram in Editor", "Copy Diagram Source"];
        assert!(titles.starts_with(&own), "{titles:?}");
        let open = items[0].1.clone();
        view.downgrade()
            .update_in(cx, |_, w, cx| w.dispatch_action(Box::new(open), cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| pane(app, ALONE).is_some());
        let alone = page(cx, ALONE);
        alone.until(cx, shown).await;
    }
    println!(
        "Verified diagrams in the cells and outputs of a notebook, in another theme, in the preview of a Markdown file and in a tab, with one that has a mistake."
    );
}
