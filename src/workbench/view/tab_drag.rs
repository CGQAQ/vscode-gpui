//! An editor can be moved while a drag is in progress by an extension.
//! Resolve it by the same identity as the extension host, never a stale index.
use super::*;

#[derive(Clone)]
pub(super) struct TabDrag {
    owner: gpui::EntityId,
    id: String,
    title: String,
}

impl Render for TabDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        div()
            .max_w(px(240.))
            .truncate()
            .text_size(px(13.))
            .px(px(12.))
            .py(px(6.))
            .rounded(px(3.))
            .shadow_md()
            .bg(rgb(colors.tab))
            .text_color(rgb(colors.tab_text))
            .border_1()
            .border_color(rgb(colors.accent))
            .child(self.title.clone())
    }
}

impl Workbench {
    pub(super) fn draggable_tab(
        &self,
        row: Stateful<Div>,
        ix: usize,
        group: usize,
        slot: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let accent = theme::palette(cx).accent;
        let drag = TabDrag {
            owner: cx.entity_id(),
            id: self.tabs[ix].tab_id(),
            title: self.tabs[ix].title().to_owned(),
        };
        row.on_drag(drag, |item, _, _, cx| cx.new(|_| item.clone()))
            .when(cx.has_active_drag(), |tab| {
                tab.children([false, true].map(|after| {
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .w(relative(0.5))
                        .map(|s| if after { s.right_0() } else { s.left_0() })
                        .drag_over::<TabDrag>(move |s, _, _, _| {
                            let s = s.border_color(rgb(accent));
                            if after {
                                s.border_r_2()
                            } else {
                                s.border_l_2()
                            }
                        })
                        .on_drop(cx.listener(move |app, drag: &TabDrag, w, cx| {
                            app.drop_tab(drag, group, slot + usize::from(after), w, cx);
                        }))
                }))
            })
    }

    pub(super) fn drop_tab(
        &mut self,
        drag: &TabDrag,
        group: usize,
        slot: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if drag.owner != cx.entity_id() {
            return;
        }
        let Some(ix) = self.tabs.iter().position(|tab| tab.tab_id() == drag.id) else {
            return;
        };
        if self.groups.insert_at(ix, group, slot) {
            self.activate(ix, true, w, cx);
        }
    }
}
