//! The size of pages: one for each site, and one for all others.
use super::*;

const DEFAULT: &str = "workbench.browser.pageZoom";
pub(super) const SHOWN: Duration = Duration::from_millis(750);

/// The sizes a page can have.
pub(super) const FACTORS: [f64; 17] = [
    0.25,
    1. / 3.,
    0.5,
    2. / 3.,
    0.75,
    0.8,
    0.9,
    1.,
    1.1,
    1.25,
    1.5,
    1.75,
    2.,
    2.5,
    3.,
    4.,
    5.,
];

/// The step that is closest to a factor. Factors multiply, so this compares
/// their logarithms.
fn nearest(factor: f64) -> usize {
    let distance = |step: &usize| (FACTORS[*step].ln() - factor.max(0.01).ln()).abs();
    (0..FACTORS.len())
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .unwrap_or(7)
}

pub(super) fn percent(step: usize) -> String {
    format!("{}%", (FACTORS[step] * 100.).round())
}

/// What `setting` says: a size, or the one of the window.
fn standard(setting: Option<&str>, window: f64) -> usize {
    let step = |text: &str| (0..FACTORS.len()).find(|step| percent(*step) == text);
    setting.and_then(step).unwrap_or_else(|| nearest(window))
}

/// Sites on other ports are other sites.
pub(super) fn site(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

impl Page {
    /// The next larger or smaller size.
    pub(super) fn next_zoom(&self, larger: bool) -> Option<usize> {
        match larger {
            true => Some(self.zoom + 1).filter(|step| *step < FACTORS.len()),
            false => self.zoom.checked_sub(1),
        }
    }
}

/// How much larger the window is than usual.
pub(super) fn of_window(w: &Window) -> f64 {
    #[cfg(windows)]
    return crate::webview::zoom(w);
    #[cfg(not(windows))]
    {
        let _ = w;
        1.
    }
}

impl Workbench {
    fn standard_zoom(&self, w: &Window) -> usize {
        standard(self.settings.get(DEFAULT, "").as_str(), of_window(w))
    }

    /// Give each page the size of its site, and the device that it is shown on.
    pub(in crate::workbench) fn sync_page_zoom(&mut self, w: &Window) {
        if !self.has_browsers() {
            return;
        }
        let standard = self.standard_zoom(w);
        let store = &self.browsers.store;
        for tab in &mut self.tabs {
            let Tab::Browser(page) = tab else { continue };
            let own = site(&page.url).and_then(|site| store.zoom(&page.shared.key, &site));
            page.zoom = own.map_or(standard, |own| nearest(f64::from(own) / 100.));
            page.browser.set_zoom(FACTORS[page.zoom]);
        }
        self.sync_devices(w);
    }

    /// `None` goes back to the size that other sites have.
    pub(super) fn zoom_page(
        &mut self,
        id: &str,
        larger: Option<bool>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let standard = self.standard_zoom(w);
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        let step = match larger {
            Some(larger) => page.next_zoom(larger).unwrap_or(page.zoom),
            None => standard,
        };
        let scope = page.shared.key.clone();
        let is_private = page.shared.kind == storage::Kind::Ephemeral;
        let shown = cx.spawn({
            let id = id.to_owned();
            async move |this, cx| {
                cx.background_executor().timer(SHOWN).await;
                let _ = this.update(cx, |app, cx| {
                    if let Some(page) = app.browser_page_mut(&id) {
                        page.zoomed = None;
                        cx.notify();
                    }
                });
            }
        });
        page.zoomed = Some((step >= standard, shown));
        let percent = (FACTORS[step] * 100.).round();
        let words = format!("Page Zoom: {percent}%");
        let site = site(&page.url);
        if let Some(site) = site {
            let percent = Some((FACTORS[step] * 100.).round() as u32);
            // A private tab remembers that it does not follow the others.
            let percent = percent.filter(|_| is_private || step != standard);
            let edit = store::Edit::Zoom {
                scope,
                site,
                percent,
            };
            self.change_browser_store(edit, cx);
        }
        self.sync_page_zoom(w);
        self.speak(&words, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_of_the_window_is_the_standard() {
        for (window, size) in [
            (1., "100%"),
            (1.2, "125%"),
            (1.44, "150%"),
            (1.728, "175%"),
            (0.8333, "80%"),
            (0.01, "25%"),
            (20., "500%"),
        ] {
            for setting in [None, Some("Match Window"), Some("wrong")] {
                assert_eq!(percent(standard(setting, window)), size, "{window}");
            }
            assert_eq!(percent(standard(Some("67%"), window)), "67%");
        }
    }

    #[test]
    fn sites_have_a_port() {
        assert_eq!(site("http://a.test/b?c").as_deref(), Some("a.test"));
        assert_eq!(site("https://a.test:443/").as_deref(), Some("a.test"));
        assert_eq!(site("http://a.test:81/").as_deref(), Some("a.test:81"));
        assert_eq!(site("http://[::1]:81/").as_deref(), Some("[::1]:81"));
        for other in ["about:blank", "file:///C:/a.html", ""] {
            assert_eq!(site(other), None, "{other}");
        }
    }
}
