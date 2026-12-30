//! PDF files in the viewer of the system.
use super::*;
use crate::workbench::media::{Kind, player::Player, search};
use gpui::AsyncApp;

const PAGES: usize = 8;
pub(super) const BLUE: [u8; 3] = [26, 77, 204];
const RED: [u8; 3] = [204, 26, 26];
pub(super) const GREEN: [u8; 3] = [26, 153, 51];
const LINK: &str = "https://code-gpui.invalid/link";

/// A book with a square on the first page, which is a link, and one on the
/// last. A script runs when it opens.
pub(super) fn book(first: [u8; 3], script: &str) -> Vec<u8> {
    let kids: String = (0..PAGES)
        .map(|page| format!("{} 0 R ", 5 + page * 2))
        .collect();
    let mut parts = vec![
        "<< /Type /Catalog /Pages 2 0 R /OpenAction 4 0 R >>".to_owned(),
        format!("<< /Type /Pages /Kids [{kids}] /Count {PAGES} >>"),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        format!("<< /S /JavaScript /JS ({script}) >>"),
    ];
    for page in 0..PAGES {
        let square = |[r, g, b]: [u8; 3]| {
            let part = |color: u8| f32::from(color) / 255.;
            let (r, g, b) = (part(r), part(g), part(b));
            format!(" {r} {g} {b} rg 200 40 60 60 re f")
        };
        let (square, link) = match page {
            0 => (
                square(first),
                format!(
                    "/Annots [<< /Type /Annot /Subtype /Link /Rect [200 40 260 100] \
                     /Border [0 0 0] /A << /S /URI /URI ({LINK}) >> >>]"
                ),
            ),
            page if page == PAGES - 1 => (square(RED), String::new()),
            _ => Default::default(),
        };
        let text = format!("BT /F1 24 Tf 40 100 Td (Page {}) Tj ET{square}", page + 1);
        parts.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Contents {} 0 R \
             /Resources << /Font << /F1 3 0 R >> >> {link} >>",
            6 + page * 2
        ));
        parts.push(format!(
            "<< /Length {} >>\nstream\n{text}\nendstream",
            text.len()
        ));
    }
    let mut file = "%PDF-1.4\n".to_owned();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", parts.len() + 1);
    for (ix, part) in parts.iter().enumerate() {
        table += &format!("{:010} 00000 n \n", file.len());
        file += &format!("{} 0 obj\n{part}\nendobj\n", ix + 1);
    }
    let (start, size) = (file.len(), parts.len() + 1);
    file += &table;
    file += &format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n");
    file.into_bytes()
}

pub(super) fn launch(root: &Path) -> Launch {
    fs::write(root.join("notes.pdf"), "This is no PDF file.\n").unwrap();
    Launch::from_args([root.as_os_str().to_owned()]).unwrap()
}

fn active<'a>(app: &'a Workbench, cx: &'a App) -> Option<&'a Entity<Player>> {
    app.tabs.get(app.active)?.player(cx)
}

/// Pictures of the window leave out what the page looks like.
#[cfg(drawn_pages)]
pub(super) mod page {
    use super::*;
    use image::RgbaImage;
    use serde_json::json;

