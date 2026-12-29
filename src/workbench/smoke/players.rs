//! Sound and videos in a page.
use super::*;
use crate::workbench::media::{Kind, player::Player};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gpui::AsyncApp;
use image::{Rgba, RgbaImage};
use serde_json::{Value, json};

const RATE: u32 = 44_100;

/// Silence for so many seconds.
pub(super) fn silence(seconds: u32) -> Vec<u8> {
    let format = [
        &[1, 0, 2, 0][..],
        &RATE.to_le_bytes(),
        &(RATE * 4).to_le_bytes(),
        &[4, 0, 16, 0],
    ];
    sound(&format.concat(), &vec![0; (RATE * 4 * seconds) as usize])
}

fn sound(format: &[u8], data: &[u8]) -> Vec<u8> {
    let size = |part: &[u8]| (part.len() as u32).to_le_bytes();
    let whole = (data.len() + format.len() + 20) as u32;
    let head = [
        &b"RIFF"[..],
        &whole.to_le_bytes(),
        b"WAVEfmt ",
        &size(format),
    ];
    [&head.concat(), format, b"data", &size(data), data].concat()
}

pub(super) fn launch(root: &Path) -> Launch {
    fs::write(root.join("song.wav"), silence(30)).unwrap();
    // Four bits for each sample, which browsers don't know.
    let format = [
        0x11, 0, 1, 0, 0x40, 0x1f, 0, 0, 0xd7, 0x0f, 0, 0, 0, 1, 4, 0, 2, 0, 0xf9, 1,
    ];
    fs::write(root.join("old.wav"), sound(&format, &[0; 4096])).unwrap();
    fs::write(root.join("broken.mp3"), "This is no sound.\n").unwrap();
    let list = "#EXTM3U\n#EXTINF:5,\nhttps://code-gpui.invalid/a.ts\n";
    fs::write(root.join("list.mp4"), list).unwrap();
    let clip = include_str!("clip.txt").replace('\n', "");
    let clip = STANDARD.decode(clip).unwrap();
    fs::write(root.join("clip.webm"), &clip).unwrap();
    let reel = root.join("reel");
    fs::create_dir(&reel).unwrap();
    for name in ["2.webm", "3.webm"] {
        fs::write(reel.join(name), &clip).unwrap();
    }
    for (name, color) in [("1.png", [200, 40, 40]), ("4.png", [40, 160, 60])] {
        let [r, g, b] = color;
        let picture = RgbaImage::from_pixel(90, 60, Rgba([r, g, b, 255]));
        picture.save(reel.join(name)).unwrap();
    }
    Launch::from_args([root.as_os_str().to_owned()]).unwrap()
}

fn active<'a>(app: &'a Workbench, cx: &'a App) -> Option<&'a Entity<Player>> {
    app.tabs.get(app.active)?.player(cx)
}

/// What a script finds in the page.
pub(super) async fn ask(view: &Entity<Workbench>, cx: &mut AsyncApp, js: &str) -> Value {
    ask_page(view, cx, js, active).await
}

/// The same for the page of a certain player.
pub(super) async fn ask_page(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    js: &str,
    player: impl for<'a> Fn(&'a Workbench, &'a App) -> Option<&'a Entity<Player>>,
) -> Value {
    let (tell, told) = async_channel::bounded(1);
    let asked = view.read_with(cx, |app, cx| {
        let panel = player(app, cx).and_then(|player| player.read(cx).panel());
        let asked = panel.map(|panel| {
            panel.probe(js, move |found| {
                let _ = tell.try_send(found);
            })
        });
        matches!(asked, Some(Ok(())))
    });
    if !asked {
        return Value::Null;
    }
    let found = told.recv().await.unwrap_or_default();
    serde_json::from_str(&found).unwrap_or_default()
}

