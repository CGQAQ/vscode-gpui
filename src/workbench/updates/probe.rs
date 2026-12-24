//! For the workflows: nothing opens a browser or runs a setup program there.
use super::*;

#[derive(Default)]
pub(super) struct Record {
    pub on: bool,
    /// Pages for the browser.
    pub opened: Vec<String>,
    /// Packages that would run.
    pub started: Vec<PathBuf>,
}

pub(super) fn record(cx: &mut App) -> Option<&mut Record> {
    let on = cx
        .try_global::<Updates>()
        .is_some_and(|updates| updates.record.on);
    on.then(|| &mut cx.global_mut::<Updates>().record)
}

/// Takes the releases from a server on this computer, as an installed app or
/// as a build of the sources does.
pub(in crate::workbench) fn begin(port: u16, installed: bool, cx: &mut App) {
    let updates = cx.global_mut::<Updates>();
    updates.source = Source::local(port);
    updates.origin = match installed {
        true => Origin::Setup,
        false => Origin::Loose,
    };
    updates.record.on = true;
    set(State::Idle(None), cx);
}

/// The last window closes while the app restarts for an update.
pub(in crate::workbench) fn close(cx: &mut App) {
    if let State::Ready(release, kept) = state(cx).clone() {
        set(State::Restarting(release, kept), cx);
        closed(cx);
        stayed(cx);
    }
}

/// What an app reads that starts after an update.
pub(in crate::workbench) fn returned(cx: &App) -> bool {
    returns(cx) && !returns(cx)
}

pub(in crate::workbench) fn opened(cx: &mut App) -> Vec<String> {
    record(cx)
        .map(|record| std::mem::take(&mut record.opened))
        .unwrap_or_default()
}

pub(in crate::workbench) fn started(cx: &mut App) -> Vec<PathBuf> {
    record(cx)
        .map(|record| std::mem::take(&mut record.started))
        .unwrap_or_default()
}

impl Workbench {
    pub(in crate::workbench) fn probe_reminder(&mut self, days: u64, cx: &mut Context<Self>) {
        self.remind_after(days, cx);
    }

    /// The first start after an update from another version.
    pub(in crate::workbench) fn probe_updated(
        &mut self,
        before: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.global_mut::<Updates>().before = before.parse().ok();
        self.show_update_result(w, cx);
    }
}
