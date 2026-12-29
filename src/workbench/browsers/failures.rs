//! Pages that did not load, and certificates that are not valid.
use super::*;
use crate::workbench::locale::say;
use crate::workbench::view::roles::Spoken as _;
use crate::{
    theme::Marks as _,
    webview::Certificate,
    workbench::view::{icon, webview_cutout},
};
use gpui::{
    Div, FontWeight, Role, Stateful, StatefulInteractiveElement as _, deferred, div, px, rgb,
};

fn row() -> Div {
    div().flex().flex_row().items_center()
}

fn col() -> Div {
    div().flex().flex_col()
}

/// The numbers that browsers show with the names of errors.
fn number(name: &str) -> Option<i32> {
    Some(match name {
        "ERR_FAILED" => -2,
        "ERR_FILE_NOT_FOUND" => -6,
        "ERR_TIMED_OUT" => -7,
        "ERR_ACCESS_DENIED" => -10,
        "ERR_BLOCKED_BY_CLIENT" => -20,
        "ERR_NETWORK_CHANGED" => -21,
        "ERR_BLOCKED_BY_RESPONSE" => -27,
        "ERR_CONNECTION_CLOSED" => -100,
        "ERR_CONNECTION_RESET" => -101,
        "ERR_CONNECTION_REFUSED" => -102,
        "ERR_CONNECTION_ABORTED" => -103,
        "ERR_CONNECTION_FAILED" => -104,
        "ERR_NAME_NOT_RESOLVED" => -105,
        "ERR_INTERNET_DISCONNECTED" => -106,
        "ERR_SSL_PROTOCOL_ERROR" => -107,
        "ERR_ADDRESS_INVALID" => -108,
        "ERR_ADDRESS_UNREACHABLE" => -109,
        "ERR_SSL_VERSION_OR_CIPHER_MISMATCH" => -113,
        "ERR_CONNECTION_TIMED_OUT" => -118,
        "ERR_PROXY_CONNECTION_FAILED" => -130,
        "ERR_NAME_RESOLUTION_FAILED" => -137,
        "ERR_BAD_SSL_CLIENT_AUTH_CERT" => -117,
        "ERR_CERT_COMMON_NAME_INVALID" => -200,
        "ERR_CERT_DATE_INVALID" => -201,
        "ERR_CERT_AUTHORITY_INVALID" => -202,
        "ERR_CERT_REVOKED" => -206,
        "ERR_CERT_INVALID" => -207,
        "ERR_INVALID_URL" => -300,
        "ERR_UNKNOWN_URL_SCHEME" => -302,
        "ERR_TOO_MANY_REDIRECTS" => -310,
        "ERR_UNSAFE_PORT" => -312,
        "ERR_INVALID_RESPONSE" => -320,
        "ERR_EMPTY_RESPONSE" => -324,
        "ERR_CONTENT_DECODING_FAILED" => -330,
        "ERR_INVALID_HTTP_RESPONSE" => -370,
        _ => return None,
    })
}

fn described(name: &str) -> String {
    match number(name) {
        Some(number) => format!("{name} ({number})"),
        None => name.to_owned(),
    }
}

fn day(seconds: i64) -> String {
    let time = jiff::Timestamp::from_second(seconds).ok();
    let zone = jiff::tz::TimeZone::system();
    time.map_or_else(String::new, |time| {
        time.to_zoned(zone).strftime("%Y-%m-%d").to_string()
    })
}