pub(super) const STATE: &str = r#"(() => {
    const media = document.querySelector("audio, video"), body = document.body;
    const box = media.getBoundingClientRect();
    const seen = item => !!item && getComputedStyle(item).display !== "none";
    return {
        kind: media.localName, ready: media.readyState, length: media.duration,
        at: media.currentTime, seeking: media.seeking, paused: media.paused,
        attributes: media.getAttributeNames().filter(name => name !== "src").join(" "),
        size: [media.videoWidth, media.videoHeight],
        shown: seen(media), failure: seen(document.getElementById("failure")),
        text: document.getElementById("failure").textContent,
        warning: document.getElementById("warning").textContent,
        // How far it is from the middle, and what it takes of the page.
        middle: [box.left + box.right - innerWidth, box.top + box.bottom - innerHeight].map(Math.round),
        part: [box.width / innerWidth, box.height / innerHeight],
        colors: [body, ...document.querySelectorAll("button")].map(item => getComputedStyle(item).backgroundColor),
        page: Number(location.pathname.split("/").pop()),
    };
})()"#;

/// Keep what the page looks like.
async fn picture(view: &Entity<Workbench>, cx: &mut AsyncApp, name: &str) {
    picture_of(view, cx, name, active).await;
}

pub(super) async fn picture_of(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    name: &str,
    find: impl for<'a> Fn(&'a Workbench, &'a App) -> Option<&'a Entity<Player>>,
) {
    #[cfg(drawn_pages)]
    {
        let (tell, told) = async_channel::bounded(1);
        let path = format!("target/smoke/{name}-page.png");
        view.read_with(cx, |app, cx| {
            let panel = find(app, cx).unwrap().read(cx).panel().unwrap();
            let done = move || {
                let _ = tell.try_send(());
            };
            panel.picture(Path::new(&path), done).unwrap();
        });
        told.recv().await.unwrap();
    }
    let _ = (view, cx, name, find);
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let root = &workspace::canonicalize(root).unwrap();
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = root.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
        draw(cx, "");
        path
    };
    // Wait until the page is as wanted.
    macro_rules! wait_page {
        ($wanted:expr) => {{
            let wanted = $wanted;
            let mut state = Value::Null;
            for _ in 0..300 {
                state = ask(view, cx, STATE).await;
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
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let bytes = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| app.played_bytes(cx));

    let [back, button] = view.read_with(cx, |_, cx| {
        let colors = theme::palette(cx);
        [colors.editor, colors.button].map(|color| {
            let [_, r, g, b] = color.to_be_bytes();
            format!("rgb({r}, {g}, {b})")
        })
    });
    // Sound has a player with a position. Only a part of a long file is read
    // at once.
    let song = open(cx, "song.wav");
    let state = wait_page!(|s: &Value| s["ready"].as_u64() >= Some(1));
    assert_eq!(
        (&state["kind"], &state["length"]),
        (&json!("audio"), &json!(30))
    );
    assert_eq!(state["attributes"], "controls controlslist");
    assert_eq!(state["middle"], json!([0, 0]));
    assert_eq!(state["colors"], json!([back]));
    assert_eq!(
        (&state["paused"], &state["shown"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(
        (&state["failure"], &state["warning"]),
        (&json!(false), &json!(""))
    );
    assert_eq!(bytes(cx), Some(5_292_044));
    ask(view, cx, "document.querySelector('audio').currentTime = 25").await;
    wait_page!(|s: &Value| s["at"] == 25 && s["seeking"] == false && s["ready"] == 4);
    draw(cx, "players-sound");
    picture(view, cx, "players-sound").await;
    // Another program writes the file.
    fs::write(&song, silence(2)).unwrap();
    wait_page!(|s: &Value| s["length"] == 2 && s["at"] == 0);
    draw(cx, "");
    assert_eq!(bytes(cx), Some(352_844));
    ask(
        view,
        cx,
        "(() => { const audio = document.querySelector('audio'); audio.play(); })()",
    )
    .await;
    wait_page!(|s: &Value| s["at"].as_f64() > Some(0.2));

    // Another tab leaves the page as it is, and a second view has its own.
    open(cx, "clip.webm");
    let state = wait_page!(|s: &Value| s["ready"].as_u64() >= Some(1));
    assert_eq!(state["attributes"], "controls controlslist playsinline");
    assert_eq!(
        (&state["size"], &state["paused"]),
        (&json!([64, 48]), &json!(true))
    );
    assert_eq!(
        (&state["warning"], &state["middle"]),
        (&json!(""), &json!([0, 0]))
    );
    draw(cx, "players-video");
    picture(view, cx, "players-video").await;
    // The sound went on meanwhile.
    (cx.background_executor().timer(Duration::from_secs(2))).await;
    open(cx, "song.wav");
    let state = ask(view, cx, STATE).await;
    assert_eq!((&state["length"], &state["at"]), (&json!(2), &json!(2)));
    run(cx, "split");
    wait_page!(|s: &Value| s["length"] == 2 && s["at"] == 0);
    view.read_with(cx, |app, _| {
        let songs = app.tabs.iter().filter(|tab| tab.path() == Some(&song));
        assert_eq!((songs.count(), app.groups.len()), (2, 2));
    });
    draw(cx, "players-split");
    run(cx, "close");

    // Videos start and repeat if the settings say so.
    view.update(cx, |app, cx| {
        app.settings.user["mediaPreview.video.autoPlay"] = true.into();
        app.settings.user["mediaPreview.video.loop"] = true.into();
        app.apply_settings(cx);
    });
    fs::copy(root.join("clip.webm"), root.join("again.webm")).unwrap();
    open(cx, "again.webm");
    let state = wait_page!(|s: &Value| s["at"].as_f64() > Some(0.5));
    assert_eq!(
        state["attributes"],
        "controls controlslist playsinline autoplay muted loop"
    );
    wait_page!(|s: &Value| s["at"].as_f64() < Some(0.3) && s["paused"] == false);

    // Files that a browser can't play.
    let old = open(cx, "old.wav");
    let state = wait_page!(|s: &Value| s["warning"] != "" && s["shown"] == false);
    assert_eq!(
        state["warning"],
        "This audio file uses the IMA ADPCM codec, which can't be played in the audio preview.Open FileOpen in Text Editor"
    );
    assert_eq!(state["failure"], false);
    let colors: Vec<_> = state["colors"].as_array().unwrap().iter().collect();
    assert_eq!(colors[..2], [&json!(back), &json!(button)]);
    assert!(colors.len() == 3 && !colors[..2].contains(&colors[2]));
    ask(view, cx, "document.querySelector('button').click()").await;
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .explorer
        .shown
        .last()
        == Some(&old));
    draw(cx, "players-codec");
    picture(view, cx, "players-codec").await;
    // A list of addresses is not followed.
    open(cx, "list.mp4");
    let state = wait_page!(|s: &Value| s["failure"] == true);
    assert_eq!(
        state["text"],
        "An error occurred while loading the video file.Open in Text Editor"
    );
    let asked = "performance.getEntriesByType('resource').length";
    assert_eq!(ask(view, cx, asked).await, 0);
    let broken = open(cx, "broken.mp3");
    wait_page!(|s: &Value| s["failure"] == true && s["shown"] == false);
    picture(view, cx, "players-broken").await;
    let count = view.read_with(cx, |app, _| app.tabs.len());
    ask(view, cx, "document.querySelector('#failure a').click()").await;
    wait_until!(view, cx, |app: &Workbench, _: &App| app.index(&broken)
        == Some(app.active));
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs.len(), count);
        assert!(matches!(app.tabs[app.active], Tab::Doc(_)));
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_as_media(&broken, Kind::Audio, w, cx)
        })
        .unwrap();
    draw(cx, "");
    wait_page!(|s: &Value| s["failure"] == true);

    // A file with another name still plays, and closed tabs come back.
    let moved = root.join("moved.webm");
    let again = root.join("again.webm");
    open(cx, "again.webm");
    fs::rename(&again, &moved).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.remap_entry(&again, Some(&moved), w, cx)
        })
        .unwrap();
    draw(cx, "");
    wait_page!(|s: &Value| s["at"].as_f64() > Some(0.2));
    run(cx, "close");
    run(cx, "reopenClosed");
    wait_page!(|s: &Value| s["at"].as_f64() > Some(0.2));
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs[app.active].path(), Some(moved.as_path()));
    });

    // The settings can choose another editor. A window that opens again shows
    // the same editors.
    let other = root.with_file_name("players-again");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("song.wav"), silence(1)).unwrap();
    fs::copy(&moved, other.join("sound.webm")).unwrap();
    let other = workspace::canonicalize(&other).unwrap();
    let launch = || Launch::from_args([other.as_os_str().to_owned()]).unwrap();
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            let first = cx.new(|cx| Workbench::new(launch(), w, cx));
            first.update(cx, |app, cx| {
                app.settings.user["workbench.editorAssociations"] =
                    json!({"*.wav": "default", "sound.*": Kind::Audio.id()});
                assert_eq!(app.opens_as_media(&other.join("song.wav")), None);
                let sound = other.join("sound.webm");
                assert_eq!(app.opens_as_media(&sound), Some(Kind::Audio));
                app.open_file(&sound, None, w, cx);
                app.finish_session(false).unwrap();
                app.session.take();
            });
            drop(first);
            let second = cx.new(|cx| Workbench::new(launch(), w, cx));
            second.update(cx, |app, cx| {
                let Some(Tab::Image(page)) = app.tabs.get(app.active) else {
                    panic!("no player");
                };
                assert_eq!((&*page.title, page.kind), ("sound.webm", Kind::Audio));
                assert!(active(app, cx).is_some());
                app.session.take();
            });
        })
        .unwrap();

    // Videos are among the pictures of a folder. One page shows them all.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.browse_images(vec![root.join("reel")], w, cx)
        })
        .unwrap();
    let place = |app: &Workbench, cx: &App| match app.tabs.get(app.active) {
        Some(Tab::Carousel(page)) => {
            let carousel = page.carousel.read(cx);
            Some((carousel.place(), carousel.player().is_some()))
        }
        _ => None,
    };
    wait_until!(view, cx, |app: &Workbench, cx: &App| place(app, cx)
        == Some(((0, 4), false)));
    draw(cx, "");
    key(cx, "right");
    draw(cx, "");
    let state = wait_page!(|s: &Value| s["ready"].as_u64() >= Some(1));
    assert_eq!(
        (&state["attributes"], &state["paused"]),
        (&json!("controls controlslist playsinline"), &json!(true))
    );
    // The whole room is for the video.
    assert_eq!(
        (&state["part"], &state["page"]),
        (&json!([1, 1]), &json!(1))
    );
    draw(cx, "players-carousel");
    picture(view, cx, "players-carousel").await;
    key(cx, "right");
    draw(cx, "");
    wait_page!(|s: &Value| s["ready"].as_u64() >= Some(1) && s["page"] == 2);
    assert_eq!(view.read_with(cx, place), Some(((2, 4), true)));
    key(cx, "right");
    draw(cx, "");
    wait_until!(view, cx, |app: &Workbench, cx: &App| {
        let viewer = match app.tabs.get(app.active) {
            Some(Tab::Carousel(page)) => page.carousel.read(cx).viewer(),
            _ => None,
        };
        viewer.is_some_and(|viewer| viewer.read(cx).shown().is_some())
    });
    draw(cx, "players-carousel-picture");
    key(cx, "left");
    draw(cx, "");
    wait_page!(|s: &Value| s["ready"].as_u64() >= Some(1) && s["page"] == 1);
    // A click on a small picture closes the page.
    let row = view.read_with(cx, |app, cx| match app.tabs.get(app.active) {
        Some(Tab::Carousel(page)) => page.carousel.read(cx).small_at(0),
        _ => panic!("no pictures"),
    });
    click(cx, f32::from(row.x), f32::from(row.y));
    draw(cx, "");
    wait_until!(view, cx, |app: &Workbench, cx: &App| place(app, cx)
        == Some(((0, 4), false)));
    println!(
        "Verified sound and videos: their controls, positions, settings, changes on disk, codecs that are missing, broken files, text and another window."
    );
}
