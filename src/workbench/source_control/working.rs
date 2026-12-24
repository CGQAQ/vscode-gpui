//! What Git does for somebody right now, and how it shows.
use super::*;
use flow::{Flow, Step};
use repository::{
    journal::Journal,
    tool::{Failure, Tool},
};
use std::sync::Arc;
use syncing::{SYNC, SyncItem};

/// What takes a while and has a sign of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Busy {
    Checkout,
    Commit,
    Sync,
}

#[derive(Default)]
pub(in crate::workbench) struct Working {
    /// How many commands of Git run for the user.
    count: usize,
    what: Option<Busy>,
}

impl Flow {
    /// Do something in Git that has a sign of its own.
    pub async fn git_as<T: Send + 'static>(
        &mut self,
        what: Busy,
        work: impl FnOnce(&Tool) -> std::result::Result<T, Failure> + Send + 'static,
    ) -> Step<T> {
        self.app(|app, _, _| app.git_working.what = Some(what))?;
        let done = self.git(work).await;
        self.app(|app, _, _| app.git_working.what = None)?;
        done
    }

    /// Let Git do several things that somebody can stop, if the settings
    /// allow it.
    pub async fn stoppable(
        &mut self,
        title: &str,
        run: impl AsyncFnOnce(&mut Self) -> Step,
    ) -> Step {
        if !self.is_on("supportCancellation")? {
            return run(self).await;
        }
        let (id, stop) = self.app(|app, _, cx| app.begin_stoppable(title.into(), cx))?;
        self.stop = Some(stop);
        let done = run(self).await;
        self.stop = None;
        self.app(|app, _, cx| app.end_stoppable(id, cx))?;
        done
    }

    /// Before Git starts: where it writes down what it does.
    pub(super) fn begin(&mut self) -> Step<Arc<Journal>> {
        self.app(|app, _, cx| {
            app.git_working.count += 1;
            cx.notify();
            Journal::new(app.git_setting("commandsToLog"))
        })
    }

    pub(super) fn end(&mut self, journal: &Journal) -> Step {
        self.app(|app, _, cx| {
            let working = &mut app.git_working;
            working.count = working.count.saturating_sub(1);
            for text in journal.take() {
                app.log(format!("[git] {text}"));
            }
            cx.notify();
        })
    }
}

impl Workbench {
    pub(in crate::workbench) fn git_busy_with(&self) -> Option<Busy> {
        if self.git_commit.running {
            return Some(Busy::Commit);
        }
        self.git_working.what
    }

    /// Whether Source Control shows that Git works.
    pub(in crate::workbench) fn git_shows_progress(&self) -> bool {
        self.git_working.count > 0 && self.git_setting_on("showProgress")
    }

    /// What the branch in the status bar says to somebody who points at it.
    pub(in crate::workbench) fn branch_tip(&self, branch: &str) -> String {
        let what = match self.git_busy_with() {
            None => "Checkout Branch/Tag...",
            Some(Busy::Checkout) => "Checking Out Branch/Tag...",
            Some(Busy::Commit) => "Committing Changes...",
            Some(Busy::Sync) => "Synchronizing Changes...",
        };
        format!("{branch}, {what}")
    }

    /// The other item, while Git works.
    pub(super) fn busy_item(&self, item: SyncItem) -> SyncItem {
        let tip = match self.git_busy_with() {
            None => return item,
            Some(Busy::Checkout) => "Checking Out Changes...",
            Some(Busy::Commit) => "Committing Changes...",
            Some(Busy::Sync) => "Synchronizing Changes...",
        };
        let spins = self.git_busy_with() == Some(Busy::Sync);
        SyncItem {
            sign: if spins { SYNC } else { item.sign },
            tip: tip.into(),
            command: None,
            spins,
            ..item
        }
    }
}
