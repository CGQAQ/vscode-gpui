//! The tab that shows the pictures of a folder.
use super::{
    carousel::{self, Carousel, Event},
    *,
};
use crate::{
    disk::there::How,
    workbench::file_dialogs::{self, Ask},
};
use std::sync::atomic::AtomicBool;

pub(in crate::workbench) struct Page {
    pub id: u64,
    pub carousel: Entity<Carousel>,
    _follow: gpui::Subscription,
}

/// Copy a file, on this computer, elsewhere or from one to the other. The user
/// has agreed to replace what is there.
pub(super) fn copy(source: &Path, target: &Path) -> anyhow::Result<()> {
    if !crate::remote::is(source) && !crate::remote::is(target) {
        std::fs::copy(source, target)?;
        return Ok(());
    }
    let how = How {
        copy: true,
        replace: true,
    };
    workspace::carry::carry(source, target, how, &AtomicBool::new(false))
}

impl Workbench {
    /// Show the pictures of the chosen files and folders, one at a time.
    pub(in crate::workbench) fn browse_images(
        &mut self,
        chosen: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let find = cx.background_spawn(async move { carousel::gather(&chosen) });
        cx.spawn_in(w, async move |this, cx| {
            let found = find.await;
            let _ = this.update_here(cx, |app, w, cx| match found {
                Ok((files, _)) if files.is_empty() => {
                    app.message("info", "No images found in this folder.", cx);
                }
                Ok((files, start)) => app.show_carousel(files, start, w, cx),
                Err(_) => app.message("error", "Could not read folder contents.", cx),
            });
        })
        .detach();
    }

    fn show_carousel(
        &mut self,
        files: Vec<PathBuf>,
        start: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let carousel = cx.new(|cx| Carousel::new(files, start, cx));
        let follow = cx.subscribe_here(&carousel, w, |app, _, event, w, cx| match event {
            Event::Save(path) => app.download_image(path.clone(), w, cx),
            Event::AsText(path) => {
                let placement = host::Placement {
                    preview: Some(false),
                    ..Default::default()
                };
                app.open_file_as(path, None, false, placement, w, cx);
            }
            Event::Played(event) => {
                let shows = |tab: &Tab| matches!(tab, Tab::Carousel(_));
                if let Some(ix) = app.tabs.iter().position(shows) {
                    app.player_event(ix, event, w, cx);
                }
            }
        });
        self.media.last += 1;
        let page = Tab::Carousel(Box::new(Page {
            id: self.media.last,
            carousel,
            _follow: follow,
        }));
        // There is one of these tabs. New pictures replace those in it.
        let open = |tab: &Tab| matches!(tab, Tab::Carousel(_));
        let ix = match self.tabs.iter().position(open) {
            Some(ix) => {
                self.tabs[ix] = page;
                ix
            }
            None => {
                self.tabs.push(page);
                self.tabs.len() - 1
            }
        };
        let placement = host::Placement {
            preview: Some(false),
            ..Default::default()
        };
        self.place_tab(ix, placement, w, cx);
        self.focus_editor(w, cx);
    }

    fn download_image(&mut self, source: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        let target = self.ask_for_copy(&source, w, cx);
        cx.spawn_in(w, async move |this, cx| {
            if let Some(target) = target.await {
                let _ = this.update(cx, |app, cx| app.save_image(source, target, cx));
            }
        })
        .detach();
    }

    /// Where a copy of a file goes. It starts in the folder of the file, and can
    /// be on the same other computer.
    pub(in crate::workbench) fn ask_for_copy(
        &mut self,
        source: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl Future<Output = Option<PathBuf>> + use<> {
        let folder = source.parent().unwrap_or(&self.workspace.root);
        let ask = Ask::new(file_dialogs::Kind::Save, folder.to_owned())
            .title("Save As")
            .name(&name(source))
            .there();
        self.ask_path(ask, w, cx)
    }

    /// Save a copy of a picture and keep the tab as it is.
    pub(in crate::workbench) fn save_image(
        &self,
        source: PathBuf,
        target: PathBuf,
        cx: &mut Context<Self>,
    ) {
        if target == source || workspace::canonicalize(&target).is_ok_and(|it| it == source) {
            return;
        }
        let title = name(&source);
        let copy = cx.background_spawn(async move { self::copy(&source, &target) });
        cx.spawn(async move |this, cx| {
            let done = copy.await;
            let _ = this.update(cx, |app, cx| match done {
                Ok(_) => app.workspace.refresh(),
                Err(error) => {
                    let text = format!("Failed to download {title}: {error:#}");
                    app.message("error", text, cx);
                }
            });
        })
        .detach();
    }
}
