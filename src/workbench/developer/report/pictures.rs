//! Pictures of the window for a report. They stay in the memory of the app
//! until somebody copies or saves one.
use super::*;
use crate::window_picture::{self, Subject};
use crate::workbench::file_dialogs::{Ask, Kind};
use anyhow::{Context as _, Result};
use gpui::Task;
use notices::{
    model::{Level, Notice, Owner},
    text::Text,
};
use std::sync::Arc;

pub(in crate::workbench) const TAKE: &str = "workbench.action.issueReporter.captureScreenshot";
/// VS Code takes no more either.
pub(super) const MOST: usize = 5;
/// Enough time to open a menu or to rest the mouse on something.
pub(in crate::workbench) const LATER: Duration = Duration::from_secs(5);
/// The window shows by then that a button is up again and a message is gone.
const SETTLE: Duration = Duration::from_millis(120);

#[derive(Clone)]
pub(in crate::workbench) struct Picture {
    pub id: usize,
    pub image: Arc<gpui::Image>,
}

impl Picture {
    pub fn name(&self) -> String {
        format!("Screenshot {}", self.id)
    }
}

#[derive(Default)]
pub(in crate::workbench) struct Pictures {
    pub list: Vec<Picture>,
    /// How many there were, for their names.
    count: usize,
    /// The next one is on its way. It is forgotten with the form.
    coming: Option<Task<()>>,
}

impl Pictures {
    pub fn busy(&self) -> bool {
        self.coming.is_some()
    }

    pub fn full(&self) -> bool {
        self.list.len() >= MOST
    }

    pub(super) fn add(&mut self, png: Vec<u8>) {
        self.count += 1;
        let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, png);
        self.list.push(Picture {
            id: self.count,
            image: Arc::new(image),
        });
    }

    fn find(&self, id: usize) -> Option<&Picture> {
        self.list.iter().find(|picture| picture.id == id)
    }

    /// The window keeps what it has drawn until it is told not to.
    pub(super) fn forget(self, cx: &mut App) {
        for picture in self.list {
            picture.image.remove_asset(cx);
        }
    }
}

/// Takes a picture of a window, which gets the time to settle first.
pub(super) fn take(
    w: &Window,
    wait: Duration,
    cx: &App,
) -> impl Future<Output = Result<Vec<u8>>> + use<> {
    let subject = Subject::of(w).context("This window has no way to take a picture of it.");
    let timer = cx.background_executor().timer(wait.max(SETTLE));
    let background = cx.background_executor().clone();
    async move {
        let subject = subject?;
        timer.await;
        background.spawn(async move { subject.take() }).await
    }
}

impl Workbench {
    /// The key for a picture belongs to the report while its tab is there.
    pub(in crate::workbench) fn report_open(&self) -> bool {
        self.tool_page(tool::Kind::Report).is_some()
    }

    /// Adds a picture of the main window to the report, after a while if that
    /// is wanted.
    pub(in crate::workbench) fn take_report_picture(
        &mut self,
        wait: Duration,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !window_picture::HERE
            || self.in_main(false, w, cx, move |app, w, cx| {
                app.take_report_picture(wait, w, cx);
            })
        {
            return;
        }
        let Some(form) = &self.developer.report else {
            return;
        };
        if form.pictures.busy() {
            return;
        }
        if form.pictures.full() {
            let text = format!("A report has room for {MOST} screenshots. Remove one first.");
            return self.message("info", text, cx);
        }
        // What was said about the last one is not for the next one.
        self.drop_owned(Owner::Report, cx);
        let taken = take(w, wait, cx);
        let coming = cx.spawn(async move |app, cx| {
            let taken = taken.await;
            let _ = app.update(cx, |app, cx| app.report_picture_taken(taken, cx));
        });
        if let Some(form) = &mut self.developer.report {
            form.pictures.coming = Some(coming);
        }
        cx.notify();
    }

    fn report_picture_taken(&mut self, taken: Result<Vec<u8>>, cx: &mut Context<Self>) {
        let shown = self.tool_shown(tool::Kind::Report);
        let Some(form) = &mut self.developer.report else {
            return;
        };
        form.pictures.coming = None;
        match taken {
            Ok(png) => form.pictures.add(png),
            Err(error) => {
                let text = format!("The screenshot could not be taken. {error:#}");
                return self.message("error", text, cx);
            }
        }
        let count = form.pictures.list.len();
        cx.notify();
        if !shown {
            let text = format!(
                "The screenshot is in the report about {}. It has {count} now.",
                form.subject()
            );
            let text = Text::plain(&text);
            self.replace_notice(Notice::new(Level::Info, text), Owner::Report, cx);
        }
    }

    pub(in crate::workbench) fn remove_report_picture(
        &mut self,
        id: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(form) = &mut self.developer.report {
            let gone = form
                .pictures
                .list
                .extract_if(.., |picture| picture.id == id);
            for picture in gone {
                picture.image.remove_asset(cx);
            }
        }
        cx.notify();
    }

    pub(in crate::workbench) fn copy_report_picture(&self, id: usize, cx: &mut Context<Self>) {
        let form = self.developer.report.as_ref();
        if let Some(picture) = form.and_then(|form| form.pictures.find(id)) {
            clipboard::put(gpui::ClipboardItem::new_image(&picture.image), cx);
        }
    }

    pub(in crate::workbench) fn save_report_picture(
        &self,
        id: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = self.developer.report.as_ref();
        let Some(picture) = form.and_then(|form| form.pictures.find(id)).cloned() else {
            return;
        };
        let name = format!("{}.png", picture.name());
        let ask = Ask::new(Kind::Save, self.own_folder()).title("Save Picture");
        let prompt = self.ask_path(ask.name(&name), w, cx);
        cx.spawn_in(w, async move |app, cx| {
            if let Some(path) = prompt.await {
                let _ = app.update(cx, |app, cx| {
                    app.write_picture(&path, picture.image.bytes(), cx);
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_used_once() {
        let mut pictures = Pictures::default();
        for _ in 0..MOST {
            assert!(!pictures.full());
            pictures.add(vec![]);
        }
        assert!(pictures.full() && !pictures.busy());
        pictures.list.remove(4);
        pictures.add(vec![]);
        let names: Vec<_> = pictures.list.iter().map(Picture::name).collect();
        assert_eq!(names[4], "Screenshot 6");
        assert!(pictures.find(5).is_none() && pictures.find(6).is_some());
    }
}