fn details(certificate: &Certificate) -> [(&'static str, String); 5] {
    let days = format!("{} – {}", day(certificate.from), day(certificate.until));
    [
        (say("Error"), certificate.error.clone()),
        (say("Issuer"), certificate.issuer.clone()),
        (say("Subject"), certificate.subject.clone()),
        (say("Valid"), days),
        (say("Fingerprint"), certificate.fingerprint.clone()),
    ]
}

impl Page {
    /// The certificate that is wrong, and whether the page is there anyway.
    fn bad_certificate(&self) -> Option<(Certificate, bool)> {
        if let Some(failure) = &self.failure {
            return Some((failure.certificate.clone()?, false));
        }
        let accepted = self.shared.trust.exception(&self.url, now())?;
        Some((accepted, true))
    }

    /// Whether there is a page below the message about a failure.
    pub(super) fn has_page(&self) -> bool {
        self.browser.url().is_ok_and(|url| url != BLANK)
    }
}

impl Workbench {
    fn bold_button(
        &self,
        id: &'static str,
        text: &'static str,
        main: bool,
        cx: &gpui::App,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let button = row()
            .id(id)
            .h(px(28.))
            .px(px(12.))
            .rounded(px(3.))
            .cursor_pointer();
        match main {
            true => button
                .filled(colors)
                .hover(|s| s.bg(rgb(colors.button_hover))),
            false => (button.border_1().border_color(rgb(colors.input_border)))
                .hover(|s| s.hovered(colors)),
        }
        .child(say(text))
    }

    fn certificate_view(
        &self,
        page: &Page,
        certificate: &Certificate,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let mut table = col()
            .w_full()
            .p(px(12.))
            .gap(px(5.))
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(colors.border))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(say("Certificate Details")),
            );
        for (name, value) in details(certificate) {
            table = table.child(
                row()
                    .items_start()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(px(80.))
                            .flex_shrink_0()
                            .text_color(rgb(colors.dim))
                            .child(name),
                    )
                    .child(div().flex_1().min_w_0().child(value)),
            );
        }
        let failure = page.failure.as_ref();
        let can_return = page.ways.0 || failure.is_some_and(|f| f.kept) && page.has_page();
        let leave = match can_return {
            true => "Go Back",
            false => "Close Tab",
        };
        let (id, other) = (page.id.clone(), page.id.clone());
        col().w_full().gap(px(14.)).child(table).child(
            row()
                .gap(px(8.))
                .justify_center()
                .child(
                    self.bold_button("certificate-leave", leave, true, cx)
                        .on_click(cx.listener(move |app, _, w, cx| match can_return {
                            true => app.browser_action(&id, BACK, w, cx),
                            false => {
                                if let Some(ix) = app.browser_index(&id) {
                                    app.close(ix, w, cx);
                                }
                            }
                        })),
                )
                .child(
                    self.bold_button("certificate-proceed", "Proceed anyway (unsafe)", false, cx)
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.accept_certificate(&other, w, cx);
                        })),
                ),
        )
    }

    pub(super) fn failure_view(
        &self,
        page: &Page,
        failure: &Failure,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let red = theme::tint(cx, "errorForeground", 0xf48771, 0xa1260d);
        let bad = failure.certificate.as_ref();
        let (name, glyph, tint) = match bad {
            Some(_) => ("workspace-untrusted", '\u{ebc2}', red),
            None => ("globe", '\u{eb01}', colors.dim),
        };
        let glyph = self.product_icons.get(name, icons::drawn(glyph));
        let title = match bad {
            Some(_) => say("Certificate Error"),
            None => say("Failed to Load Page"),
        };
        let text = match bad {
            Some(_) => col()
                .items_center()
                .child(say(
                    "This site's security certificate could not be verified.",
                ))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .child("Your connection is not private."),
                ),
            None => div().child(described(&failure.code)),
        };
        let body = col()
            .w_full()
            .max_w(px(560.))
            .px(px(20.))
            .py(px(30.))
            .gap(px(10.))
            .items_center()
            .text_size(px(13.))
            .child(icon(glyph, 48., tint))
            .child(div().text_size(px(20.)).child(title))
            .child(text)
            .child(
                row()
                    .max_w_full()
                    .gap(px(6.))
                    .text_color(rgb(colors.dim))
                    .child(div().font_weight(FontWeight::BOLD).child(say("URL:")))
                    .child(div().min_w_0().truncate().child(failure.url.clone())),
            )
            .children(bad.map(|certificate| self.certificate_view(page, certificate, cx)));
        col()
            .id("browser-failure")
            .size_full()
            .overflow_y_scroll()
            .items_center()
            .justify_center()
            .child(body)
    }

    pub(super) fn accept_certificate(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        let Some(Failure {
            url,
            certificate: Some(certificate),
            ..
        }) = &page.failure
        else {
            return;
        };
        page.shared.trust.accept(certificate, now());
        let edit = store::Edit::Certificate {
            scope: page.shared.key.clone(),
            certificate: certificate.clone(),
            until: Some(Trust::end(now())),
        };
        let result = page.browser.navigate(url);
        let focus = page.browser.focus_handle(cx);
        w.focus(&focus, cx);
        self.change_browser_store(edit, cx);
        if let Err(error) = result {
            self.message("error", error.to_string(), cx);
        }
    }

    /// Without the exception no tab can show pages of this site.
    pub(super) fn revoke_certificate(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.browser_page(id) else {
            return;
        };
        let Some((certificate, _)) = page.bad_certificate() else {
            return;
        };
        let shared = page.shared.clone();
        shared.trust.revoke(&certificate);
        let edit = store::Edit::Certificate {
            scope: shared.key.clone(),
            certificate: certificate.clone(),
            until: None,
        };
        self.change_browser_store(edit, cx);
        for ix in (0..self.tabs.len()).rev() {
            let Tab::Browser(page) = &self.tabs[ix] else {
                continue;
            };
            if !Rc::ptr_eq(&page.shared, &shared) {
                continue;
            }
            page.browser.forget_certificates();
            let url = url::Url::parse(&page.url).ok();
            let host = url.as_ref().and_then(url::Url::host_str);
            if host == Some(&certificate.host) && page.failure.is_none() {
                self.close(ix, w, cx);
            }
        }
    }

    /// Stands in front of an address that is not secure.
    pub(super) fn security_mark(
        &self,
        page: &Page,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        page.bad_certificate()?;
        let colors = theme::palette(cx);
        let red = theme::tint(cx, "errorForeground", 0xf48771, 0xa1260d);
        let glyph = self
            .product_icons
            .get("workspace-untrusted", icons::drawn('\u{ebc2}'));
        let id = page.id.clone();
        Some(
            row()
                .id("browser-not-secure")
                .named(Role::Button, "Not Secure")
                .flex_shrink_0()
                .gap(px(4.))
                .px(px(4.))
                .rounded(px(3.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(rgb(red))
                .hover(|s| s.hovered(colors))
                .child(icon(glyph, 14., red))
                .child(say("Not Secure"))
                .on_mouse_down(gpui::MouseButton::Left, |_, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(cx.listener(move |app, _, _, cx| {
                    if let Some(page) = app.browser_page_mut(&id) {
                        page.notice ^= true;
                        cx.notify();
                    }
                })),
        )
    }

    pub(super) fn security_note(
        &self,
        page: &Page,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let (bad, accepted) = page.bad_certificate().filter(|_| page.notice)?;
        let colors = theme::palette(cx);
        let (id, other) = (page.id.clone(), page.id.clone());
        let mut note = col()
            .id("browser-security")
            .absolute()
            .top(px(30.))
            .left_0()
            .w(px(360.))
            .p(px(12.))
            .gap(px(8.))
            .bg(rgb(colors.picker))
            .rounded(px(5.))
            .border_1()
            .border_color(rgb(colors.input_border))
            .shadow_lg()
            .occlude()
            .text_size(px(12.))
            .children(webview_cutout(cx))
            .on_mouse_down_out(cx.listener(move |app, _, _, cx| {
                if let Some(page) = app.browser_page_mut(&id) {
                    page.notice = false;
                    cx.notify();
                }
            }))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(say("Certificate Not Trusted")),
            )
            .child(say("Your connection to this site is not secure."));
        if accepted {
            note = note
                .child(format!(
                    "You previously chose to proceed to '{}' despite a certificate error ({}).",
                    bad.host, bad.error
                ))
                .child(
                    div()
                        .id("browser-revoke")
                        .cursor_pointer()
                        .text_color(rgb(colors.link))
                        .link("Revoke and Close", cx)
                        .child(say("Revoke and Close"))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.revoke_certificate(&other, w, cx);
                        })),
                );
        }
        Some(deferred(note).with_priority(1).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_have_their_number() {
        assert_eq!(
            described("ERR_CONNECTION_REFUSED"),
            "ERR_CONNECTION_REFUSED (-102)"
        );
        assert_eq!(described("ERR_SOMETHING_NEW"), "ERR_SOMETHING_NEW");
    }

    #[test]
    fn an_accepted_certificate_is_for_one_site_and_some_days() {
        let one = Certificate {
            host: "one.test".into(),
            fingerprint: "AB".into(),
            ..Default::default()
        };
        let trust = Trust::default();
        trust.note(one.clone());
        assert_eq!(trust.exception("https://one.test/", 0), None);
        trust.accept(&one, 0);
        assert!(trust.exception("https://one.test:8443/a", 60).is_some());
        for other in ["http://one.test/", "https://two.test/", "about:blank"] {
            assert_eq!(trust.exception(other, 60), None, "{other}");
        }
        let changed = Certificate {
            fingerprint: "CD".into(),
            ..one.clone()
        };
        assert!(!trust.accepts(&changed, 60));
        assert!(!trust.accepts(&one, 8 * 24 * 60 * 60));
        assert!(!trust.refuses(&one, 60));
        assert!(trust.refuses(&one, 8 * 24 * 60 * 60));
        assert!(!trust.refuses(&changed, 60), "it may be a good one");
        trust.revoke(&one);
        assert!(!trust.accepts(&one, 60));
        assert!(trust.refuses(&one, 60));
    }
}