    pub async fn picture(view: &Entity<Workbench>, cx: &mut AsyncApp, name: &str) -> RgbaImage {
        let path = format!("target/smoke/{name}-page.png");
        // A page that just changes has no picture for a moment, and Edge can
        // forget to answer then.
        for _ in 0..50 {
            let (tell, told) = async_channel::bounded(1);
            view.read_with(cx, |app, cx| {
                let panel = active(app, cx).unwrap().read(cx).panel().unwrap();
                let done = move || {
                    let _ = tell.try_send(());
                };
                panel.picture(Path::new(&path), done).unwrap();
            });
            for _ in 0..100 {
                if told.try_recv().is_ok() {
                    if let Ok(picture) = image::open(&path) {
                        return picture.to_rgba8();
                    }
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }
        panic!("There is no picture for {name}");
    }

    /// How much of a picture has a color, and the middle of it.
    pub fn colored(picture: &RgbaImage, color: [u8; 3]) -> (u32, [u32; 2]) {
        let near = |a: u8, b: u8| a.abs_diff(b) < 12;
        let (mut count, mut low, mut high) = (0, [u32::MAX; 2], [0; 2]);
        for (x, y, pixel) in picture.enumerate_pixels() {
            if (0..3).all(|part| near(pixel[part], color[part])) {
                count += 1;
                low = [low[0].min(x), low[1].min(y)];
                high = [high[0].max(x), high[1].max(y)];
            }
        }
        (
            count,
            [0, 1].map(|side| low[side].min(high[side]).midpoint(high[side])),
        )
    }

    pub fn click(view: &Entity<Workbench>, cx: &mut AsyncApp, [x, y]: [f32; 2], control: bool) {
        for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
            let event = json!({
                "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1,
                "modifiers": if control { 2 } else { 0 },
            });
            send(view, cx, "Input.dispatchMouseEvent", event);
        }
    }

    pub fn press(view: &Entity<Workbench>, cx: &mut AsyncApp, key: &str, code: u32) {
        for kind in ["rawKeyDown", "keyUp"] {
            let event = json!({
                "type": kind, "key": key, "code": key, "windowsVirtualKeyCode": code,
            });
            send(view, cx, "Input.dispatchKeyEvent", event);
        }
    }

    fn send(view: &Entity<Workbench>, cx: &mut AsyncApp, method: &str, event: serde_json::Value) {
        view.read_with(cx, |app, cx| {
            let panel = active(app, cx).unwrap().read(cx).panel().unwrap();
            panel.devtools(method, &event).unwrap();
        });
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let root = &workspace::canonicalize(root).unwrap();
    let path = root.join("book.pdf");
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let address = format!("http://{}", server.local_addr().unwrap());
    // The script of a file does not run. This one would never end.
    let script = format!(
        r#"try \{{ this.submitForm\("{address}/form"\); \}} catch \(e\) \{{\}} \
           try \{{ app.launchURL\("{address}/url"\); \}} catch \(e\) \{{\}} \
           app.alert\("Hello"\); while \(true\) \{{\}}"#
    );
    fs::write(&path, book(BLUE, &script)).unwrap();
    let open = |cx: &mut AsyncApp, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(path, None, w, cx))
            .unwrap();
        draw(cx, "");
    };

    let finds = !cfg!(target_os = "linux") && !(cfg!(windows) && crate::webview::shows_files());
    open(cx, &path);
    view.read_with(cx, |app, cx| {
        let Some(Tab::Image(tab)) = app.tabs.get(app.active) else {
            panic!("no tab for the file");
        };
        assert_eq!((&*tab.title, tab.kind), ("book.pdf", Kind::Pdf));
        assert_eq!(
            app.tabs[app.active].custom_editor(),
            Some("vscode.pdfPreview")
        );
        assert!(app.pdf_command_listed(search::SAVE_AS, cx));
        assert_eq!(app.pdf_command_listed(search::FIND, cx), finds);
        assert!(!app.image_command_listed(media::ZOOM_IN, cx));
    });
    wait_until!(view, cx, |app: &Workbench, cx: &App| active(app, cx)
        .is_some_and(|player| player.read(cx).panel().is_some()));
    draw(cx, "pdf");

