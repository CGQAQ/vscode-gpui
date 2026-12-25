//! The buttons at the end of a test in Testing. The table has them as VS Code
//! registers them, and those of extensions stand between them.
use super::{
    testing::{RUN, WATCH, WATCHING, run_color},
    *,
};
use crate::workbench::{
    menus::between,
    test_tree::{buttons, spot_of},
};
use host::testing::Item;

const DEBUG: char = '\u{eba8}';
const COVER: char = '\u{ec2d}';
const REFRESH: char = '\u{eb37}';
const HALT: char = '\u{ead7}';

impl Workbench {
    fn test_glyph(&self, act: &str, cx: &gpui::App) -> (&[u8], u32) {
        let colors = theme::palette(cx);
        let (name, own, color) = match act {
            "run" => ("testing-run-icon", RUN, run_color(cx)),
            "debug" => ("testing-debug-icon", icons::drawn(DEBUG), colors.text),
            "coverage" => ("testing-coverage-icon", icons::drawn(COVER), colors.text),
            "refresh" => ("testing-refresh-tests", icons::drawn(REFRESH), colors.text),
            "cancelRefresh" => (
                "testing-cancel-refresh-tests",
                icons::drawn(HALT),
                colors.text,
            ),
            "unwatch" => ("testing-turn-continuous-run-off", WATCHING, colors.link),
            _ => ("testing-turn-continuous-run-on", WATCH, colors.text),
        };
        (self.product_icons.get(name, own), color)
    }

    /// They come with the pointer or on the chosen row.
    pub(super) fn buttons_of_test(
        &self,
        item: &Item,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let own = buttons(item, self.testing.refreshing).into_iter();
        let own = own.map(|(act, tool)| {
            let (glyph, color) = self.test_glyph(act, cx);
            let button = tool_button(act, tool.title, cx)
                .size(px(20.))
                .child(icon(glyph, 15., color));
            let button = match tool.enabled {
                true => {
                    let id = item.id.clone();
                    let button = button.on_click(cx.listener(
                        move |app, event: &gpui::ClickEvent, _, cx| {
                            cx.stop_propagation();
                            // With Shift the profiles are chosen first.
                            let act = match act {
                                "watch" if event.modifiers().shift => "watchUsing",
                                _ => act,
                            };
                            app.test_action(act, Some(&id), cx);
                        },
                    ));
                    self.in_row(act, button, cx)
                }
                false => (button.opacity(0.5).cursor_default())
                    .on_click(|_, _, cx| cx.stop_propagation()),
            };
            (tool.order, button)
        });
        let own = own.collect();
        let buttons = between(own, self.spot_tools(&spot_of(item), "test-row", cx));
        let place = (!buttons.is_empty())
            .then(|| row_files::above_end("test-row", selected, theme::palette(cx)))?;
        Some(place.when(selected, |s| s.visible()).children(buttons))
    }
}
