//! What the page of an extension offers for the computer that has the folder.
use super::*;

impl Workbench {
    /// Puts the extension where it is missing.
    pub(super) fn other_side_action(
        &self,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (title, aim) = self.other_side(id)?;
        let id = id.to_owned();
        let run = cx.listener(move |app: &mut Self, _: &gpui::ClickEvent, w, cx| {
            app.install_on(&id, aim, w, cx);
        });
        Some(action(title, cx).on_click(run))
    }

    /// The buttons of an extension that is only installed over there.
    pub(super) fn far_extension_action(
        &self,
        page: &ExtensionPage,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let id = page.listing.id.clone();
        if let Some(own) = &self.gallery.installing {
            let text = match own.eq_ignore_ascii_case(&id) {
                true => "Checking package…",
                false => say("Installed"),
            };
            let dim = theme::palette(cx).dim;
            return div().text_color(rgb(dim)).child(text).into_any_element();
        }
        let mut actions = row().gap(px(8.)).flex_wrap();
        let scope = self.gallery.profile.scope();
        let label = match self.explicitly_disabled(&id) {
            true => "Enable",
            false => "Disable",
        };
        let own = id.clone();
        let turn = action(label, cx)
            .tooltip(move |w, cx| Tooltip::new(format!("{label} for {scope}")).build(w, cx))
            .tooltip_show_delay(tip_delay::delay());
        actions = actions.child(turn.on_click(cx.listener(move |app, _, w, cx| {
            app.request_enablement(&own, w, cx);
        })));
        actions = actions.children(self.other_side_action(&id, cx));
        let listing = page.listing.clone();
        if page.local && !listing.version.is_empty() {
            let check = action("Check for Updates", cx)
                .tooltip(|w, cx| Tooltip::new("Check this extension ID on Open VSX").build(w, cx))
                .tooltip_show_delay(tip_delay::delay());
            actions = actions.child(check.on_click(cx.listener(move |app, _, w, cx| {
                app.check_update(listing.id.clone(), listing.version.clone(), w, cx);
            })));
        } else if !page.local && self.can_update(&listing) {
            let update = action("Update", cx);
            actions = actions.child(update.on_click(cx.listener(move |app, _, w, cx| {
                app.install_listing(listing.clone(), w, cx);
            })));
        }
        let uninstall = action("Uninstall", cx);
        actions
            .child(uninstall.on_click(cx.listener(move |app, _, w, cx| {
                app.uninstall_there(&id, None, w, cx);
            })))
            .into_any_element()
    }
}
