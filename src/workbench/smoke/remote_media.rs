//! Sounds, videos, PDF files and pictures of "another computer". The pages
//! read them bit by bit over the connection.
use super::*;
use crate::{
    remote,
    workbench::media::{
        carousel::{self, Carousel},
        player::Player,
    },
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gpui::AsyncApp;
use image::{Rgba, RgbaImage};

/// The folder as the window knows it, and where it really is.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let real = workspace::canonicalize(Path::new(&there))
        .unwrap()
        .join("files");
    let path = real.to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), real)
}

pub(super) fn launch(cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Restricted Mode");
    let (folder, there) = folder();
    fs::create_dir_all(there.join("reel")).unwrap();
    let clip = include_str!("clip.txt").replace('\n', "");
    let clip = STANDARD.decode(clip).unwrap();
    for (name, bytes) in [
        ("song & more #1.wav", players_probe::silence(30)),
        (
            "list.mp4",
            b"#EXTM3U\nhttps://code-gpui.invalid/a.ts\n".to_vec(),
        ),
        ("book.pdf", pdf_probe::book(pdf_probe::BLUE, "")),
        ("notes.pdf", b"This is no PDF file.\n".to_vec()),
        ("clip.webm", clip.clone()),
        ("reel/2.webm", clip),
        ("reel/notes.txt", b"notes\n".to_vec()),
    ] {
        fs::write(there.join(name), bytes).unwrap();
    }
    for (name, color) in [("1.png", [200, 40, 40]), ("3.png", [40, 160, 60])] {
        let [r, g, b] = color;
        let picture = RgbaImage::from_pixel(90, 60, Rgba([r, g, b, 255]));
        picture.save(there.join("reel").join(name)).unwrap();
    }
    let extension = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![extension],
        disable_extensions: false,
    }
}

fn page(app: &Workbench) -> Option<&Entity<Carousel>> {
    match app.tabs.get(app.active)? {
        Tab::Carousel(page) => Some(&page.carousel),
        _ => None,
    }
}

