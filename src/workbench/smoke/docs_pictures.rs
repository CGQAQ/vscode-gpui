//! Makes the pictures in `docs/`: a small project, and a registry that is a
//! function in this process. Nothing in them comes from this computer.
use super::*;
use crate::workbench::details::PageState;
use gpui::AsyncApp;

const PAPER: &str = "Code GPUI Paper";
const SOURCE: &str = r##"use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Read},
};

/// How often each word occurs in a text.
struct Words {
    counts: BTreeMap<String, usize>,
}

impl Words {
    fn count(text: &str) -> Self {
        let mut counts = BTreeMap::new();
        for word in text.split(|letter: char| !letter.is_alphanumeric()) {
            if !word.is_empty() {
                *counts.entry(word.to_lowercase()).or_default() += 1;
            }
        }
        Self { counts }
    }

    /// The most common words come first.
    fn top(&self, limit: usize) -> Vec<(&str, usize)> {
        let mut words: Vec<_> = self.counts.iter().map(|(word, n)| (&**word, *n)).collect();
        words.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        words.truncate(limit);
        words
    }
}

fn main() -> io::Result<()> {
    let text = match env::args().nth(1) {
        Some(path) => fs::read_to_string(path)?,
        None => {
            let mut text = String::new();
            io::stdin().read_to_string(&mut text)?;
            text
        }
    };
    for (word, count) in Words::count(&text).top(10) {
        println!("{count:>6}  {word}");
    }
    Ok(())
}
"##;
const README: &str = "# Paper Themes

Two light themes with the look of paper, for bright rooms and long days.

- **Paper** has warm colors and dark ink
- **Newsprint** has grey colors and little contrast

## Choose a theme

1. Run **Preferences: Color Theme**.
2. Pick **Paper** or **Newsprint** from the list.

Words that you select get the color of a `highlighter`. Set your own colors with
`workbench.colorCustomizations`:

```json
{
  \"workbench.colorCustomizations\": {
    \"editor.selectionBackground\": \"#ffe08a\"
  }
}
```
";

/// Name, title, description, version, downloads.
const FOUND: [(&str, &str, &str, &str, u64); 8] = [
    (
        "paper",
        "Paper Themes",
        "Light themes with the look of paper",
        "1.4.0",
        48_200,
    ),
    (
        "paper-icons",
        "Paper Icons",
        "Icons for files, drawn with a pencil",
        "0.9.2",
        12_700,
    ),
    (
        "side-notes",
        "Side Notes",
        "A sheet of paper beside your code",
        "2.1.0",
        9_300,
    ),
    (
        "grid-paper",
        "Grid Paper",
        "Lines behind the text of an editor",
        "1.0.3",
        5_100,
    ),
    (
        "folded",
        "Folded",
        "Folds long comments when a file opens",
        "0.3.1",
        2_400,
    ),
    (
        "page-size",
        "Page Size",
        "Shows where a printed page ends",
        "1.2.0",
        1_800,
    ),
    (
        "sandpaper",
        "Sandpaper",
        "Smooths rough indentation in old files",
        "0.5.0",
        960,
    ),
    (
        "clippings",
        "Clippings",
        "Collects snippets from open files",
        "0.1.7",
        410,
    ),
];

/// A sheet with a folded corner and some lines.
fn icon() -> Vec<u8> {
    let picture = image::RgbaImage::from_fn(128, 128, |x, y| {
        let corner = x + 128 - y > 168;
        let line = (44..100).contains(&y) && (y - 44) % 18 < 7 && (36..92).contains(&x);
        image::Rgba(match (x, y) {
            _ if !(20..108).contains(&x) || !(8..120).contains(&y) || corner => [0; 4],
            _ if x + 128 - y > 144 && y < 36 && x > 80 => [0xd9, 0xb3, 0x6c, 0xff],
            _ if line => [0x2f, 0x6f, 0x73, 0xff],
            _ => [0xff, 0xf3, 0xd6, 0xff],
        })
    });
    let mut data = std::io::Cursor::new(vec![]);
    picture
        .write_to(&mut data, image::ImageFormat::Png)
        .unwrap();
    data.into_inner()
}

