//! Entries follow a file that got its new name from another program.
use super::*;

/// Several files can open at once.
const PAUSE: Duration = Duration::from_millis(300);

/// What to look for next.
#[derive(Default)]
pub(super) struct Look {
    /// Files that were just opened. One of them can be a lost one.
    opened: Vec<PathBuf>,
    /// The list of all files with entries is in front.
    all: bool,
    task: Option<gpui::Task<()>>,
}

impl Workbench {
    /// A file that opens now can have entries under another name.
    pub(in crate::workbench) fn look_for_history(&mut self, path: &Path, cx: &mut Context<Self>) {
        // Nobody sees from here what another computer calls the same file.
        if !crate::remote::is(path) && self.history_enabled(path) {
            self.local_history.look.opened.push(path.to_owned());
            self.look(cx);
        }
    }

    /// Find out what the files that are gone are called now.
    pub(super) fn look_for_lost(&mut self, cx: &mut Context<Self>) {
        self.local_history.look.all = true;
        self.look(cx);
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        if self.local_history.look.task.is_some() {
            return;
        }
        self.local_history.look.task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PAUSE).await;
                let next = this.update(cx, |app, _| {
                    let store = app.history_store();
                    let look = &mut app.local_history.look;
                    let opened = std::mem::take(&mut look.opened);
                    let all = std::mem::take(&mut look.all);
                    let store = store.ok().filter(|_| all || !opened.is_empty());
                    if store.is_none() {
                        look.task = None;
                    }
                    store.map(|store| (store, opened, all))
                });
                let Ok(Some((store, opened, all))) = next else {
                    break;
                };
                let look = async move {
                    let lost = store.lost()?;
                    if lost.is_empty() || !(all || store.suspects(&lost, &opened)) {
                        return Ok(vec![]);
                    }
                    store.find(&lost)
                };
                let found: Result<_> = cx.background_spawn(look).await;
                let _ = this.update(cx, |app, cx| match found {
                    Ok(found) if !found.is_empty() => app.follow(&found, cx),
                    Ok(_) => {}
                    Err(error) => app.log(format!("Could not look for renamed files. {error}")),
                });
            }
        }));
    }

    fn follow(&mut self, found: &[store::Found], cx: &mut Context<Self>) {
        let plan = self
            .history_store()
            .and_then(|store| store.plan_found(found, |path| self.history_enabled(path)));
        self.finish_history_moves(plan);
        self.list_files_again(cx);
        cx.notify();
    }
}
