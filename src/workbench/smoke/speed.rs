//! Measures how much the thread of the window works for typing, scrolling and
//! opening. `scripts/speed.mjs` runs this and keeps the best of several runs.
use super::*;
use gpui::{AsyncApp, Modifiers, PlatformInput, ScrollDelta, ScrollEvent, point};
use gpui_kit::component::input::RopeExt;
use std::{collections::VecDeque, time::Instant};

#[cfg(all(windows, target_arch = "x86_64"))]
#[path = "speed/samples.rs"]
mod samples;

/// Files with these numbers of lines. The last one opens without colors and
/// folding.
const FILES: [(&str, usize); 4] = [
    ("small", 500),
    ("middle", 10_000),
    ("large", 200_000),
    ("huge", 1_000_000),
];

fn wants(name: &str) -> bool {
    std::env::var("CODE_GPUI_SPEED_ONLY").map_or(true, |only| {
        only.split(',').any(|part| name.starts_with(part))
    })
}

/// Work of this thread in milliseconds. Other programs don't count, where the
/// system can tell.
fn worked() -> f64 {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        static PER_MS: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
        let rate = PER_MS.get_or_init(|| {
            // The best of several, because others interrupt this.
            let best = (0..20).map(|_| {
                let (start, before) = (Instant::now(), samples::cycles());
                while start.elapsed() < Duration::from_millis(5) {
                    std::hint::spin_loop();
                }
                (samples::cycles() - before) as f64 / (start.elapsed().as_secs_f64() * 1000.)
            });
            best.fold(0., f64::max)
        });
        samples::cycles() as f64 / rate
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.
    }
}

/// Memory of this process in MB that no other process shares.
fn memory() -> f64 {
    #[cfg(all(windows, target_arch = "x86_64"))]
    return samples::memory() as f64 / 1e6;
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    0.
}

/// How many programs run below this one, with their memory in MB.
fn programs() -> (f64, f64) {
    let mut before = crate::processes::Before::default();
    let list = crate::processes::list(std::process::id(), &mut before).unwrap_or_default();
    let others = list.iter().filter(|other| other.id != std::process::id());
    let memory: u64 = others.clone().map(|other| other.memory).sum();
    (others.count() as f64, memory as f64 / 1e6)
}

fn say(name: &str, value: f64) {
    println!("speed {name} {value:.3}");
}

/// The usual value and the smallest one.
fn tell(name: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    say(&format!("{name}.usual"), times[times.len() / 2]);
    say(&format!("{name}.best"), times[0]);
    say(&format!("{name}.worst"), times[times.len() - 1]);
}

