//! The title of Run and Debug: what starts next, and launch.json.
use super::*;

impl Workbench {
    pub(in crate::workbench::view) fn launcher(&self, cx: &mut Context<Self>) -> Option<Div> {
        let hides = self.debug_flag("debug.hideLauncherWhileDebugging")
            || self.debug_toolbar_location() == Toolbar::Docked;
        if !self.is_trusted() || self.host.is_none() || !self.debug.has_launcher(hides) {
            return None;
        }
        let colors = theme::palette(cx);
        let launch = self.debug.launch.as_ref().filter(|_| self.debug.can_launch);
        let (name, title) = match launch {
            Some(launch) => (launch.name.clone(), launch.title()),
            None => (
                say("No Configurations").to_owned(),
                "Debug Launch Configurations".to_owned(),
            ),
        };
        let start_color = theme::named(cx, "debugIcon.startForeground", colors.sidebar);
        let spoken = roles::words(["Debug Launch Configurations", &*name]);
        let start = tool_button("debug-launch", "Start Debugging", cx)
            .size(px(20.))
            .child(icon(RESUME, 14., start_color))
            .on_click(cx.listener(|app, _, _, cx| {
                cx.stop_propagation();
                app.start_launch(cx);
            }));
        let choice = row()
            .id("debug.chooseLaunch")
            .named(Role::ComboBox, spoken)
            .min_w_0()
            .h(px(20.))
            .pl(px(3.))
            .gap(px(2.))
            .rounded(px(3.))
            .cursor_pointer()
            .hover(|s| s.hovered(colors))
            .child(div().truncate().text_size(px(12.)).child(name))
            .child(icon(icons::CHEVRON_DOWN, 12., colors.sidebar_text))
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .on_click(cx.listener(|app, _, w, cx| app.command(&Cmd("debug.chooseLaunch"), w, cx)));
        let field = row()
            .min_w_0()
            .max_w(px(150.))
            .h(px(22.))
            .rounded(px(3.))
            .field(colors)
            .child(self.in_header(start, cx))
            .child(self.in_header(choice, cx));
        let gear = self.product_icons.get("gear", icons::SETTINGS_GEAR);
        let bar = self.toolbar(toolbars::CONTAINER, cx);
        let title = "Open 'launch.json'";
        let line = (row().min_w_0().gap(px(2.)).child(field))
            .children(self.head_tool(&bar, "debug.configure", gear, title, cx))
            .children(self.hidden_button(&bar, "launcher-hidden", cx));
        Some(line)
    }

    /// What extensions add to the title of Run and Debug.
    pub(in crate::workbench::view) fn debug_title(
        &self,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let spot = MenuSpot::new("viewContainer/title", Some(0), json!({}));
        self.spot_title(&spot, cx)
    }
}