fn player<'a>(app: &'a Workbench, cx: &'a App) -> Option<&'a Entity<Player>> {
    match page(app) {
        Some(carousel) => carousel.read(cx).player(),
        None => app.tabs.get(app.active)?.player(cx),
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
    // Wait until the page is as wanted.
    macro_rules! wait_page {
        ($wanted:expr) => {{
            let wanted = $wanted;
            let mut state = Value::Null;
            for _ in 0..300 {
                state = players_probe::ask_page(view, cx, players_probe::STATE, player).await;
                if !state.is_null() && wanted(&state) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                draw(cx, "");
            }
            assert!(!state.is_null() && wanted(&state), "{state:#}");
            state
        }};
    }
    let (folder, there) = &folder();
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = folder.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let bytes = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| app.played_bytes(cx));
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == distant::Reach::Here);
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !app.trust.prompting);
    wait_for!(|app: &Workbench, _: &App| app.is_settled()
        && app.workspace.position(&folder.join("book.pdf")).is_some());

    // The file opens as soon as its answer is here.
    let titled = |wanted: &'static str| {
        move |app: &Workbench, _: &App| {
            let tab = app.tabs.get(app.active);
            app.picker.is_none() && matches!(tab, Some(Tab::Image(page)) if &*page.title == wanted)
        }
    };

    // Sound plays from any place, and the file is read again after a change.
    let song = "song & more #1.wav";
    open(cx, song);
    wait_for!(titled(song));
    let state = wait_page!(|s: &Value| s["ready"].as_u64() >= Some(1));
    assert_eq!(
        (&state["kind"], &state["length"], &state["failure"]),
        (&json!("audio"), &json!(30), &json!(false))
    );
    assert_eq!(bytes(cx), Some(5_292_044));
    let go = "document.querySelector('audio').currentTime = 25";
    players_probe::ask_page(view, cx, go, player).await;
    wait_page!(|s: &Value| s["at"] == 25 && s["seeking"] == false && s["ready"] == 4);
    draw(cx, "remote-media-sound");
    fs::write(there.join(song), players_probe::silence(2)).unwrap();
    wait_page!(|s: &Value| s["length"] == 2 && s["at"] == 0);
    draw(cx, "");
    assert_eq!(bytes(cx), Some(352_844));
    let play = "(() => { document.querySelector('audio').play(); })()";
    players_probe::ask_page(view, cx, play, player).await;
    wait_page!(|s: &Value| s["at"].as_f64() > Some(0.2));

    // Videos, and one that is only a list of addresses.
    open(cx, "clip.webm");
    wait_for!(titled("clip.webm"));
    let state = wait_page!(|s: &Value| s["ready"].as_u64() >= Some(1));
    assert_eq!(
        (&state["size"], &state["warning"]),
        (&json!([64, 48]), &json!(""))
    );
    draw(cx, "remote-media-video");
    players_probe::picture_of(view, cx, "remote-media-video", player).await;
    open(cx, "list.mp4");
    wait_for!(titled("list.mp4"));
    wait_page!(|s: &Value| s["failure"] == true);

    // PDF files.
    open(cx, "notes.pdf");
    wait_for!(|app: &Workbench, cx: &App| {
        let trouble = player(app, cx).and_then(|player| player.read(cx).trouble());
        trouble == Some("The file is not a valid PDF document.")
    });
    open(cx, "book.pdf");
    wait_for!(|app: &Workbench, cx: &App| player(app, cx)
        .is_some_and(|player| player.read(cx).panel().is_some()));
    draw(cx, "remote-media-pdf");
    #[cfg(drawn_pages)]
    for (color, name) in [
        (pdf_probe::BLUE, "remote-media-pdf"),
        (pdf_probe::GREEN, "remote-media-pdf-again"),
    ] {
        let mut found = 0;
        for _ in 0..100 {
            draw(cx, "");
            let shown = pdf_probe::page::picture(view, cx, name).await;
            found = pdf_probe::page::colored(&shown, color).0;
            if found > 1000 {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }
        assert!(found > 1000, "{name} shows no {color:?}");
        fs::write(
            there.join("book.pdf"),
            pdf_probe::book(pdf_probe::GREEN, ""),
        )
        .unwrap();
    }

    // The pictures and videos of a folder.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_side(Sidebar::Explorer, w, cx);
            app.workspace.reveal(&folder.join("reel"));
            app.explorer.selection.single(Some(folder.join("reel")));
            w.focus(&app.explorer.focus, cx);
            app.command(&Cmd(carousel::OPEN), w, cx);
        })
        .unwrap();
    let shows = |wanted: &'static str| {
        move |app: &Workbench, cx: &App| {
            page(app).is_some_and(|page| {
                let carousel = page.read(cx);
                let ready = match (carousel.viewer(), carousel.player()) {
                    (Some(viewer), _) if wanted.ends_with("png") => {
                        viewer.read(cx).shown().is_some() && !viewer.read(cx).waits()
                    }
                    (_, player) => player.is_some_and(|it| it.read(cx).panel().is_some()),
                };
                ready && name(carousel.file()) == wanted
            })
        }
    };
    draw(cx, "");
    wait_for!(shows("1.png"));
    wait_for!(|app: &Workbench, cx: &App| page(app).unwrap().read(cx).small() == [2, 0]);
    draw(cx, "remote-media-reel");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let page = page(app).unwrap().clone();
            w.focus(&gpui::Focusable::focus_handle(page.read(cx), cx), cx);
        })
        .unwrap();
    draw(cx, "");
    key(cx, "right");
    draw(cx, "");
    wait_for!(shows("2.webm"));
    wait_page!(|s: &Value| s["ready"].as_u64() >= Some(1));

    // Copies, over there and to this computer.
    view.update(cx, |app, cx| {
        app.write_preference(false, "files.simpleDialog.enable", json!(true), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    let write = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let query = app.query.clone();
                query.update(cx, |query, cx| query.replace_all(text.to_owned(), w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let ready = |app: &Workbench, _: &App| match &app.picker {
        Some(Picker::Path(dialog)) => dialog.busy.is_none() && !dialog.rows.is_empty(),
        _ => false,
    };
    open(cx, "clip.webm");
    wait_for!(titled("clip.webm"));
    run(cx, "saveAs");
    wait_for!(ready);
    draw(cx, "remote-media-save");
    write(cx, &format!("{}/copy.webm", remote::label(folder)));
    key(cx, "enter");
    wait_for!(titled("copy.webm"));
    let clip = fs::read(there.join("clip.webm")).unwrap();
    assert_eq!(fs::read(there.join("copy.webm")).unwrap(), clip);
    let state = wait_page!(|s: &Value| s["ready"].as_u64() >= Some(1));
    assert_eq!(state["size"], json!([64, 48]));
    let own = root.join("own.webm");
    let (copied, target) = (folder.join("copy.webm"), own.clone());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.copy_image(copied, target, w, cx))
        .unwrap();
    wait_for!(titled("own.webm"));
    assert_eq!(fs::read(own).unwrap(), clip);
    wait_page!(|s: &Value| s["ready"].as_u64() >= Some(1));
    println!(
        "Verified sounds, videos, PDF files and pictures of another computer: they play from any place, follow changes, and have copies there and here."
    );
}
