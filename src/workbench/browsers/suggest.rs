//! What the address bar offers while someone types: the address itself, a
//! search, pages from the history, favorites and other tabs.
use super::*;
use crate::workbench::locale::say;
use address::{Engine, Kind};

const ENGINE: &str = "workbench.browser.searchEngine";

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    /// Load this address.
    Go(String),
    /// Go to another tab and leave this one, which is empty.
    Tab(String),
}

/// The button at the end of a row.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Extra {
    Engine,
    Forget(u64),
    Unstar(String),
}

impl Extra {
    pub fn tip(&self) -> &'static str {
        match self {
            Self::Engine => "Configure Search Engine",
            Self::Forget(_) => "Remove from History",
            Self::Unstar(_) => "Remove from Favorites",
        }
    }

    pub fn picture(&self) -> (&'static str, char) {
        match self {
            Self::Engine => ("settings-gear", '\u{eb51}'),
            Self::Forget(_) => ("close", '\u{ea76}'),
            Self::Unstar(_) => ("trash", '\u{ea81}'),
        }
    }
}

#[derive(Clone)]
pub(super) enum Icon {
    Drawn(&'static str, char),
    Picture(Arc<gpui::Image>),
}

pub(super) const GLOBE: Icon = Icon::Drawn("globe", '\u{eb01}');
const SEARCH: Icon = Icon::Drawn("search", '\u{ea6d}');
const STAR: Icon = Icon::Drawn("star", '\u{ea6a}');

#[derive(Clone)]
pub(super) struct Row {
    /// The name of the group that starts here.
    pub group: Option<&'static str>,
    pub icon: Icon,
    pub title: String,
    pub detail: String,
    pub act: Act,
    pub extra: Option<Extra>,
}

#[derive(Default)]
pub(super) struct List {
    /// What the rows are for.
    text: String,
    pub rows: Vec<Row>,
    /// Without any text no row is marked at first.
    pub active: Option<usize>,
    pub scroll: gpui::ScrollHandle,
}

impl List {
    pub fn step(&mut self, back: bool) {
        let count = self.rows.len();
        if count > 0 {
            let next = match self.active {
                Some(at) => (at + if back { count - 1 } else { 1 }) % count,
                None if back => count - 1,
                None => 0,
            };
            self.active = Some(next);
            self.scroll.scroll_to_item(next);
        }
    }
}

/// The address or a search for the text. The likely one comes first.
fn first(text: &str, engine: Option<Engine>) -> Vec<Row> {
    let text = text.trim();
    let kind = address::kind(text);
    if kind == Kind::Empty {
        return vec![];
    }
    let row = |icon, title: String, act, extra| Row {
        group: None,
        icon,
        title,
        detail: String::new(),
        act,
        extra,
    };
    let go = row(GLOBE, text.to_owned(), Act::Go(text.to_owned()), None);
    let Some(engine) = engine else {
        return vec![go];
    };
    let title = format!("{text} - {} Search", engine.label());
    let search = row(
        SEARCH,
        title,
        Act::Go(engine.address(text)),
        Some(Extra::Engine),
    );
    match kind {
        Kind::Address => vec![go, search],
        Kind::Words => vec![search],
        _ => vec![search, go],
    }
}

/// Whether the letters are in the text in this order.
fn has(text: &str, typed: &str) -> bool {
    let mut letters = text.chars().flat_map(char::to_lowercase);
    let mut typed = typed.chars().flat_map(char::to_lowercase);
    typed.all(|letter| letters.any(|other| other == letter))
}

impl Workbench {
    /// The row that Enter would open, below the address with the keyboard.
    pub(in crate::workbench) fn address_choice(&self, w: &Window, cx: &App) -> Option<String> {
        let page = self.shown_browser()?;
        let list = page.list.as_ref()?;
        let at = list.active?;
        let row = list.rows.get(at)?;
        let here = page.address.focus_handle(cx).is_focused(w);
        here.then(|| {
            let place = format!("{} of {}", at + 1, list.rows.len());
            view::roles::words([&row.title, &row.detail, &place])
        })
    }

