//! A dialog for files that aren't on a disk here. Its questions take their time,
//! so they are asked beside the window, one after the other.
use super::*;
use crate::remote;
use computer::Computer;
use std::time::Instant;

/// After this time people see that an answer is missing.
const BUSY: Duration = Duration::from_millis(800);

impl Workbench {
    /// The home folder of the user on the other computer of this window.
    pub(super) fn home_there(&self) -> Option<PathBuf> {
        let wanted = self.settings.there.as_ref();
        let wanted = wanted.and_then(|own| own.get("files.dialog.defaultPath")?.as_str());
        let wanted = wanted.and_then(|path| remote::shells::folder(self.authority()?, path));
        let home = wanted.or_else(|| self.distant.home.clone());
        home.or_else(|| remote::path(self.authority()?, "/"))
    }

    pub(super) fn computer_of(&self, folder: &Path) -> Computer {
        match remote::is(folder) {
            true => Computer {
                there: Some(folder.to_owned()),
                home: self.distant.home.clone(),
            },
            false => Computer::here(),
        }
    }

    /// Let the dialog do something that may need answers. Meanwhile it only
    /// remembers that somebody accepts the path.
    pub(super) fn dialog_does<T: Send + 'static>(
        &mut self,
        waits: bool,
        work: impl FnOnce(&mut Dialog) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.query.read(cx).value();
        let Some(dialog) = self.path_dialog() else {
            return;
        };
        if !waits || dialog.on.there.is_none() {
            let result = work(dialog);
            return then(self, result, w, cx);
        }
        dialog.busy = Some(Instant::now());
        let id = dialog.id;
        let mut copy = (**dialog).clone();
        let work = cx.background_spawn(async move {
            let result = work(&mut copy);
            (copy, result)
        });
        cx.spawn_in(w, async move |this, cx| {
            let (copy, result) = work.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let now = app.query.read(cx).value();
                let Some(dialog) = app.path_dialog().filter(|dialog| dialog.id == id) else {
                    return;
                };
                let accepts = std::mem::take(&mut dialog.accepts);
                **dialog = copy;
                dialog.busy = None;
                // Explorer shows the rows that came along.
                app.workspace.refresh();
                if now != text {
                    // Somebody went on typing.
                    app.path_typed(w, cx);
                    if accepts {
                        app.path_chosen(app.selected, w, cx);
                    }
                    return;
                }
                then(app, result, w, cx);
                if accepts {
                    app.path_chosen(app.selected, w, cx);
                }
            });
        })
        .detach();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BUSY).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    /// The same question again, about files of this computer.
    pub(in crate::workbench) fn show_local(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.path_dialog() else {
            return;
        };
        let Some(answer) = dialog.answer.take() else {
            return;
        };
        let ask = dialog.ask.clone();
        self.dismiss(w, cx);
        let ask = Ask {
            folder: self.home_here(),
            there: false,
            ..ask
        };
        let paths = self.ask_paths(ask, w, cx);
        cx.spawn_in(w, async move |_, _| {
            if let Some(paths) = paths.await {
                let _ = answer.send(paths).await;
            }
        })
        .detach();
    }
}

impl Dialog {
    /// Whether it has to be seen that an answer is missing.
    pub fn is_slow(&self) -> bool {
        self.busy.is_some_and(|since| since.elapsed() >= BUSY)
    }
}
