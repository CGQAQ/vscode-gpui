//! The categories to the left of the settings.
use super::*;
use settings::toc::Entry;

const ROW: f32 = 22.;

pub(super) fn render<B: gpui::UniformListDecoration + 'static>(
    page: &Page,
    bars: B,
    cx: &mut Context<Workbench>,
) -> impl IntoElement + use<B> {
    let p = theme::palette(cx);
    div()
        .id("settings-contents")
        .rows("Categories", page.contents.entries.len())
        .track_focus(&page.contents_focus)
        .w(px(200.))
        .flex_shrink_0()
        .flex()
        .border_r_1()
        .border_color(rgb(p.border))
        .child(
            uniform_list(
                "settings-categories",
                page.contents.entries.len(),
                cx.processor(|app, range: std::ops::Range<usize>, w, cx| {
                    let Some(Tab::Settings(page)) =
                        app.tabs.iter().find(|t| matches!(t, Tab::Settings(_)))
                    else {
                        return vec![];
                    };
                    let searching = !page.filter.read(cx).value().trim().is_empty();
                    let focused = page.contents_focus.is_focused(w);
                    (page.contents.entries.get(range.clone()).into_iter())
                        .flatten()
                        .zip(range)
                        .map(|(entry, i)| {
                            let chosen = entry.id == page.contents.category;
                            entry_row(app, i, entry, chosen, focused, searching, cx)
                        })
                        .collect()
                }),
            )
            .track_scroll(&page.contents.scroll)
            .with_decoration(bars)
            .size_full(),
        )
}

fn entry_row(
    app: &Workbench,
    index: usize,
    entry: &Entry,
    chosen: bool,
    focused: bool,
    searching: bool,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let p = theme::palette(cx);
    let id = entry.id.clone();
    let toggle = entry.id.clone();
    let mut chevron = div().id(("fold", index)).w(px(18.)).flex_shrink_0();
    if let Some(open) = entry.open {
        let symbol = if open {
            (app.product_icons).get("chevron-down", icons::CHEVRON_DOWN)
        } else {
            (app.product_icons).get("chevron-right", icons::CHEVRON_RIGHT)
        };
        chevron = chevron
            .child(icon(symbol, 16., p.text))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.preference_action(Action::Fold(toggle.clone(), !open), w, cx);
            }));
    }
    row()
        .id(("category", index))
        .role(Role::TreeItem)
        .says(entry.label.clone())
        .branch(entry.depth, entry.open)
        .aria_position_in_set(index)
        .aria_selected(chosen)
        .follows(chosen && focused, app)
        .h(px(ROW))
        .w_full()
        .min_w_0()
        .cursor_pointer()
        .pl(px(8. * entry.depth as f32))
        .pr(px(6.))
        .text_color(rgb(if chosen { p.bright } else { p.text }))
        .when(chosen && focused, |s| s.bg(rgb(p.line)))
        .when(chosen, |s| s.font_weight(FontWeight::BOLD))
        .hover(move |s| s.hovered(p))
        .child(chevron)
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(translated(entry.label.clone())),
        )
        .when(searching, |s| {
            s.child(
                div()
                    .flex_shrink_0()
                    .pl(px(4.))
                    .opacity(0.8)
                    .child(format!("({})", entry.count)),
            )
        })
        .on_click(cx.listener(move |app, _, w, cx| {
            app.preference_action(Action::Category(id.clone()), w, cx);
        }))
}
