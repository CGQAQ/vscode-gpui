//! Markdown previews as someone uses them. Clicks and pictures of the pages
//! come from WebView2 itself, so other platforms leave those parts out.
use super::*;
use gpui::AsyncApp;

fn guide() -> String {
    let mut text = "# Guide\n\n[End](#the-end) and [more](more.md#second).\n\n\
        ```js\nconst name = \"x\"; // note\n```\n\n\
        ![dot](dot.png) ![local](http://localhost:9/a.png)\n\n\
        <script>window.ran = true</script>\n\n"
        .to_owned();
    for part in 1..60 {
        text += &format!("## Part {part}\n\nWords of part {part}.\n\n");
    }
    text + "## The end\n\nLast words.\n"
}

pub(super) fn prepare(root: &Path) {
    fs::create_dir_all(root.join(".vscode")).unwrap();
    fs::write(
        root.join(".vscode/settings.json"),
        r#"{"markdown.styles":["my.css"],"markdown.preview.fontSize":17,
        "markdown.preview.doubleClickToSwitchToEditor":true}"#,
    )
    .unwrap();
    fs::write(root.join("my.css"), "h1 { color: rgb(1, 2, 3) }").unwrap();
    fs::write(root.join("dot.png"), crate::registry::details::TEST_PNG).unwrap();
    fs::write(root.join("guide.md"), guide()).unwrap();
    fs::write(root.join("more.md"), "# More\n\ntext\n\n## Second\n\nend\n").unwrap();
}

pub(super) struct Page<'a> {
    pub view: &'a Entity<Workbench>,
    pub id: String,
}