    #[cfg(drawn_pages)]
    {
        use crate::webview::{Offline, Panel};
        use image::RgbaImage;
        use page::*;
        use serde_json::json;
        // Wait until a color is in the page.
        macro_rules! wait_color {
            ($name:expr, $color:expr) => {{
                let mut found = (0, [0; 2]);
                let mut shown = RgbaImage::default();
                for _ in 0..100 {
                    draw(cx, "");
                    shown = picture(view, cx, $name).await;
                    found = colored(&shown, $color);
                    if found.0 > 1000 {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                }
                assert!(found.0 > 1000, "{} shows no {:?}", $name, $color);
                (shown, found.1)
            }};
        }

        let (shown, middle) = wait_color!("pdf", BLUE);
        assert_eq!(colored(&shown, RED).0, 0);

        // A click moves the focus into the document, and keys scroll it.
        let ratio = (view.downgrade())
            .update_in(cx, |_, w, _| w.scale_factor())
            .unwrap();
        let at = |[x, y]: [u32; 2]| [x as f32 / ratio, y as f32 / ratio];
        let beside = [middle[0], middle[1] * 2];
        // The page of a hidden window can miss the first clicks.
        macro_rules! again {
            ($act:expr, $done:expr) => {{
                let mut done = false;
                for _ in 0..20 {
                    $act;
                    cx.background_executor()
                        .timer(Duration::from_millis(500))
                        .await;
                    done = $done;
                    if done {
                        break;
                    }
                }
                assert!(done, "{}", stringify!($done));
            }};
        }
        again!(
            {
                click(view, cx, at(beside), false);
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                press(view, cx, "End", 35)
            },
            {
                let shown = picture(view, cx, "pdf-end").await;
                colored(&shown, RED).0 > 1000 && colored(&shown, BLUE).0 == 0
            }
        );
        // The page moves slowly to its start.
        again!(
            press(view, cx, "Home", 36),
            colored(&picture(view, cx, "pdf").await, BLUE).1 == middle
        );

        // Links ask first.
        again!(
            click(view, cx, at(middle), true),
            view.read_with(cx, |app, _| app.explorer.shown.contains(&LINK.into()))
        );

        // A browser without a window has no search for its documents.
        if finds {
            // Finding text goes to it. The list stays for the next match.
            let ask = |cx: &mut AsyncApp, text: &'static str| {
                view.downgrade()
                    .update_in(cx, |app, w, cx| {
                        app.query
                            .update(cx, |query, cx| query.set_value(text, w, cx));
                        app.filter(cx);
                    })
                    .unwrap();
                draw(cx, "");
            };
            let choose = |cx: &mut AsyncApp, ix: usize| {
                view.downgrade()
                    .update_in(cx, |app, w, cx| app.choose(ix, w, cx))
                    .unwrap();
                draw(cx, "");
            };
            let detail = |app: &Workbench| app.choices.first().map(|row| row.detail.clone());
            key(cx, "ctrl-f");
            view.read_with(cx, |app, _| {
                assert!(matches!(app.picker, Some(Picker::Pdf(_))))
            });
            ask(cx, "page 8");
            wait_until!(view, cx, |app: &Workbench, _: &App| detail(app).as_deref()
                == Some("1 of 1"));
            draw(cx, "pdf-find");
            wait_color!("pdf-find", RED);
            ask(cx, "Page");
            wait_until!(view, cx, |app: &Workbench, _: &App| detail(app)
                .is_some_and(
                    |text| text.ends_with(" of 8") && !text.starts_with('0')
                ));
            // The page takes the focus for a new search, but gives it back.
            cx.background_executor().timer(Duration::from_secs(1)).await;
            draw(cx, "");
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    assert!(matches!(app.picker, Some(Picker::Pdf(_))));
                    assert!(app.query.focus_handle(cx).is_focused(w));
                })
                .unwrap();
            let first = view.read_with(cx, |app, _| detail(app)).unwrap();
            let number: usize = first.split(' ').next().unwrap().parse().unwrap();
            let second = Some(format!("{} of 8", number % 8 + 1));
            choose(cx, 0);
            wait_until!(view, cx, |app: &Workbench, _: &App| detail(app) == second);
            choose(cx, 1);
            wait_until!(view, cx, |app: &Workbench, _: &App| detail(app).as_ref()
                == Some(&first));
            ask(cx, "nowhere");
            wait_until!(view, cx, |app: &Workbench, cx: &App| match &app.picker {
                Some(Picker::Pdf(menu)) =>
                    app.choices.is_empty() && menu.message(cx) == "No results",
                _ => false,
            });
            ask(cx, "Page");
            wait_until!(view, cx, |app: &Workbench, _: &App| !app.choices.is_empty());
            key(cx, "escape");
            let found = |app: &Workbench, cx: &App| active(app, cx).unwrap().read(cx).found();
            view.read_with(cx, |app, cx| {
                assert!(app.picker.is_none());
                assert_eq!(found(app, cx), None);
            });
            // The next match follows without the input.
            key(cx, "f3");
            wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
                .is_some());
            // The new search tells its first match, and goes to the next one.
            cx.background_executor().timer(Duration::from_secs(1)).await;
            draw(cx, "");
            let before = view.read_with(cx, found);
            key(cx, "shift-f3");
            wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
                != before);
            view.read_with(cx, |app, _| assert!(app.picker.is_none()));
        }

        // Nothing left the computer, but another page would have.
        let picture = |name: &str| format!(r#"<img src="{address}/{name}">"#);
        let panels = view
            .downgrade()
            .update_in(cx, |_, w, cx| {
                let (links, _) = async_channel::bounded(1);
                let scripts = Offline {
                    scripts: true,
                    ..Default::default()
                };
                let offline = Panel::offline(w, cx, &picture("offline"), scripts, links, |_| {});
                let online = Panel::new(w, cx, &picture("online"), true, vec![], |_| {});
                [offline.unwrap(), online.unwrap()]
            })
            .unwrap();
        let mut asked = vec![];
        for _ in 0..100 {
            while let Ok((mut stream, _)) = server.accept() {
                use std::io::Read;
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut text = [0; 512];
                let length = stream.read(&mut text).unwrap_or(0);
                let text = String::from_utf8_lossy(&text[..length]);
                asked.extend(text.split(' ').nth(1).map(str::to_owned));
            }
            if asked.iter().any(|path| path == "/online") {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }
        drop(panels);
        assert_eq!(asked, ["/online"]);

        // Half of a new file does not replace the old one.
        let new = book(GREEN, "");
        fs::write(&path, &new[..new.len() / 2]).unwrap();
        cx.background_executor().timer(Duration::from_secs(2)).await;
        draw(cx, "");
        let shown = page::picture(view, cx, "pdf-half").await;
        assert_eq!(colored(&shown, GREEN).0, 0);
        assert!(colored(&shown, [255; 3]).0 > 1000);
        fs::write(&path, &new).unwrap();
        wait_color!("pdf-changed", GREEN);

        // The viewer goes by what is in a file, not by its name.
        let art = root.join("art.ai");
        fs::write(&art, book(BLUE, "")).unwrap();
        view.update(cx, |app, _| {
            app.settings.user["workbench.editorAssociations"] =
                json!({"*.ai": "vscode.pdfPreview"});
        });
        open(cx, &art);
        wait_until!(view, cx, |app: &Workbench, cx: &App| active(app, cx)
            .is_some_and(|player| player.read(cx).panel().is_some()));
        wait_color!("pdf-other", BLUE);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.close(app.active, w, cx))
            .unwrap();
        draw(cx, "");
        view.read_with(cx, |app, _| {
            assert_eq!(app.tabs[app.active].path(), Some(&*path));
        });
    }

    // WebKit doesn't tell how many matches there are.
    #[cfg(target_os = "macos")]
    {
        let ask = |cx: &mut AsyncApp, text: &'static str| {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.query
                        .update(cx, |query, cx| query.replace_all(text, w, cx));
                })
                .unwrap();
            draw(cx, "");
        };
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(search::FIND), w, cx))
            .unwrap();
        // The file can come a moment later than its page.
        let mut found = false;
        for _ in 0..20 {
            for text in ["", "Page 8"] {
                ask(cx, text);
            }
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            draw(cx, "");
            found = view.read_with(cx, |app, _| app.choices.len() == 2);
            if found {
                break;
            }
        }
        assert!(found, "the text is in the file");
        view.read_with(cx, |app, _| assert_eq!(app.choices[0].detail, ""));
        ask(cx, "nowhere");
        wait_until!(view, cx, |app: &Workbench, cx: &App| match &app.picker {
            Some(Picker::Pdf(menu)) => app.choices.is_empty() && menu.message(cx) == "No results",
            _ => false,
        });
        key(cx, "escape");
    }

    // Other files have a message until they are right.
    let notes = root.join("notes.pdf");
    open(cx, &notes);
    wait_until!(view, cx, |app: &Workbench, cx: &App| {
        let player = active(app, cx).unwrap().read(cx);
        player.trouble() == Some("The file is not a valid PDF document.")
    });
    draw(cx, "pdf-broken");
    fs::write(&notes, book(GREEN, "")).unwrap();
    wait_until!(view, cx, |app: &Workbench, cx: &App| {
        let player = active(app, cx).unwrap().read(cx);
        player.trouble().is_none() && player.panel().is_some()
    });
    #[cfg(drawn_pages)]
    {
        draw(cx, "");
        cx.background_executor().timer(Duration::from_secs(1)).await;
        key(cx, "ctrl-w");
        view.read_with(cx, |app, _| {
            assert_eq!(app.tabs[app.active].path(), Some(&*path));
        });
    }

    // A setting still opens them another way.
    view.update(cx, |app, _| {
        app.settings.user["workbench.editorAssociations"] = serde_json::json!({"*.pdf": "default"});
        assert_eq!(app.opens_as_media(&notes), None);
    });
    #[cfg(drawn_pages)]
    {
        open(cx, &notes);
        wait_until!(view, cx, |app: &Workbench, cx: &App| {
            let tab = &app.tabs[app.active];
            tab.path() == Some(&*notes) && tab.player(cx).is_none()
        });
        draw(cx, "pdf-text");
    }
    println!(
        "Verified PDF files: keys, links that ask, matches of a text, changes on disk, files that are no PDF, a script that does nothing, and pages without a network."
    );
}
