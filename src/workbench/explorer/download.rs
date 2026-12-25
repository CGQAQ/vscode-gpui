//! Copy files that aren't on a disk here to this computer.
use super::{transfers::CopyWork, *};
use crate::disk::there::How;
use file_dialogs::{Ask, Kind};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

impl Workbench {
    /// Each file and folder gets a dialog of its own. Without an answer the
    /// rest stays too.
    pub(super) fn download_selected(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.explorer.selection.targets(&self.workspace, true);
        let paths = deletion::outermost(chosen);
        if paths.is_empty() || !paths.iter().all(|path| crate::remote::is(path)) {
            let text = "Select a file or folder that isn't on this computer.";
            return self.message("info", text, cx);
        }
        cx.spawn_in(w, async move |this, cx| {
            for path in paths {
                let asked = this.update_here(cx, |app, w, cx| {
                    if app.explorer.busy() {
                        let text = "Finish the pending file operation first.";
                        app.message("info", text, cx);
                        return None;
                    }
                    let last = app.quick.stored.downloads.clone();
                    let last = last.filter(|folder| crate::disk::is_dir(folder));
                    let folder = last.unwrap_or_else(|| app.own_folder());
                    let ask = Ask {
                        label: Some("Download".into()),
                        ..Ask::new(Kind::Save, folder)
                            .title("Choose Where to Download")
                            .name(&name(&path))
                    };
                    Some(app.ask_path(ask, w, cx))
                });
                let Ok(Some(answer)) = asked else { return };
                let Some(to) = answer.await else { return };
                let stop = this.update_here(cx, |app, _, cx| {
                    let folder = to.parent().map(Path::to_owned);
                    app.change_stored(|state| state.downloads.clone_from(&folder), cx);
                    let stop = Arc::new(AtomicBool::new(false));
                    app.explorer.copying = Some(CopyWork::new(stop.clone(), false));
                    app.explorer.trashing = Some(path.clone());
                    cx.notify();
                    stop
                });
                let Ok(stop) = stop else { return };
                let (from, flag) = (path.clone(), stop.clone());
                let carried = cx.background_spawn(async move {
                    let how = How {
                        copy: true,
                        replace: true,
                    };
                    workspace::carry::carry(&from, &to, how, &flag)
                });
                let carried = carried.await;
                let stopped = stop.load(Ordering::Relaxed);
                let left = this.update_here(cx, |app, _, cx| {
                    app.explorer.copying = None;
                    app.explorer.trashing = None;
                    if let Err(error) = carried.as_ref().map_err(|error| format!("{error:#}"))
                        && !stopped
                    {
                        let text = format!("Could not download “{}”. {error}", name(&path));
                        app.message("error", text, cx);
                    }
                    cx.notify();
                });
                if left.is_err() || stopped || carried.is_err() {
                    return;
                }
            }
        })
        .detach();
    }
}