impl Page<'_> {
    fn with<T>(&self, cx: &mut AsyncApp, f: impl FnOnce(&WebPane) -> T) -> T {
        self.view.read_with(cx, |app, _| {
            f(app.tabs[app.panel_index(&self.id).unwrap()].pane().unwrap())
        })
    }

    pub async fn ask(&self, cx: &mut AsyncApp, js: &str) -> Value {
        let (tx, rx) = async_channel::bounded(1);
        self.with(cx, |pane| {
            let answer = move |text| {
                let _ = tx.try_send(text);
            };
            pane.panel.probe(js, answer).unwrap();
        });
        serde_json::from_str(&rx.recv().await.unwrap()).unwrap_or(Value::Null)
    }

    pub async fn until(&self, cx: &mut AsyncApp, js: &str) {
        for _ in 0..375 {
            if self.ask(cx, js).await == json!(true) {
                return;
            }
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
        let text = "[document.body?.innerText.slice(0, 300), scrollY, document.activeElement?.id]";
        panic!("{js}: {}", self.ask(cx, text).await);
    }

    #[cfg(drawn_pages)]
    async fn devtools(&self, cx: &mut AsyncApp, method: &str, params: Value) -> Value {
        let reply = self.with(cx, |pane| pane.panel.devtools(method, &params).unwrap());
        serde_json::from_str(&reply.recv().await.unwrap()).unwrap()
    }

    #[cfg(drawn_pages)]
    pub async fn picture(&self, cx: &mut AsyncApp, name: &str) {
        use base64::Engine;
        let shot = self.devtools(cx, "Page.captureScreenshot", json!({})).await;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(shot["data"].as_str().unwrap())
            .unwrap();
        fs::write(format!("target/smoke/{name}.png"), bytes).unwrap();
    }

    /// A key for the page, with what it writes. A letter that writes nothing comes with Control.
    #[cfg(drawn_pages)]
    pub async fn key(&self, cx: &mut AsyncApp, key: &str, code: u32, text: Option<&str>) {
        let control = if text.is_none() && key.len() == 1 {
            2
        } else {
            0
        };
        let place = match key {
            " " => "Space".to_owned(),
            letter if letter.len() == 1 => format!("Key{}", letter.to_uppercase()),
            _ => key.to_owned(),
        };
        for kind in ["keyDown", "keyUp"] {
            let mut event = json!({"type": kind, "key": key, "code": place,
                "windowsVirtualKeyCode": code, "modifiers": control});
            if let Some(text) = text.filter(|_| kind == "keyDown") {
                event["text"] = text.into();
            }
            self.devtools(cx, "Input.dispatchKeyEvent", event).await;
        }
    }

    #[cfg(drawn_pages)]
    pub async fn click(&self, cx: &mut AsyncApp, element: &str, count: usize) {
        self.press(cx, element, "left", count).await;
    }

    #[cfg(drawn_pages)]
    async fn press(&self, cx: &mut AsyncApp, element: &str, button: &str, count: usize) {
        let place = format!(
            "(() => {{ const at = {element}.getBoundingClientRect(); return [at.x + Math.min(4, at.width / 2), at.y + at.height / 2]; }})()"
        );
        let place = self.ask(cx, &place).await;
        for clicks in 1..=count {
            for kind in ["mousePressed", "mouseReleased"] {
                let event = json!({"type":kind,"x":place[0],"y":place[1],
                    "button":button,"clickCount":clicks});
                self.devtools(cx, "Input.dispatchMouseEvent", event).await;
            }
        }
    }

    #[cfg(drawn_pages)]
    pub async fn menu(&self, cx: &mut AsyncApp, element: &str) -> menus::Shown {
        let view = self.view;
        view.update(cx, |app, _| app.contributions.shown = None);
        self.press(cx, element, "right", 1).await;
        wait_until!(view, cx, |a: &Workbench, _: &App| {
            a.contributions.shown.is_some()
        });
        view.update(cx, |app, _| app.contributions.shown.take().unwrap())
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
    let path = root.join("guide.md");
    let palette =
        |a: &Workbench, cx: &App, id: &str| a.palette_entries(cx).any(|(c, _)| c.id == id);
    let title = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let focus = app.binding_focus(w, cx);
                let buttons = app.editor_title_actions(600., focus, cx);
                let found = buttons.iter().find(|b| b.tooltip.contains(name));
                let found = found.unwrap_or_else(|| {
                    let names: Vec<_> = buttons.iter().map(|b| &b.tooltip).collect();
                    panic!("{name}: {names:?}")
                });
                let command = found.command.pick(Default::default()).unwrap();
                app.run_editor_title(command, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &str| view.read_with(cx, |app, _| app.execute(id));
    let place = |cx: &mut AsyncApp, line: usize| {
        view.update(cx, |app, cx| {
            let at = Pos { line, character: 0 };
            app.set_selection(app.active, at, at, cx);
        });
        draw(cx, "");
    };
    #[cfg(drawn_pages)]
    let line = |app: &Workbench| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        doc.map(|doc| doc.selection.1.line)
    };
    let pages = |app: &Workbench, kind: &str| -> Vec<String> {
        let panes = app.tabs.iter().filter_map(Tab::pane);
        panes
            .filter(|pane| pane.view_type.as_deref() == Some(kind))
            .map(|pane| pane.id.clone())
            .collect()
    };

    // A preview to the side, with the styles of the folder and colored code.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&path, None, w, cx));
        })
        .unwrap();
    wait_for!(
        |a: &Workbench, cx: &App| palette(a, cx, "markdown.showPreviewToSide")
            && a.editor_title_actions(600., 0, cx)
                .iter()
                .any(|b| b.tooltip.contains("Preview"))
    );
    key(cx, "cmd-k");
    key(cx, "v");
    wait_for!(|a: &Workbench, cx: &App| a.groups.len() == 2
        && pages(a, "markdown.preview").len() == 1
        && palette(a, cx, "markdown.showSource"));
    draw(cx, "");
    let page = |cx: &mut AsyncApp, kind: &str, ix: usize| Page {
        view,
        id: view.read_with(cx, |app, _| pages(app, kind)[ix].clone()),
    };
    let side = page(cx, "markdown.preview", 0);
    side.until(cx, "document.querySelector('h1')?.textContent === 'Guide'")
        .await;
    side.until(
        cx,
        "getComputedStyle(document.querySelector('h1')).color === 'rgb(1, 2, 3)'",
    )
    .await;
    side.until(cx, "document.querySelector('.hljs-keyword')?.textContent === 'const' && \
        getComputedStyle(document.querySelector('.hljs-keyword')).color !== getComputedStyle(document.body).color").await;
    side.until(
        cx,
        "getComputedStyle(document.body).fontSize === '17px' && \
        document.querySelector('img[alt=dot]').naturalWidth > 0",
    )
    .await;
    // The policy blocks scripts and insecure images, and the page says so.
    side.until(
        cx,
        "!!document.getElementById('code-csp-warning') && window.ran === undefined",
    )
    .await;
    draw(cx, "markdown-preview-side");
    #[cfg(drawn_pages)]
    side.picture(cx, "markdown-preview-page").await;
    let icon = |app: &Workbench, _: &App| {
        let pane = &app.tabs[app.panel_index(&side.id).unwrap()].pane().unwrap();
        pane.icon.art(&app.product_icons).is_some()
    };
    wait_for!(icon);

    // The page follows the text, and the text follows the page.
    title(cx, "Open Source File");
    wait_for!(
        |a: &Workbench, cx: &App| a.active_path() == Some(path.as_path())
            && palette(a, cx, "markdown.showPreviewToSide")
    );
    let far = guide().lines().position(|l| l == "## Part 40").unwrap();
    place(cx, far);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let to = json!({"lineNumber":far,"at":"top"});
            app.editor_command("revealLine", &to, false, w, cx);
        })
        .unwrap();
    draw(cx, "");
    side.until(cx, "scrollY > 1000").await;
    side.until(
        cx,
        "document.querySelector('.code-active-line')?.textContent.startsWith('Part 40') === true",
    )
    .await;
    let top = |app: &Workbench, cx: &App| {
        let state = app.tabs[app.active].editor().unwrap().read(cx);
        -f32::from(state.scroll_offset().y) / f32::from(state.line_height().unwrap())
    };
    let before = view.read_with(cx, top);
    assert!(before > 30., "{before}");
    cx.background_executor()
        .timer(Duration::from_millis(400))
        .await;
    side.ask(cx, "scrollTo(0, 0)").await;
    for _ in 0..100 {
        if view.read_with(cx, top) < 5. {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
        draw(cx, "");
    }
    assert!(view.read_with(cx, top) < 5.);

    // An unsaved edit reaches the page without a new page.
    side.ask(cx, "window.sameDocument = true").await;
    place(cx, 0);
    key(cx, "end");
    key(cx, "x");
    side.until(
        cx,
        "document.querySelector('h1').textContent === 'Guidex' && window.sameDocument",
    )
    .await;

    #[cfg(drawn_pages)]
    {
        // A double click opens the source at that line.
        let third = guide()
            .lines()
            .position(|l| l == "Words of part 2.")
            .unwrap();
        let words = format!("document.querySelector('p[data-line=\"{third}\"]')");
        side.ask(cx, &format!("{words}.scrollIntoView({{block:'center'}})"))
            .await;
        side.click(cx, &words, 2).await;
        wait_for!(|a: &Workbench, _: &App| line(a) == Some(third));
        // A link within the page scrolls, and the address stays.
        let link = "document.querySelector('a[href=\"#the-end\"]')";
        side.ask(cx, "scrollTo(0, 0)").await;
        side.click(cx, link, 1).await;
        side.until(cx, "scrollY > 2000 && location.hash === ''")
            .await;

        // The menu of the page has entries for what is under the pointer.
        let choose = |cx: &mut AsyncApp, action: &menus::PageCommand| {
            let action = action.clone();
            view.downgrade()
                .update_in(cx, |_, w, cx| w.dispatch_action(Box::new(action), cx))
                .unwrap();
        };
        side.ask(cx, "scrollTo(0, 0)").await;
        let (place, items) = side.menu(cx, "document.querySelector('h1')").await;
        let titles: Vec<_> = items.iter().map(|(title, _)| title.as_str()).collect();
        assert_eq!(titles, ["Cut", "Copy", "Paste"]);
        let at = side.with(cx, |pane| pane.panel.origin());
        assert!(at.x > px(100.) && place.x > at.x && place.y > at.y);
        // Without a selection this doesn't reach the clipboard.
        let listen = "getSelection().removeAllRanges(); addEventListener('copy', () => window.copies = true)";
        side.ask(cx, listen).await;
        assert_eq!(side.ask(cx, "getSelection().toString()").await, json!(""));
        choose(cx, &items[1].1);
        side.until(cx, "window.copies === true").await;

        let stub = "navigator.clipboard.write = async ([item]) => {
            window.copied = [item.types, (await item.getType('image/png')).size > 60];
        }";
        side.ask(cx, stub).await;
        let picture = "document.querySelector('img[alt=dot]')";
        let (_, items) = side.menu(cx, picture).await;
        let titles: Vec<_> = items.iter().map(|(title, _)| title.as_str()).collect();
        assert_eq!(titles, ["Copy Image", "Open Image"]);
        choose(cx, &items[0].1);
        side.until(
            cx,
            "JSON.stringify(window.copied) === '[[\"image/png\"],true]'",
        )
        .await;
        let allowed = "navigator.permissions.query({ name: 'clipboard-write' }).then(p => window.writes = p.state)";
        side.ask(cx, allowed).await;
        side.until(cx, "window.writes === 'granted'").await;
        let dot = root.join("dot.png");
        choose(cx, &items[1].1);
        wait_for!(|a: &Workbench, _: &App| a.image_index(&dot).is_some());
        draw(cx, "markdown-preview-image");
        view.read_with(cx, |app, _| assert_eq!(app.toast, None));
        key(cx, "cmd-w");
        wait_for!(|a: &Workbench, _: &App| a.image_index(&dot).is_none());
    }

    // The find widget of the page.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let ix = app.panel_index(&side.id).unwrap();
            app.activate(ix, w, cx);
        })
        .unwrap();
    draw(cx, "");
    let find = |app: &Workbench| {
        let pane = app.tabs[app.active].pane()?;
        let find = pane.shown_find()?;
        Some(find.found)
    };
    key(cx, "cmd-f");
    assert_eq!(view.read_with(cx, |app, _| find(app)), Some(false));
    for letter in ["l", "a", "s", "t"] {
        key(cx, letter);
    }
    wait_for!(|a: &Workbench, _: &App| find(a) == Some(true));
    draw(cx, "markdown-preview-find");
    #[cfg(drawn_pages)]
    side.picture(cx, "markdown-preview-found").await;
    key(cx, "z");
    wait_for!(|a: &Workbench, _: &App| find(a) == Some(false));
    key(cx, "backspace");
    wait_for!(|a: &Workbench, _: &App| find(a) == Some(true));
    key(cx, "enter");
    key(cx, "shift-enter");
    key(cx, "escape");
    let closed = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            let pane = app.tabs[app.active].pane().unwrap();
            find(app).is_none() && pane.panel.focus_handle(cx).is_focused(w)
        })
        .unwrap();
    assert!(closed);
    draw(cx, "");

    // Links to other files show them in the same preview, at the heading.
    side.ask(cx, "document.querySelector('a[href^=\"more.md\"]').click()")
        .await;
    side.until(cx, "document.querySelector('h1')?.textContent === 'More'")
        .await;
    assert_eq!(
        view.read_with(cx, |app, _| pages(app, "markdown.preview").len()),
        1
    );

    // A second preview that is locked keeps its file.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
        .unwrap();
    draw(cx, "");
    side.until(cx, "document.querySelector('h1')?.textContent === 'Guidex'")
        .await;
    run(cx, "markdown.showLockedPreviewToSide");
    wait_for!(|a: &Workbench, _: &App| pages(a, "markdown.preview").len() == 2);
    draw(cx, "");
    let locked = page(cx, "markdown.preview", 1);
    locked
        .until(cx, "document.querySelector('h1')?.textContent === 'Guidex'")
        .await;
    assert!(locked.with(cx, |pane| pane.title.starts_with("[Preview]")));

    // The question about security, asked by its command.
    run(cx, "markdown.showPreviewSecuritySelector");
    wait_for!(
        |a: &Workbench, _: &App| a.choices.len() == 6 && a.choices[0].title.contains("Strict")
    );
    draw(cx, "markdown-preview-security");
    key(cx, "escape");

    // An editor turns into its preview and back. The file is in two groups,
    // and the other one keeps its text.
    let source = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.index(&path).unwrap();
                app.activate(ix, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    source(cx);
    wait_for!(|a: &Workbench, cx: &App| palette(a, cx, "markdown.reopenAsPreview"));
    let editors = |a: &Workbench| {
        let editors = a.tabs.iter().filter(|tab| tab.path() == Some(&path));
        editors.count()
    };
    assert_eq!(view.read_with(cx, |app, _| editors(app)), 2);
    key(cx, "cmd-shift-v");
    wait_for!(|a: &Workbench, cx: &App| {
        matches!(&a.tabs[a.active], Tab::Custom(page) if page.path == path)
            && palette(a, cx, "markdown.reopenAsSource")
    });
    draw(cx, "markdown-preview-in-place");
    let own = page(cx, "vscode.markdown.preview.editor", 0);
    own.until(cx, "document.querySelector('h1')?.textContent === 'Guidex'")
        .await;
    key(cx, "cmd-shift-v");
    wait_for!(
        |a: &Workbench, _: &App| matches!(&a.tabs[a.active], Tab::Doc(doc)
        if doc.path.as_deref() == Some(path.as_path()) && doc.text.starts_with("# Guidex"))
    );
    assert_eq!(view.read_with(cx, |app, _| editors(app)), 2);
    assert_eq!(fs::read_to_string(&path).unwrap(), guide());
    println!(
        "Verified Markdown previews with styles, scrolling both ways, clicks, find, links, locks and security."
    );
}