pub(super) fn launch(root: &Path) -> Launch {
    // Never change the settings of the person running this.
    assert!(std::env::var_os("CODE_GPUI_DATA_DIR").is_some());
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    fs::create_dir_all(root.join(".vscode")).unwrap();
    let counter = examples.join("counter-debug");
    for file in ["demo.counter", ".vscode/launch.json"] {
        fs::copy(counter.join(file), root.join(file)).unwrap();
    }
    for (file, text) in [
        ("src/main.rs", SOURCE),
        (
            "Cargo.toml",
            "[package]\nname = \"hello-world\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        ),
        (
            "README.md",
            "# Hello world\n\nCounts the words of a text.\n",
        ),
        ("notes.txt", "Count the letters, too\n"),
    ] {
        fs::write(root.join(file), text).unwrap();
    }
    crate::registry::mock_requests(|url| {
        let file = |name| format!("https://open-vsx.org/api/example/paper/1.4.0/file/{name}");
        let entry = |(name, title, text, version, downloads): (&str, _, _, _, _)| {
            json!({
                "namespace":"example", "name":name, "displayName":title, "description":text,
                "version":version, "downloadCount":downloads, "averageRating":4.8, "reviewCount":12
            })
        };
        let answer = match url.path() {
            "/api/-/search" => json!({"totalSize":FOUND.len(), "extensions":FOUND.map(entry)}),
            "/api/example/paper/1.4.0" => {
                let mut page = entry(FOUND[0]);
                page["license"] = json!("MIT");
                page["categories"] = json!(["Themes"]);
                page["timestamp"] = json!("2026-11-02T09:00:00Z");
                page["engines"] = json!({"vscode":"^1.90.0"});
                page["files"] = json!({"readme":file("README.md"), "icon":file("icon.png")});
                page
            }
            path if path.ends_with("/README.md") => return README.into(),
            path if path.ends_with("/icon.png") => return icon(),
            _ => json!({}),
        };
        serde_json::to_vec(&answer).unwrap()
    });
    Launch {
        project: workspace::Project::open(vec![root.to_owned()]).unwrap(),
        disable_extensions: false,
        files: vec![
            root.join("README.md").into(),
            root.join("src/main.rs").into(),
        ],
        extensions: vec![counter, examples.join("paper-theme")],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let typed = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, file: &str, line: usize| {
        let file = workspace::canonicalize(root).unwrap().join(file);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let at = Pos { line, character: 0 };
                assert!(app.open_file(&file, Some(at), w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let theme = async |cx: &mut AsyncApp, name: &str| {
        view.update(cx, |app, cx| {
            app.write_preference(false, "workbench.colorTheme", json!(name), cx)
                .unwrap();
            app.apply_settings(cx);
            app.refresh_color_themes(None, cx);
        });
        wait_until!(view, cx, |_: &Workbench, cx: &App| cx
            .global::<theme::Active>()
            .id
            == name);
    };
    // Icons, colors of the code and the status of the host arrive one by one.
    let picture = async |cx: &mut AsyncApp, name: &str| {
        for _ in 0..25 {
            draw(cx, "");
            let timer = cx.background_executor().timer(Duration::from_millis(40));
            timer.await;
        }
        view.update(cx, |app, _| app.toast = None);
        draw(cx, "");
        draw(cx, &format!("docs-{name}"));
    };
    wait_for!(
        |app: &Workbench, _: &App| app.themes.iter().any(|theme| theme.id == PAPER)
            && app.tabs.len() == 2
    );

    open(cx, "src/main.rs", 13);
    picture(cx, "editor").await;
    theme(cx, PAPER).await;
    picture(cx, "paper").await;
    theme(cx, theme::DARK).await;
    run(cx, "commands");
    typed(cx, &["g", "o", "space", "t", "o"]);
    picture(cx, "palette").await;
    key(cx, "escape");

    view.update(cx, |app, _| app.sidebar_width = 340.);
    key(cx, "cmd-shift-x");
    typed(cx, &["p", "a", "p", "e", "r"]);
    wait_for!(|app: &Workbench, _: &App| app.gallery.results.len() == FOUND.len());
    picture(cx, "gallery").await;
    key(cx, "enter");
    wait_for!(
        |app: &Workbench, _: &App| matches!(&app.tabs[app.active], Tab::Extension(page)
            if matches!(page.state, PageState::Ready { .. }))
    );
    picture(cx, "extension-details").await;
    while view.read_with(cx, |app, _| !app.tabs.is_empty()) {
        run(cx, "close");
    }
    view.update(cx, |app, _| app.sidebar_width = 330.);
    // The buttons of the debugger would cover the name of the file.
    view.update(cx, |app, _| app.debug.toolbar_position = Some((600., 36.)));

    open(cx, "demo.counter", 2);
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs[app.active].doc();
        doc.map(Document::language) == Some("counter")
    });
    key(cx, "f9");
    wait_for!(|app: &Workbench, _: &App| app.debug.points.iter().any(|point| point.line == 3));
    run(cx, "debug.watchAdd");
    typed(cx, &["c", "o", "u", "n", "t", "enter"]);
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some()
        && app.choices.iter().any(|item| item.title == "Debug Counter"));
    key(cx, "enter");
    let paused = |app: &Workbench, line| app.debug.frames.first().is_some_and(|at| at.line == line);
    wait_for!(|app: &Workbench, _: &App| paused(app, 1));
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| paused(app, 3));
    run(cx, "debug.evaluate");
    typed(cx, &["c", "o", "u", "n", "t", "escape", "enter"]);
    wait_for!(|app: &Workbench, _: &App| app.repl.output().back().is_some_and(|text| text == "7"));
    picture(cx, "debug").await;
    println!("Verified the pictures in the docs.");
}
