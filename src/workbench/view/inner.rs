//! What a view of Explorer, Source Control or Run and Debug shows when it is
//! in another container.
use super::*;
use crate::workbench::{debug::values::Pane, explorer::sections::Section, menus::MenuSpot};
use gpui::{AnyElement, ScrollHandle};

impl Workbench {
    pub(super) fn inner_body(&self, inner: Inner, cx: &mut Context<Self>) -> Div {
        let body = col().flex_1().min_h_0();
        match inner.home() {
            Builtin::Explorer => {}
            Builtin::Git if !self.trust.trusted => return self.restricted_panel("Git", cx),
            _ if !self.trust.trusted => return self.restricted_panel("Debugging", cx),
            _ => {}
        }
        let note = |text: &'static str| {
            div()
                .px(px(15.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(rgb(theme::palette(cx).dim))
                .child(text)
        };
        let list = match inner {
            Inner::OpenEditors => {
                let rows = self.open_editor_rows();
                let list = self.open_editors_list(rows, cx).flex_1().min_h_0();
                return body.track_focus(&self.open_editors.focus).child(list);
            }
            Inner::Outline => {
                return body
                    .key_context("Outline")
                    .track_focus(&self.outline.focus)
                    .children(self.outline_find(cx))
                    .child(self.outline_body(cx).flex_1().min_h_0());
            }
            Inner::Timeline => {
                return body
                    .track_focus(&self.timeline.focus)
                    .on_key_down(cx.listener(Self::timeline_key))
                    .children(self.timeline_rows(None, cx).into_iter().flatten());
            }
            Inner::Graph => {
                let body = body.key_context("ScmGraph").track_focus(&self.graph.focus);
                return body.child(match self.shows_graph() {
                    true => self.graph_body(cx),
                    false => note("The graph shows the commits of a Git repository."),
                });
            }
            Inner::Repositories => {
                let repos = self.listed_repositories();
                return body.child(match repos.is_empty() {
                    true => note("There are no repositories.").into_any_element(),
                    false => (self.repository_box(&repos, cx).size_full()).into_any_element(),
                });
            }
            Inner::Variables => self.value_list(Pane::Variables, cx),
            Inner::Watch => self.value_list(Pane::Watch, cx),
            Inner::CallStack => self.stack_list(cx),
            Inner::Breakpoints => self.point_list(cx),
            Inner::Run => return body.children(self.run_view(cx)),
        };
        let scroll = self.debug_scroll(inner);
        body.child(
            div()
                .id(inner.view())
                .size_full()
                .overflow_y_scroll()
                .track_scroll(scroll)
                .child(list),
        )
        .child(
            div()
                .id(format!("{}-bars", inner.view()))
                .child(self.bars(scroll)),
        )
    }

    /// The buttons beside the title of a view that shares its place.
    pub(super) fn section_toolbar(&self, inner: Inner, cx: &mut Context<Self>) -> Stateful<Div> {
        self.tool_row(format!("pane-{}", inner.view()), inner.title(), cx, |cx| {
            let row = row().flex_shrink_0().gap(px(3.));
            row.children(self.inner_tools(inner, cx))
        })
    }

    pub(super) fn inner_tools(&self, inner: Inner, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tools = match inner {
            Inner::Timeline => return self.timeline_tools(cx),
            Inner::OpenEditors => self.open_editors_tools(cx),
            Inner::Outline => self.outline_tools(cx),
            Inner::Graph if self.shows_graph() => self.graph_tools(cx),
            Inner::Graph => vec![],
            Inner::Repositories => {
                let title = MenuSpot::new(source_control::LIST_TITLE, Some(0), json!({}));
                self.spot_title(&title, cx)
            }
            _ => self.debug_tools(inner, cx),
        };
        tools.into_iter().map(|s| s.into_any_element()).collect()
    }

    /// The text beside the title.
    pub(in crate::workbench) fn inner_note(&self, inner: Inner) -> Option<String> {
        match inner.section()? {
            Section::OpenEditors => {
                let unsaved = self.unsaved_editors();
                (unsaved > 0).then(|| format!("{unsaved} unsaved"))
            }
            Section::Outline => None,
            Section::Timeline => self.timeline.label(),
        }
    }

    /// The lists of Run and Debug share their room at home.
    pub(in crate::workbench) fn debug_scroll(&self, inner: Inner) -> &ScrollHandle {
        let own = inner.list().filter(|_| self.view_locations.away(inner));
        own.map_or(&self.debug.scroll, |list| &self.debug.scrolls[list])
    }

    /// The views that a built-in container shows or hides itself.
    pub(in crate::workbench) fn inner_choices(&self, kind: Builtin) -> Vec<Inner> {
        let has = |inner: &Inner| match inner {
            Inner::Repositories => !self.listed_repositories().is_empty(),
            Inner::Graph => self.shows_graph(),
            Inner::Run => self.debug.shows_welcome(),
            _ => true,
        };
        self.view_locations.inside(kind).filter(has).collect()
    }

    /// A right click on the header of a view that is at home.
    pub(super) fn inner_menu<E: InteractiveElement>(
        &self,
        header: E,
        view: &'static str,
        cx: &mut Context<Self>,
    ) -> E {
        header.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                cx.stop_propagation();
                if let Some(kind) = app.view_locations.at_home(view).map(Inner::home) {
                    let stack = app.view_locations.guests(kind);
                    let menu = app.stack_menu(&stack, Some(view));
                    menu_key::show("header", menu, event.position, w, cx);
                }
            }),
        )
    }
}
