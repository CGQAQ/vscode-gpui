//! The line that moves at the top of a view while its extension works.
use super::*;

/// The only view of our Source Control stands for the whole container.
const SCM: [&str; 2] = ["workbench.scm", "workbench.view.scm"];

impl Workbench {
    fn progress_in(&self, view: &str) -> impl Iterator<Item = &host::Progress> {
        self.progress.values().rev().filter(move |progress| {
            let place = progress.view.as_deref();
            place.is_some_and(|place| place == view || SCM == [place, view])
        })
    }

    /// Whether something goes on for a while in one of these.
    pub(super) fn works<'a>(&self, views: impl IntoIterator<Item = &'a str>) -> bool {
        let mut views = views.into_iter();
        views.any(|view| self.progress_in(view).any(|progress| progress.late))
    }

    /// Draws the line over the first pixels of the view.
    pub(super) fn with_progress(&self, body: Div, view: &str, cx: &gpui::App) -> Div {
        let Some(progress) = self.progress_in(view).next() else {
            return body;
        };
        let line = div()
            .id(SharedString::from(format!("view-progress-{view}")))
            .named(Role::ProgressIndicator, progress.title.clone())
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(2.))
            .overflow_hidden()
            .child(notice_view::progress_bar(progress.id, progress.percent, cx));
        body.relative().child(line)
    }
}
