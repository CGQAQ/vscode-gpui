//! The release notes in a tab: the changes of a version and of the ones
//! before it.
use super::*;
use crate::workbench::{
    developer::tool::Kind,
    updates::{self, notes},
};
use gpui_kit::component::text::{TextView, TextViewState};
use semver::Version;

/// Longer lines are hard to read.
const WIDEST: f32 = 860.;

/// What the page shows.
pub(in crate::workbench) struct Page {
    pub version: Version,
    /// The version that the user had before.
    since: Option<Version>,
    pub text: Entity<TextViewState>,
    /// The same as it was written.
    pub source: String,
    /// How many versions are shown, and how many are left.
    count: usize,
    pub left: usize,
}

impl Workbench {
    /// Shows the notes of a version, or of this one.
    pub(in crate::workbench) fn show_release_notes(
        &mut self,
        version: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (state, current, _) = self.update_facts(cx);
        let version = version.and_then(|version| version.trim_start_matches('v').parse().ok());
        let version: Version = version.unwrap_or_else(|| current.clone());
        // Only GitHub knows the changes of a version that is newer.
        let new = state.release().filter(|new| new.version == version);
        if let Some(text) = new.map(|new| new.notes.clone()) {
            return self.show_notes(version, None, (text, 0), 0, w, cx);
        }
        self.show_changes(&version, None, w, cx);
    }

    /// Shows the changes that the app brings along.
    pub(in crate::workbench) fn show_changes(
        &mut self,
        version: &Version,
        since: Option<Version>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = notes::page(version, since.as_ref(), notes::SOME) else {
            let text = format!("The release notes of {version} are not in this version.");
            return self.message("info", text, cx);
        };
        self.show_notes(version.clone(), since, page, notes::SOME, w, cx);
    }

    fn show_notes(
        &mut self,
        version: Version,
        since: Option<Version>,
        (text, left): (String, usize),
        count: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.updates.page = Some(Page {
            version,
            since,
            text: cx.new(|cx| TextViewState::markdown(&text, cx)),
            source: text,
            count,
            left,
        });
        self.show_notes_page(w, cx);
    }

    /// The tab with what it had before.
    pub(in crate::workbench) fn show_notes_page(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let page = self.updates.page.as_ref();
        let title = page.map(|page| format!("Release Notes: {}", page.version));
        let ix = self.tool_tab(Kind::Notes, cx);
        if let Some(Tab::Tool(page)) = self.tabs.get_mut(ix) {
            page.about = title;
        }
        self.show_tool(Kind::Notes, w, cx);
    }

    pub(in crate::workbench) fn more_release_notes(&mut self, cx: &mut Context<Self>) {
        let Some(page) = &mut self.updates.page else {
            return;
        };
        // Once the user asks, versions from before the last update count too.
        let shown = notes::page(&page.version, page.since.as_ref(), page.count)
            .map_or(0, |(_, left)| page.left.max(left));
        let total = notes::page(&page.version, None, 0).map_or(0, |(_, left)| left);
        page.count = total.saturating_sub(shown) + notes::SOME;
        page.since = None;
        if let Some((text, left)) = notes::page(&page.version, None, page.count) {
            page.left = left;
            (page.text).update(cx, |state, cx| state.set_text(&text, cx));
            page.source = text;
        }
        cx.notify();
    }

    pub(super) fn release_notes_view(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let Some(page) = &self.updates.page else {
            return col().size_full();
        };
        let app = cx.weak_entity();
        let text = TextView::new(&page.text)
            .size_full()
            .scrollable(true)
            .selectable(true)
            .link_tooltip(|url, w, cx| Tooltip::new(url.clone()).build(w, cx))
            .on_link_click(move |url, _, w, cx| {
                if url.starts_with("https://") || url.starts_with("http://") {
                    let _ = app.update(cx, |app, cx| {
                        app.open_page(url, sites::From::Elsewhere, false, w, cx);
                    });
                }
            });
        let on = self.settings.user[updates::SHOW_NOTES] != false;
        let square = row()
            .size(px(16.))
            .flex_shrink_0()
            .justify_center()
            .rounded(px(3.))
            .border_1()
            .border_color(rgb(colors.input_border))
            .bg(rgb(colors.input))
            .when(on, |s| s.child(icon(&icons::CHECK, 14., colors.text)));
        let after = row()
            .id("release-notes-after")
            .role(Role::CheckBox)
            .says("Show release notes after an update")
            .gap(px(8.))
            .cursor_pointer()
            .child(square)
            .child(say("Show release notes after an update"))
            .on_click(cx.listener(move |app, _, _, cx| {
                app.set_preference(false, updates::SHOW_NOTES, json!(!on), cx);
            }));
        let more = (page.left > 0).then(|| {
            let more = walkthroughs_view::link("release-notes-more", "Show earlier versions", cx)
                .on_click(cx.listener(|app, _, _, cx| app.more_release_notes(cx)));
            self.reachable("release-notes-more", more, cx)
        });
        let all = walkthroughs_view::link("release-notes-all", "All releases", cx)
            .on_click(cx.listener(|app, _, w, cx| app.command(&Cmd(updates::PAGE), w, cx)));
        col()
            .size_full()
            .text_size(px(13.))
            .text_color(rgb(colors.editor_text))
            .child(
                row()
                    .flex_shrink_0()
                    .flex_wrap()
                    .px(px(28.))
                    .pt(px(18.))
                    .pb(px(8.))
                    .gap(px(16.))
                    .child(
                        div()
                            .text_size(px(24.))
                            .line_height(px(32.))
                            .child(format!("Code GPUI {}", page.version)),
                    )
                    .child(spacer())
                    .text_color(rgb(colors.editor_text))
                    .child(self.reachable("release-notes-after", after, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(28.))
                    .child(div().size_full().max_w(px(WIDEST)).child(text)),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .px(px(28.))
                    .py(px(8.))
                    .gap(px(18.))
                    .children(more)
                    .child(self.reachable("release-notes-all", all, cx)),
            )
    }
}
