//! The page of a file loads again when a program changes the file.
use super::*;

const AUTOMATIC: &str = "workbench.browser.autoReloadOnFileChange";
/// A change counts when the file stayed the same for one step.
const STEP: Duration = Duration::from_millis(300);

type Stamp = Option<(u64, std::time::SystemTime)>;

fn stamp(path: &Path) -> Stamp {
    let data = std::fs::metadata(path).ok()?;
    Some((data.len(), data.modified().ok()?))
}

/// Follows a file from one look to the next.
struct Follow {
    shown: Stamp,
    last: Stamp,
}

impl Follow {
    /// Whether the page is older than the file, which has settled.
    fn look(&mut self, now: Stamp) -> bool {
        let settled = now == self.last && now.is_some();
        self.last = now;
        settled && now != self.shown
    }
}

enum Then {
    Stop,
    /// The page has the file as it is now.
    Current,
    Wait,
}

impl Workbench {
    /// Whether the page follows its file.
    pub(super) fn refreshes(&self, page: &Page) -> bool {
        let usual = || self.settings.get(AUTOMATIC, "").as_bool().unwrap_or(true);
        page.file.is_some() && page.refreshes.unwrap_or_else(usual)
    }

    pub(super) fn toggle_refresh(&mut self, id: &str, cx: &mut Context<Self>) {
        let on = self.browser_page(id).map(|page| !self.refreshes(page));
        if let Some(page) = self.browser_page_mut(id) {
            page.refreshes = on;
            cx.notify();
        }
    }

    pub(super) fn follow_file(id: String, path: PathBuf, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let look = |cx: &mut gpui::AsyncApp| {
                let path = path.clone();
                cx.background_spawn(async move { stamp(&path) })
            };
            let first = look(cx).await;
            let mut follow = Follow {
                shown: first,
                last: first,
            };
            loop {
                cx.background_executor().timer(STEP).await;
                let now = look(cx).await;
                if !follow.look(now) {
                    continue;
                }
                match this.update(cx, |app, cx| app.refresh_page(&id, cx)) {
                    Ok(Then::Current) => follow.shown = now,
                    Ok(Then::Wait) => {}
                    Ok(Then::Stop) | Err(_) => return,
                }
            }
        })
    }

    fn refresh_page(&mut self, id: &str, cx: &mut Context<Self>) -> Then {
        let Some(ix) = self.browser_index(id) else {
            return Then::Stop;
        };
        let Tab::Browser(page) = &self.tabs[ix] else {
            return Then::Stop;
        };
        if !self.refreshes(page) {
            return Then::Current;
        }
        if !self.groups.visible(ix) {
            return Then::Wait;
        }
        let _ = page.browser.reload(false);
        cx.notify();
        Then::Current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_waits_until_its_file_is_written() {
        let at = |size| Some((size, std::time::UNIX_EPOCH));
        let mut follow = Follow {
            shown: at(1),
            last: at(1),
        };
        assert!(!follow.look(at(1)));
        assert!(!follow.look(at(2)));
        assert!(!follow.look(at(3)), "it still grows");
        assert!(follow.look(at(3)));
        assert!(follow.look(at(3)), "nobody loaded it yet");
        follow.shown = at(3);
        assert!(!follow.look(at(3)));
        assert!(!follow.look(None), "a file that is gone leaves the page");
        assert!(!follow.look(None));
        assert!(!follow.look(at(4)));
        assert!(follow.look(at(4)));
    }
}
