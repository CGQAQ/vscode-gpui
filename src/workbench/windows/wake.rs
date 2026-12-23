//! `window.openWithoutArgumentsInNewWindow`: a second start without arguments
//! can bring the window that was used last to the front. It puts a file beside
//! the list of that process, which looks for the file and deletes it.
use super::*;
use std::{fs, thread, time::Instant};

const KEY: &str = "window.openWithoutArgumentsInNewWindow";
const LOOK: Duration = Duration::from_millis(500);
const PATIENCE: Duration = Duration::from_secs(3);

fn wanted(settings: &Value) -> bool {
    match settings[KEY].as_str() {
        Some("off") => true,
        Some("on") => false,
        _ => cfg!(target_os = "macos"),
    }
}

/// Whether another process shows a window instead of this one. Call it before
/// this process has a list of its own.
pub(crate) fn forward() -> bool {
    let Ok(dir) = settings::profile() else {
        return false;
    };
    let settings = crate::jsonc::read(&dir.join("settings.json"), json!({}));
    wanted(&settings.unwrap_or_default()) && call(&dir.join("windows"), PATIENCE)
}

fn call(dir: &Path, patience: Duration) -> bool {
    let Some(file) = store::latest(dir).map(|lock| lock.with_extension(store::WAKE)) else {
        return false;
    };
    if fs::write(&file, "").is_err() {
        return false;
    }
    let start = Instant::now();
    while start.elapsed() < patience {
        thread::sleep(Duration::from_millis(50));
        if matches!(file.try_exists(), Ok(false)) {
            return true;
        }
    }
    // Without an answer this process opens a window. The file may still have
    // been taken at the last moment.
    fs::remove_file(&file).is_err()
}

/// Look for such a file until the last window has closed.
pub(super) fn listen(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(LOOK).await;
            if !cx.update(look) {
                break;
            }
        }
    })
    .detach();
}

fn look(cx: &mut App) -> bool {
    let Some(windows) = cx.try_global::<Windows>() else {
        return false;
    };
    let Some(store) = &windows.store else {
        return false;
    };
    if store.called()
        && let Some(window) = windows.open.last().map(|open| open.handle)
    {
        let _ = window.update(cx, |_, w, _| w.activate_window());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_choice_or_macos_reuses_a_window() {
        assert!(wanted(&json!({KEY:"off"})) && !wanted(&json!({KEY:"on"})));
        assert_eq!(wanted(&json!({})), cfg!(target_os = "macos"));
    }

    #[test]
    fn the_process_that_was_used_last_answers() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("windows");
        let soon = Duration::from_millis(120);
        assert!(!call(&dir, soon));
        let window = |id: &str, focused: bool| -> Saved {
            let place = json!({"frame":[1, 2, 600, 400], "focused":focused});
            serde_json::from_value(json!({"empty":id, "placement":place})).unwrap()
        };
        let (first, _) = Store::open(&dir)?;
        // It has no window yet.
        assert!(!call(&dir, soon));
        first.write(&[window("a1", false)])?;
        thread::sleep(Duration::from_millis(20));
        let (second, _) = Store::open(&dir)?;
        second.write(&[window("b2", false)])?;

        let answer = |store: &Store| {
            thread::scope(|scope| {
                let asked = scope.spawn(|| call(&dir, PATIENCE));
                let start = Instant::now();
                while !store.called() {
                    assert!(start.elapsed() < PATIENCE, "Nobody called");
                    thread::sleep(Duration::from_millis(5));
                }
                asked.join().unwrap()
            })
        };
        assert!(answer(&second) && !first.called());
        // A window that has the keyboard counts more than the time.
        first.write(&[window("a1", true)])?;
        thread::sleep(Duration::from_millis(20));
        second.write(&[window("b2", false)])?;
        assert!(answer(&first) && !second.called());
        // Nobody answers, and nothing is left behind.
        assert!(!call(&dir, soon) && !first.called());
        // Ended processes cannot answer.
        drop((first, second));
        assert!(!call(&dir, soon));
        Ok(())
    }
}
