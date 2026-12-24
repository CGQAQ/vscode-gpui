//! The banner of a window in Restricted Mode.
use super::*;
use crate::workbench::projects::untitled;

const HEIGHT: f32 = 26.;

impl Workbench {
    /// Where the parts of the window begin, below its title.
    pub(in crate::workbench) fn window_top(&self) -> f32 {
        let banner = if self.banner_shown() { HEIGHT } else { 0. };
        self.frame.top + banner
    }

    fn restricted_note(&self) -> &'static str {
        let project = &self.workspace.project;
        if project.window.is_some() {
            "Restricted Mode is intended for safe code browsing. Trust this window to enable all features."
        } else if project.file.is_some() || untitled::is_untitled(project) {
            "Restricted Mode is intended for safe code browsing. Trust this workspace to enable all features."
        } else {
            "Restricted Mode is intended for safe code browsing. Trust this folder to enable all features."
        }
    }

    pub(super) fn window_banner(
        &self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.banner_shown() {
            return None;
        }
        let [back, text, info] = letter_banner::colors(cx);
        let message = translated(self.restricted_note());
        let bar = &self.parts.banner;
        let items = bar.draw(text, 3., w);
        let shield = self.product_icons.get("shield", icons::drawn('\u{eb53}'));
        let close = self.product_icons.get("close", icons::CLOSE);
        let mut links = row().flex_shrink_0().gap(px(6.));
        let [manage, help, (id, name, shut)] = Self::banner_items();
        for (id, title, run) in [manage, help] {
            let link = div().underline().child(translated(title));
            links = links.child(
                items
                    .add(id, link, run, cx)
                    .named(Role::Link, translated(title)),
            );
        }
        let shut = items
            .add(id, div().child(icon(close, 16., text)), shut, cx)
            .says(translated(name))
            .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
            .tooltip_show_delay(tip_delay::delay());
        let spoken = format!("{message} Use navigation keys to access banner actions.");
        Some(
            row()
                .id("window-banner")
                .named(Role::Banner, spoken)
                .track_focus(&bar.focus)
                .on_key_down(cx.listener(|app, event, w, cx| app.banner_key(event, w, cx)))
                .relative()
                .w_full()
                .h(px(HEIGHT))
                .flex_shrink_0()
                .pl(px(10.))
                .pr(px(10.))
                .gap(px(6.))
                .bg(rgb(back))
                .text_color(rgb(text))
                .text_size(px(12.))
                .child(icon(shield, 16., info))
                .child(div().min_w_0().truncate().child(message))
                .child(links)
                .child(spacer())
                .child(shut)
                .children(items.finish()),
        )
    }
}