    fn engine(&self) -> Option<Engine> {
        Engine::of(self.settings.get(ENGINE, "").as_str().unwrap_or("bing"))
    }

    pub(super) fn address_hint(&self) -> &'static str {
        match self.engine() {
            Some(_) => "Search or enter URL",
            None => "Enter a URL",
        }
    }

    pub(super) fn visit_icon(&self, visit: &store::Visit) -> Icon {
        match self.browsers.store.icon(visit) {
            Some(png) if fits_a_tab(&png) => Icon::Picture(Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                png,
            ))),
            _ => GLOBE,
        }
    }

    fn address_rows(&self, page: &Page, text: &str) -> Vec<Row> {
        let typed = text.trim();
        let mut rows = first(typed, self.engine());
        let mut add = |group, new: Vec<Row>| {
            let new = new.into_iter().enumerate();
            rows.extend(new.map(|(ix, row)| Row {
                group: (ix == 0).then_some(group),
                ..row
            }));
        };
        let visits = self.browsers.store.visits(&page.shared.key);
        let visits = store::suggested(visits, typed, &page.url).into_iter();
        let visits = visits.map(|visit| {
            let (title, detail) = match visit.title.is_empty() {
                true => (visit.url.clone(), String::new()),
                false => (visit.title.clone(), visit.url.clone()),
            };
            Row {
                group: None,
                icon: self.visit_icon(visit),
                title,
                detail,
                act: Act::Go(visit.url.clone()),
                extra: Some(Extra::Forget(visit.id)),
            }
        });
        let name = if typed.is_empty() {
            say("Recents")
        } else {
            say("History")
        };
        add(name, visits.collect());
        let place = self.favorites_place();
        let favorites = self.browsers.store.favorites(&place).iter();
        let favorites = favorites.filter(|url| **url != page.url && has(url, typed));
        let favorites = favorites.map(|url| Row {
            group: None,
            icon: STAR,
            title: url.clone(),
            detail: String::new(),
            act: Act::Go(url.clone()),
            extra: Some(Extra::Unstar(url.clone())),
        });
        add(say("Favorites"), favorites.collect());
        // An empty tab gives way to another one.
        if page.is_new() {
            let others = self.tabs.iter().filter_map(|tab| match tab {
                Tab::Browser(other) if other.id != page.id && !other.is_new() => Some(other),
                _ => None,
            });
            let others = others.filter(|other| has(&other.title, typed) || has(&other.url, typed));
            let others = others.map(|other| Row {
                group: None,
                icon: other.icon().map_or(GLOBE, Icon::Picture),
                title: other.label.clone(),
                detail: plain_url(&other.url).to_owned(),
                act: Act::Tab(other.id.clone()),
                extra: None,
            });
            add(say("Open Tabs"), others.collect());
        }
        rows
    }

    /// Show the list for the text in the address bar. It opens on focus, and
    /// again when someone types after Escape.
    pub(super) fn suggest_addresses(&mut self, id: &str, typed: bool, cx: &mut Context<Self>) {
        let Some(page) = self.browser_page(id).filter(|page| page.file.is_none()) else {
            return;
        };
        if page.list.is_none() && !typed {
            self.load_browser_store(cx);
        }
        self.renew_suggestions(id, false, cx);
    }

    fn renew_suggestions(&mut self, id: &str, stay: bool, cx: &mut Context<Self>) {
        let Some(page) = self.browser_page(id) else {
            return;
        };
        let text = page.address.read(cx).value().to_string();
        let rows = self.address_rows(page, &text);
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        let list = page.list.get_or_insert_default();
        list.active = match stay {
            true => list.active.filter(|at| *at < rows.len()),
            false => (!text.trim().is_empty()).then_some(0),
        };
        (list.text, list.rows) = (text, rows);
        if !stay {
            list.scroll.scroll_to_item(0);
        }
        cx.notify();
    }

    /// Enter takes the row that is marked, or the text if the list is closed.
    pub(super) fn accept_address(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.browser_page(id).filter(|page| page.file.is_none()) else {
            return;
        };
        let text = page.address.read(cx).value().to_string();
        let list = page.list.as_ref().filter(|list| list.text == text);
        let row = list.and_then(|list| list.rows.get(list.active?));
        let act = match row {
            Some(row) => Some(row.act.clone()),
            None => first(&text, self.engine())
                .into_iter()
                .next()
                .map(|row| row.act),
        };
        if let Some(act) = act {
            self.take_suggestion(id, act, w, cx);
        }
    }

    pub(super) fn take_suggestion(
        &mut self,
        id: &str,
        act: Act,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match act {
            Act::Go(address) => {
                if let Err(error) = self.browse(id, &address, w, cx) {
                    self.message("warn", error.to_string(), cx);
                }
            }
            Act::Tab(other) => {
                if let Some(ix) = self.browser_index(id) {
                    self.close(ix, w, cx);
                }
                if let Some(ix) = self.browser_index(&other) {
                    self.activate(ix, w, cx);
                }
            }
        }
    }

    /// The button of a row. The list stays open.
    pub(super) fn press_suggestion(
        &mut self,
        id: &str,
        extra: Extra,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match extra {
            Extra::Engine => return self.show_settings(Some(&format!("@id:{ENGINE}")), w, cx),
            Extra::Forget(visit) => {
                if let Some(page) = self.browser_page(id) {
                    let scope = page.shared.key.clone();
                    let ids = BTreeSet::from([visit]);
                    self.change_browser_store(store::Edit::Forget { scope, ids }, cx);
                }
            }
            Extra::Unstar(url) => self.set_favorite(&url, false, cx),
        }
        self.renew_suggestions(id, true, cx);
    }

    /// Escape closes the list. Without a list it takes back what was typed.
    pub(super) fn leave_address(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        if page.list.take().is_none() {
            page.set_address(w, cx);
            if !page.is_new() {
                let focus = page.browser.focus_handle(cx);
                w.focus(&focus, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn step_address(&mut self, id: &str, back: bool, cx: &mut Context<Self>) {
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        match &mut page.list {
            Some(list) => list.step(back),
            None => return self.renew_suggestions(id, false, cx),
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(text: &str, engine: &str) -> Vec<String> {
        let rows = first(text, Engine::of(engine)).into_iter();
        rows.map(|row| row.title).collect()
    }

    #[test]
    fn the_likely_way_comes_first() {
        assert_eq!(
            titles("example.com", "bing"),
            ["example.com", "example.com - Bing Search"]
        );
        assert_eq!(
            titles(" two words ", "google"),
            ["two words - Google Search"]
        );
        assert_eq!(
            titles("cats", "duckduckgo"),
            ["cats - DuckDuckGo Search", "cats"]
        );
        assert_eq!(titles("cats", "none"), ["cats"]);
        assert_eq!(titles("  ", "bing"), [""; 0]);
        let row = first("two words", Engine::of("bing")).remove(0);
        assert_eq!(
            row.act,
            Act::Go("https://www.bing.com/search?q=two+words".into())
        );
        assert_eq!(row.extra, Some(Extra::Engine));
    }

    #[test]
    fn letters_have_to_be_in_order() {
        assert!(has("http://Example.org/", "exorg") && has("abc", ""));
        assert!(!has("http://example.org/", "orgex"));
    }

    #[test]
    fn the_mark_goes_around() {
        let mut list = List {
            rows: first("cats", Engine::of("bing")),
            ..Default::default()
        };
        list.step(true);
        assert_eq!(list.active, Some(1));
        list.step(false);
        assert_eq!(list.active, Some(0));
        let mut empty = List::default();
        empty.step(true);
        assert_eq!(empty.active, None);
    }
}