/// Classes with methods, comments, texts and brackets.
fn source(lines: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    for class in 0.. {
        out += &format!("/** Keeps the parts of order {class}. */\nexport class Order{class} {{\n");
        out += "  private parts: Map<string, number[]> = new Map();\n\n";
        count += 4;
        for method in 0..6 {
            out += &format!(
                "  // Adds a part and says how many there are.\n  add{method}(name: string, sizes: number[] = [1, 2, 3]): number {{\n    if (sizes.length > {method} && !this.parts.has(name)) {{\n      for (const size of sizes) {{\n        console.log(`size ${{size * {method}}} of ${{name}}`, \"text ({class})\");\n      }}\n      this.parts.set(name, sizes.map(size => size + {method}));\n    }}\n    return this.parts.size;\n  }}\n\n"
            );
            count += 11;
            if count >= lines {
                out += "}\n";
                return out;
            }
        }
        out += "}\n\n";
        count += 2;
    }
    out
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = std::env::var_os("CODE_GPUI_SPEED_DIR")
        .map_or_else(|| root.with_file_name("speed"), PathBuf::from);
    fs::create_dir_all(&base).unwrap();
    for (name, lines) in FILES {
        let file = base.join(format!("{name}.ts"));
        if !file.exists() && wants(name) {
            fs::write(file, source(lines)).unwrap();
        }
    }
    if wants("folder") {
        for folder in 0..100 {
            let folder = base.join(format!("many/folder{folder}"));
            if folder.exists() {
                continue;
            }
            fs::create_dir_all(&folder).unwrap();
            for file in 0..1000 {
                fs::write(folder.join(format!("part{file}.txt")), "some words\n").unwrap();
            }
        }
    }
    let base = workspace::canonicalize(&base).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: std::env::var_os("CODE_GPUI_SPEED_ALONE").is_some(),
        files: vec![],
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
) {
    let draw = |cx: &mut AsyncApp| {
        handle.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    };
    let key = |cx: &mut AsyncApp, key: &'static str| {
        handle
            .update(cx, |_, w, cx| w.dispatch_keystroke(keystroke(key, cx), cx))
            .unwrap();
    };
    let rest = async |cx: &AsyncApp, ms: u64| {
        cx.background_executor()
            .timer(Duration::from_millis(ms))
            .await;
    };
    // Waits until almost nothing happens any more, and says how much work that
    // was. A cursor that blinks does not count.
    let settle = async |cx: &AsyncApp| {
        let (start, clock) = (worked(), Instant::now());
        let mut quiet = VecDeque::from([false; 12]);
        while clock.elapsed() < Duration::from_secs(25) {
            let before = worked();
            rest(cx, 50).await;
            quiet.pop_front();
            quiet.push_back(worked() - before < 4.);
            if quiet.iter().filter(|quiet| **quiet).count() >= 10 {
                break;
            }
        }
        worked() - start
    };
    // The same with the time that a user waits.
    let settled = async |cx: &AsyncApp, name: &str| {
        let clock = Instant::now();
        let work = settle(cx).await;
        // The last part was quiet.
        let time = clock.elapsed().as_secs_f64() * 1000. - 600.;
        say(&format!("{name}.settle"), work);
        say(&format!("{name}.settled"), time.max(0.));
    };
    let wheel = |cx: &mut AsyncApp, lines: f32| {
        handle
            .update(cx, |_, w, cx| {
                let size = w.viewport_size();
                w.dispatch_event(
                    PlatformInput::Scroll(ScrollEvent {
                        position: point(size.width * 0.5, size.height * 0.5),
                        delta: ScrollDelta::Lines(point(0., -lines)),
                        modifiers: Modifiers::none(),
                        ..Default::default()
                    }),
                    cx,
                )
            })
            .unwrap();
    };
    macro_rules! sampled {
        ($name:expr, $work:block) => {{
            #[cfg(all(windows, target_arch = "x86_64"))]
            let samples = std::env::var("CODE_GPUI_SPEED_SAMPLES")
                .is_ok_and(|name| $name.starts_with(&name))
                .then(samples::Samples::start);
            let done = $work;
            #[cfg(all(windows, target_arch = "x86_64"))]
            if let Some(samples) = samples {
                samples.finish(&$name, 70);
            }
            done
        }};
    }
    let base = view.read_with(cx, |app, _| app.workspace.root.clone());
    draw(cx);
    settled(cx, "window").await;
    say("window.memory", memory());
    // Another program that reads the window makes every frame longer.
    let read = handle.update(cx, |_, w, _| w.is_a11y_active()).unwrap();
    say("window.read", f64::from(u8::from(read)));
    let rows = view.read_with(cx, |app, _| app.workspace.rows().len());
    say("window.rows", rows as f64);
    let idle = async |cx: &mut AsyncApp, name: String| {
        let times = sampled!(name, {
            let mut times = vec![];
            for _ in 0..40 {
                view.update(cx, |_, cx| cx.notify());
                let start = worked();
                draw(cx);
                times.push(worked() - start);
            }
            times
        });
        tell(&name, times);
    };
    if wants("empty") {
        idle(cx, "empty.frame".into()).await;
    }
    for (name, _) in FILES {
        if !wants(name) {
            continue;
        }
        let path = base.join(format!("{name}.ts"));
        let (clock, start) = (Instant::now(), worked());
        sampled!(format!("{name}.open"), {
            view.downgrade()
                .update_in(cx, |app, w, cx| assert!(app.open_file(&path, None, w, cx)))
                .unwrap();
            draw(cx);
            say(&format!("{name}.open"), worked() - start);
            say(
                &format!("{name}.shown"),
                clock.elapsed().as_secs_f64() * 1000.,
            );
            settled(cx, name).await;
        });
        say(&format!("{name}.memory"), memory());
        idle(cx, format!("{name}.frame")).await;

        // Typing in the middle of the file.
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].editor().unwrap().clone();
                editor.update(cx, |state, cx| {
                    let line = state.text().lines_len() / 2;
                    let at = state.text().line_start_offset(line);
                    state.set_selected_range(at..at, cx);
                    state.focus(w, cx);
                });
            })
            .unwrap();
        draw(cx);
        key(cx, "end");
        settle(cx).await;
        let what = format!("{name}.type");
        let (mut now, mut after) = (vec![], vec![]);
        sampled!(what, {
            for _ in 0..8 {
                for letter in ["a", "b", "space", "c", "d"] {
                    let start = worked();
                    key(cx, letter);
                    draw(cx);
                    now.push(worked() - start);
                    let start = worked();
                    rest(cx, 80).await;
                    after.push(worked() - start);
                }
            }
        });
        tell(&what, now);
        tell(&format!("{name}.typed"), after);
        key(cx, "escape");
        settle(cx).await;

        let what = format!("{name}.scroll");
        let (mut now, mut after) = (vec![], vec![]);
        sampled!(what, {
            for _ in 0..40 {
                let start = worked();
                wheel(cx, 3.);
                draw(cx);
                now.push(worked() - start);
                let start = worked();
                rest(cx, 30).await;
                after.push(worked() - start);
            }
        });
        tell(&what, now);
        tell(&format!("{name}.scrolled"), after);
        let text = view.read_with(cx, |app, cx| {
            let state = app.tabs[app.active].editor().unwrap().read(cx);
            (state.text().lines_len(), state.scroll_offset().y)
        });
        println!("{name}: {} lines, scrolled to {:?}", text.0, text.1);
        // Without a question about the changes.
        for _ in 0..80 {
            key(cx, "cmd-z");
        }
        settle(cx).await;
    }
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    if wants("folder") {
        // One folder after another, as with clicks.
        command(cx, "workbench.view.explorer");
        draw(cx);
        let mut times = vec![];
        for folder in 0..100 {
            let path = base.join(format!("many/folder{folder}"));
            let start = worked();
            view.update(cx, |app, cx| {
                app.workspace.expand(&path);
                cx.notify();
            });
            draw(cx);
            times.push(worked() - start);
        }
        tell("folder.expand", times);
        settled(cx, "folder").await;
        let rows = view.read_with(cx, |app, _| app.workspace.rows().len());
        println!("folder: {rows} rows");
        idle(cx, "folder.frame".into()).await;
        let start = worked();
        sampled!("folder.refresh", {
            view.update(cx, |app, _| app.workspace.refresh());
            draw(cx);
        });
        say("folder.refresh", worked() - start);
        fs::write(base.join("many/folder50/new.txt"), "some words\n").unwrap();
        let start = worked();
        sampled!("folder.changed", {
            rest(cx, 3000).await;
        });
        say("folder.changed", worked() - start);
        fs::remove_file(base.join("many/folder50/new.txt")).unwrap();
        settle(cx).await;

        let start = worked();
        sampled!("folder.quick", {
            command(cx, "quick");
            draw(cx);
            settled(cx, "folder.quick").await;
        });
        say("folder.quick", worked() - start);
        let (mut now, mut after) = (vec![], vec![]);
        sampled!("folder.find", {
            for letter in ["p", "a", "r", "t", "9", "9"] {
                let start = worked();
                key(cx, letter);
                draw(cx);
                now.push(worked() - start);
                let start = worked();
                rest(cx, 400).await;
                after.push(worked() - start);
            }
        });
        tell("folder.find", now);
        tell("folder.found", after);
        key(cx, "escape");
        settle(cx).await;

        let (clock, start) = (Instant::now(), worked());
        sampled!("folder.search", {
            key(cx, "cmd-shift-f");
            for letter in ["w", "o", "r", "d", "s"] {
                key(cx, letter);
                draw(cx);
            }
            while view.read_with(cx, |app, _| app.search.searching)
                && clock.elapsed() < Duration::from_secs(60)
            {
                rest(cx, 20).await;
            }
        });
        say("folder.search", worked() - start);
        say("folder.searched", clock.elapsed().as_secs_f64() * 1000.);
        idle(cx, "folder.results".into()).await;
        say("folder.memory", memory());
    }
    // The programs of terminals and pages end with them, the extension host stays.
    let left = |name: String| {
        let (count, others) = programs();
        say(&format!("{name}.memory"), memory());
        say(&format!("{name}.programs"), count);
        say(&format!("{name}.others"), others);
    };
    // The same files without and with the extension host.
    for name in ["churn", "hosted"].into_iter().filter(|name| wants(name)) {
        if name == "hosted" {
            view.downgrade()
                .update_in(cx, |app, w, cx| assert!(app.start_host(w, cx)))
                .unwrap();
            rest(cx, 10_000).await;
            left("hosted.before".into());
        }
        let folder = base.join("churn");
        fs::create_dir_all(&folder).unwrap();
        for file in 0..200 {
            fs::write(folder.join(format!("part{file}.ts")), source(500)).unwrap();
        }
        // What stays after the same work again and again.
        for round in 0..3 {
            let start = worked();
            sampled!(format!("{name}.open{round}"), {
                for file in 0..200 {
                    let path = folder.join(format!("part{file}.ts"));
                    view.downgrade()
                        .update_in(cx, |app, w, cx| assert!(app.open_file(&path, None, w, cx)))
                        .unwrap();
                    draw(cx);
                    rest(cx, 5).await;
                }
            });
            say(&format!("{name}.open{round}"), worked() - start);
            idle(cx, format!("{name}.frame{round}")).await;
            let open = memory();
            let start = worked();
            command(cx, closing::ALL);
            draw(cx);
            say(&format!("{name}.close{round}"), worked() - start);
            settle(cx).await;
            assert!(view.read_with(cx, |app, _| app.tabs.is_empty()));
            say(&format!("{name}.memory{round}.open"), open);
            left(format!("{name}.closed{round}"));
        }
    }
    if wants("terminals") {
        left("terminals.before".into());
        for round in 0..3 {
            for _ in 0..50 {
                command(cx, "terminalNew");
                draw(cx);
                rest(cx, 100).await;
            }
            rest(cx, 5000).await;
            settle(cx).await;
            left(format!("terminals.open{round}"));
            idle(cx, format!("terminals.frame{round}")).await;
            command(cx, "workbench.action.terminal.killAll");
            draw(cx);
            rest(cx, 5000).await;
            settle(cx).await;
            left(format!("terminals.closed{round}"));
        }
    }
    if wants("pages") {
        let folder = base.join("pages");
        fs::create_dir_all(&folder).unwrap();
        for page in 0..20 {
            let text = "<p>Some words of a page.</p>".repeat(500);
            let text = format!("<!doctype html><title>Page {page}</title>{text}");
            fs::write(folder.join(format!("page{page}.html")), text).unwrap();
        }
        left("pages.before".into());
        for round in 0..3 {
            for page in 0..20 {
                let path = folder.join(format!("page{page}.html"));
                view.downgrade()
                    .update_in(cx, |app, w, cx| {
                        app.open_browser_file(&path, Default::default(), w, cx)
                            .unwrap();
                    })
                    .unwrap();
                draw(cx);
                rest(cx, 300).await;
            }
            settle(cx).await;
            left(format!("pages.open{round}"));
            command(cx, closing::ALL);
            draw(cx);
            rest(cx, 5000).await;
            settle(cx).await;
            left(format!("pages.closed{round}"));
        }
    }
    println!("Measured typing, scrolling and opening.");
}
