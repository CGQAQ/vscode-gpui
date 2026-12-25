//! What a window with a folder of another computer says in place of the views
//! that would use this one.
use super::*;

impl Workbench {
    /// The title of a view that has to wait for a later version.
    pub(super) fn waits_there(&self, side: Sidebar) -> Option<&'static str> {
        self.authority()?;
        Some(match side {
            Sidebar::Search => "SEARCH",
            Sidebar::Git => "SOURCE CONTROL",
            Sidebar::Debug => "RUN AND DEBUG",
            Sidebar::Testing => "TESTING",
            _ => return None,
        })
    }

    pub(in crate::workbench) fn tab_waits_there(&self, tab: Bottom) -> bool {
        let waits = matches!(
            tab,
            Bottom::Terminal | Bottom::Tasks | Bottom::Ports | Bottom::Debug | Bottom::TestResults
        );
        waits && self.authority().is_some()
    }

    pub(super) fn not_there(&self, cx: &Context<Self>) -> Div {
        col()
            .flex_1()
            .min_h_0()
            .px(px(18.))
            .py(px(8.))
            .text_size(px(12.))
            .text_color(rgb(theme::palette(cx).dim))
            .child(say(distant::NOT_YET))
    }
}
