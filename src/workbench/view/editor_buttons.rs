//! What extensions add to an editor as buttons.
use super::*;
use crate::workbench::menus::PlaceButton;

/// The picture of a button that has a color of its own.
fn art_in(art: menus::TitleArt, color: u32, cx: &gpui::App) -> gpui::AnyElement {
    match art {
        menus::TitleArt::Glyph(svg) => icon(&svg, 16., color).into_any_element(),
        art => toolbar_icon(art, cx),
    }
}

impl Workbench {
    /// The narrow part of the button that runs a file.
    pub(super) fn run_arrow(
        &self,
        id: impl Into<gpui::ElementId>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let glyph = icons::drawn('\u{eab4}');
        let glyph = self.product_icons.get("chevron-down", glyph);
        tool_button(id, "Run or Debug...", cx)
            .w(px(14.))
            .ml(px(-3.))
            .child(icon(glyph, 12., theme::palette(cx).icon))
    }

    /// Over the lower right corner of an editor, beside a minimap of this width.
    pub(super) fn floating_tools(
        &self,
        ix: usize,
        aside: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        // The window has a button of its own there for workspaces.
        let path = self.text_of(ix).and_then(|doc| doc.path.as_deref());
        let has_own = path.is_some_and(|path| {
            projects::from_editor::is_workspace(path) || self.offers_merge(path)
        });
        let corner = [28. + aside, if has_own { 52. } else { 18. }];
        self.corner_tools(self.text_buttons(ix), corner, cx)
    }

    /// Buttons so far from the right and the bottom.
    pub(in crate::workbench) fn corner_tools(
        &self,
        buttons: Vec<PlaceButton>,
        [right, bottom]: [f32; 2],
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let is_single = buttons.len() == 1;
        let colors = theme::palette(cx);
        let height = if is_single { 28. } else { 22. };
        let tools = buttons.into_iter().enumerate().map(|(at, button)| {
            let PlaceButton {
                title,
                art,
                tooltip,
                enabled,
                press,
                ..
            } = button;
            let look = row()
                .id(("editor-content", at))
                .named(Role::Button, title.clone())
                .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
                .h(px(height))
                .flex_shrink_0()
                .justify_center()
                .rounded(px(if is_single { 4. } else { 3. }))
                .text_size(px(11.))
                .map(|s| match at {
                    0 => s.filled(colors).when(enabled, |s| {
                        s.hover(move |s| s.bg(rgb(colors.button_hover)))
                    }),
                    _ => s
                        .text_color(rgb(colors.text))
                        .when(enabled, |s| s.hover(move |s| s.hovered(colors))),
                })
                .when(is_single, |s| s.raised(colors));
            let look = match art {
                Some(art) => look.w(px(height)).child(match at {
                    0 => art_in(art, colors.button_text, cx),
                    _ => toolbar_icon(art, cx),
                }),
                None => look.px(px(if is_single { 8. } else { 6. })).child(title),
            };
            if !enabled {
                return look.opacity(0.5);
            }
            look.cursor_pointer().on_click(cx.listener(
                move |app, event: &gpui::ClickEvent, w, cx| {
                    cx.stop_propagation();
                    app.press_place(&press, None, event.modifiers(), w, cx);
                },
            ))
        });
        let tools: Vec<_> = tools.collect();
        (!tools.is_empty()).then(|| {
            let back = theme::color(cx, "editorWidget.background", colors.editor, colors.chrome);
            row()
                .absolute()
                .right(px(right))
                .bottom(px(bottom))
                .occlude()
                .gap(px(4.))
                .when(!is_single, |s| {
                    s.px(px(4.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(rgb(back))
                        .raised(colors)
                        .outlined(colors)
                })
                .children(tools)
        })
    }

    /// In the header of a file where a tab compares several.
    pub(in crate::workbench) fn file_tools(
        &self,
        (page, file): (u64, u64),
        uri: &str,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let bar = self.toolbar(toolbars::FILES, cx);
        let (buttons, more) = self.file_buttons(page, uri, &bar);
        let id = |at: usize| ("many-tool", file as usize * 16 + at);
        let mut tools = vec![];
        for (at, button) in buttons.into_iter().enumerate() {
            let PlaceButton {
                name,
                title,
                art,
                tooltip,
                enabled,
                press,
            } = button;
            let button = tool_button(id(at), tooltip, cx)
                .children(art.map(|art| toolbar_icon(art, cx)))
                .when(!enabled, |s| s.opacity(0.5).cursor_default())
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    cx.stop_propagation();
                    if enabled {
                        app.press_place(&press, None, event.modifiers(), w, cx);
                    }
                }));
            tools.extend(self.on_file(&bar, at, (&name, title), button, cx));
        }
        let glyph = (self.product_icons).get("ellipsis", icons::ELLIPSIS);
        tools.extend(more.map(|press| {
            let more = tool_button(id(15), "More Actions", cx)
                .child(icon(glyph, 16., theme::palette(cx).icon))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.press_place(&press, None, Default::default(), w, cx);
                }));
            self.in_row("more", more, cx)
        }));
        tools
    }
}
