//! The menu inside of a page.
use super::*;
use crate::webview::PageMenu;
use crate::workbench::locale::NativeMenu;
use gpui::ClipboardItem;

/// Runs an entry of the menu that a page opened last, by its place.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct PageAct(pub usize);

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    Open {
        url: String,
        behind: bool,
    },
    Outside(String),
    Copy(String),
    /// What the browser does to its text.
    Edit(&'static str),
    Command(&'static str),
}

/// A group starts where there is no entry.
fn entries(menu: &PageMenu, ways: (bool, bool)) -> Vec<Option<(&'static str, bool, Act)>> {
    let mut all = vec![];
    if let Some(url) = &menu.link {
        let open = |behind| Act::Open {
            url: url.clone(),
            behind,
        };
        all.push(Some(("Open Link in New Tab", true, open(true))));
        all.push(Some((
            "Open Link in External Browser",
            true,
            Act::Outside(url.clone()),
        )));
        all.push(None);
        all.push(Some(("Copy Link", true, Act::Copy(url.clone()))));
    }
    if let Some(url) = &menu.image {
        if !all.is_empty() {
            all.push(None);
        }
        let open = Act::Open {
            url: url.clone(),
            behind: true,
        };
        all.push(Some(("Open Image in New Tab", true, open)));
        all.push(Some(("Copy Image URL", true, Act::Copy(url.clone()))));
    }
    if menu.editable {
        for (title, command, enabled) in [
            ("Cut", "cut", menu.selection),
            ("Copy", "copy", menu.selection),
            ("Paste", "paste", true),
            ("Paste as Plain Text", "pasteAndMatchStyle", true),
            ("Select All", "selectAll", true),
        ] {
            all.push(Some((title, enabled, Act::Edit(command))));
        }
    } else if menu.selection {
        all.push(Some(("Copy", true, Act::Edit("copy"))));
    }
    if all.is_empty() {
        if ways.0 {
            all.push(Some(("Back", true, Act::Command(BACK))));
        }
        if ways.1 {
            all.push(Some(("Forward", true, Act::Command(FORWARD))));
        }
        all.push(Some(("Reload", true, Act::Command(RELOAD))));
    }
    all
}

/// Links can lead to programs. Only pages and mail go to other programs.
fn may_leave(url: &str) -> bool {
    let scheme = url::Url::parse(url).map(|url| url.scheme().to_owned());
    scheme.is_ok_and(|scheme| matches!(&*scheme, "http" | "https" | "mailto"))
}

impl Workbench {
    pub(super) fn show_page_menu(
        &mut self,
        id: &str,
        menu: PageMenu,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.browser_page(id) else {
            return;
        };
        let place = page.browser.place(&menu, w);
        let mut acts = vec![];
        let mut shown = NativeMenu::new();
        for entry in entries(&menu, page.ways) {
            shown = match entry {
                Some((title, enabled, act)) => {
                    acts.push(act);
                    let run = Box::new(PageAct(acts.len() - 1));
                    shown.menu_with_disabled(title, !enabled, run)
                }
                None => shown.separator(),
            };
        }
        self.browsers.menu = Some((id.to_owned(), acts));
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            // Nobody closes the menu of a hidden window.
            return;
        }
        shown.show(place, w, cx);
    }

    pub(super) fn run_page_act(&mut self, act: &PageAct, w: &mut Window, cx: &mut Context<Self>) {
        let Some((id, acts)) = self.browsers.menu.take() else {
            return;
        };
        let (Some(act), Some(ix)) = (acts.get(act.0), self.browser_index(&id)) else {
            return;
        };
        let result = match act {
            Act::Open { url, behind } => self.open_beside_page(ix, url, *behind, w, cx),
            Act::Outside(url) if may_leave(url) => {
                self.visit(url, sites::From::Elsewhere, w, cx).detach();
                Ok(())
            }
            Act::Outside(_) => Err(anyhow::anyhow!("Only web pages open in another browser.")),
            Act::Copy(text) => {
                crate::workbench::clipboard::put(ClipboardItem::new_string(text.clone()), cx);
                Ok(())
            }
            Act::Edit(command) => match self.browser_page(&id) {
                Some(page) => page.browser.edit(command),
                None => Ok(()),
            },
            Act::Command(command) => {
                self.browser_action(&id, command, w, cx);
                Ok(())
            }
        };
        if let Err(error) = result {
            self.message("warn", error.to_string(), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(menu: PageMenu, ways: (bool, bool)) -> Vec<&'static str> {
        let entries = entries(&menu, ways).into_iter();
        entries
            .map(|entry| entry.map_or("-", |entry| entry.0))
            .collect()
    }

    #[test]
    fn a_menu_is_about_what_was_clicked() {
        let link = Some("http://a.test/".to_owned());
        let menu = PageMenu {
            link: link.clone(),
            image: link,
            ..Default::default()
        };
        let expected = [
            "Open Link in New Tab",
            "Open Link in External Browser",
            "-",
            "Copy Link",
            "-",
            "Open Image in New Tab",
            "Copy Image URL",
        ];
        assert_eq!(titles(menu, (true, true)), expected);
        let field = PageMenu {
            editable: true,
            ..Default::default()
        };
        let shown = entries(&field, (true, true));
        let shown = shown.iter().flatten();
        let enabled: Vec<_> = shown.filter(|entry| entry.1).map(|entry| entry.0).collect();
        assert_eq!(enabled, ["Paste", "Paste as Plain Text", "Select All"]);
        assert_eq!(
            titles(Default::default(), (true, false)),
            ["Back", "Reload"]
        );
        assert_eq!(titles(Default::default(), (false, false)), ["Reload"]);
    }

    #[test]
    fn links_never_start_other_programs() {
        assert!(may_leave("https://a.test/") && may_leave("mailto:a@b.test"));
        for url in [
            "file:///c:/a.exe",
            "ms-settings:",
            "javascript:1",
            "cmd",
            "",
        ] {
            assert!(!may_leave(url), "{url}");
        }
    }
}
