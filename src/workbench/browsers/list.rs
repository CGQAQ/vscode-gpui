//! The lists of open browser tabs and of the pages that were open.
use super::*;
use crate::workbench::view::{icon, tool_button};
use gpui::{Div, div, img, px, rgb};
use suggest::Icon;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Tabs,
    History,
}

#[derive(Clone, Debug, PartialEq)]
enum Target {
    Tab(String),
    New,
    Visit(u64, String),
}

struct Row {
    target: Target,
    icon: Icon,
    title: String,
    detail: String,
    /// The group or the day.
    group: String,
}

pub(in crate::workbench) struct Menu {
    kind: Kind,
    rows: Vec<Row>,
}

impl Menu {
    pub fn title(&self) -> &'static str {
        match self.kind {
            Kind::Tabs => "Browser Tabs",
            Kind::History => "Browser History",
        }
    }

    pub fn prompt(&self) -> &'static str {
        match self.kind {
            Kind::Tabs => "Select a browser tab",
            Kind::History => "Filter browser history",
        }
    }

    pub fn buttons(&self, choice: &Choice) -> Vec<quick_access::Button> {
        use quick_access::Button;
        match self.rows.get(choice.index).map(|row| &row.target) {
            Some(Target::Visit(..)) if choice.group.is_some() => {
                vec![Button::Forget, Button::Day]
            }
            Some(Target::Visit(..) | Target::Tab(_)) => vec![Button::Forget],
            _ => vec![],
        }
    }

    /// What the button of a row does.
    pub fn tip(&self) -> &'static str {
        match self.kind {
            Kind::Tabs => "Close",
            Kind::History => "Remove from History",
        }
    }

    fn clear_tip(&self) -> &'static str {
        match self.kind {
            Kind::Tabs => "Close All",
            Kind::History => "Clear All History",
        }
    }
}

/// The name of the day of a visit, for someone who looks at `now`.
fn day(time: i64, now: &jiff::Zoned) -> String {
    let Ok(time) = jiff::Timestamp::from_millisecond(time) else {
        return String::new();
    };
    let day = time.to_zoned(now.time_zone().clone()).date();
    if day == now.date() {
        return "Today".into();
    }
    if now
        .date()
        .yesterday()
        .is_ok_and(|yesterday| day == yesterday)
    {
        return "Yesterday".into();
    }
    day.strftime("%B %-d, %Y").to_string()
}

impl Workbench {
    pub(super) fn list_browsers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.show_pages(Kind::Tabs, w, cx);
    }

    pub(super) fn list_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.load_browser_store(cx);
        self.show_pages(Kind::History, w, cx);
    }

    fn show_pages(&mut self, kind: Kind, w: &mut Window, cx: &mut Context<Self>) {
        let menu = Menu { kind, rows: vec![] };
        self.pick(Picker::Browser(Box::new(menu)), w, cx);
    }

    fn tab_rows(&self) -> Vec<Row> {
        let mut rows = vec![];
        for group in 0..self.groups.len() {
            for &ix in self.groups.indices(group) {
                if let Tab::Browser(page) = &self.tabs[ix] {
                    rows.push(Row {
                        target: Target::Tab(page.id.clone()),
                        icon: page.icon().map_or(suggest::GLOBE, Icon::Picture),
                        title: page.label.clone(),
                        detail: match page.url == BLANK {
                            true => String::new(),
                            false => plain_url(&page.url).to_owned(),
                        },
                        group: format!("Group {}", group + 1),
                    });
                }
            }
        }
        // The names of groups help only between several.
        if rows.first().map(|row| &row.group) == rows.last().map(|row| &row.group) {
            rows.iter_mut().for_each(|row| row.group.clear());
        }
        rows
    }

    fn history_rows(&self) -> Vec<Row> {
        let now = jiff::Zoned::now();
        let visits = self.browsers.store.visits(store::GLOBAL);
        // Several can have the same second. The last one of them comes first.
        let mut visits: Vec<_> = visits.iter().rev().collect();
        visits.sort_by_key(|visit| std::cmp::Reverse(visit.time));
        let rows = visits.into_iter().map(|visit| Row {
            target: Target::Visit(visit.id, visit.url.clone()),
            icon: self.visit_icon(visit),
            title: match visit.title.is_empty() {
                true => visit.url.clone(),
                false => visit.title.clone(),
            },
            detail: match visit.title.is_empty() {
                true => String::new(),
                false => visit.url.clone(),
            },
            group: day(visit.time, &now),
        });
        rows.collect()
    }

    pub(in crate::workbench) fn list_pages(&mut self, cx: &mut Context<Self>) {
        let Some(Picker::Browser(menu)) = &self.picker else {
            return;
        };
        let kind = menu.kind;
        let marked = self.choices.get(self.selected).map(|choice| choice.index);
        let marked = marked.and_then(|index| menu.rows.get(index));
        let marked = marked.map(|row| row.target.clone());
        let mut rows = match kind {
            Kind::Tabs => self.tab_rows(),
            Kind::History => self.history_rows(),
        };
        let query = self.query.read(cx).value().to_lowercase();
        let mut group = String::new();
        let mut choices = vec![];
        for (index, row) in rows.iter().enumerate() {
            let (title, detail) = (&row.title, &row.detail);
            let marks = quick_access::marks(title, &query);
            let detail_marks = quick_access::marks(detail, &query);
            if !query.is_empty() && marks.is_none() && detail_marks.is_none() {
                continue;
            }
            let starts = row.group != group;
            group.clone_from(&row.group);
            choices.push(Choice {
                index,
                title: title.clone(),
                detail: detail.clone(),
                marks: marks.unwrap_or_default(),
                detail_marks: detail_marks.unwrap_or_default(),
                group: (starts && !group.is_empty()).then(|| group.clone().into()),
                ..Default::default()
            });
        }
        if kind == Kind::Tabs {
            // This row stays whatever is typed.
            choices.push(Choice {
                index: rows.len(),
                title: "New Integrated Browser Tab".into(),
                ..Default::default()
            });
            rows.push(Row {
                target: Target::New,
                icon: Icon::Drawn("add", '\u{ea60}'),
                title: String::new(),
                detail: String::new(),
                group: String::new(),
            });
        }
        let shown = match self.tabs.get(self.active) {
            Some(Tab::Browser(page)) => Some(Target::Tab(page.id.clone())),
            _ => None,
        };
        let wanted = marked.or(shown);
        let is_wanted = |choice: &Choice| Some(&rows[choice.index].target) == wanted.as_ref();
        self.selected = match query.is_empty() {
            true => choices.iter().position(is_wanted).unwrap_or(0),
            false => 0,
        };
        self.choices = choices;
        if let Some(Picker::Browser(menu)) = &mut self.picker {
            menu.rows = rows;
        }
        self.choice_scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    pub(in crate::workbench) fn choose_page(
        &mut self,
        menu: Menu,
        item: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row = item.and_then(|index| menu.rows.into_iter().nth(index));
        match row.map(|row| row.target) {
            Some(Target::Tab(id)) => {
                if let Some(ix) = self.browser_index(&id) {
                    self.activate(ix, w, cx);
                }
            }
            Some(Target::New) => self.browser_command(OPEN, w, cx),
            Some(Target::Visit(_, url)) => {
                let shown = match self.tabs.get(self.active) {
                    Some(Tab::Browser(page)) if page.file.is_none() => Some(page.id.clone()),
                    _ => None,
                };
                let result = match shown {
                    Some(id) => self.browse(&id, &url, w, cx),
                    None => self.reopen_page(&url, w, cx),
                };
                if let Err(error) = result {
                    self.message("warn", error.to_string(), cx);
                }
            }
            None => {}
        }
    }

    /// A tab that belongs to a file cannot show another page.
    fn reopen_page(&mut self, url: &str, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let placement = self.browser_place(false);
        match crate::webview::file_path(url) {
            Some(path) => self.open_browser_file(&path, placement, w, cx)?,
            None => self.open_browser(url, placement, w, cx)?,
        };
        Ok(())
    }

    /// Close the tab of a row, or forget its visit or its whole day. The list
    /// stays open.
    pub(in crate::workbench) fn forget_page(
        &mut self,
        index: usize,
        day: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Picker::Browser(menu)) = &self.picker else {
            return;
        };
        match menu.rows.get(index).map(|row| row.target.clone()) {
            Some(Target::Tab(id)) => {
                if let Some(ix) = self.browser_index(&id) {
                    self.close(ix, w, cx);
                }
            }
            Some(Target::Visit(..)) if day => {
                let day = &menu.rows[index].group;
                let rows = menu.rows.iter().filter(|row| row.group == *day);
                let ids = rows.filter_map(|row| match row.target {
                    Target::Visit(id, _) => Some(id),
                    _ => None,
                });
                self.forget_visits(ids.collect(), cx);
            }
            Some(Target::Visit(id, _)) => self.forget_visits([id].into(), cx),
            _ => return,
        }
        self.stay_in_list(w, cx);
    }

    fn forget_visits(&mut self, ids: BTreeSet<u64>, cx: &mut Context<Self>) {
        // A page that is still open is not added again by its title.
        for tab in &mut self.tabs {
            if let Tab::Browser(page) = tab
                && (page.visit.as_ref()).is_some_and(|(_, visit)| ids.contains(&visit.id))
            {
                page.visit = None;
            }
        }
        let scope = store::GLOBAL.to_owned();
        self.change_browser_store(store::Edit::Forget { scope, ids }, cx);
    }

    fn clear_pages(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Picker::Browser(menu)) = &self.picker else {
            return;
        };
        match menu.kind {
            Kind::Tabs => {
                for ix in (0..self.tabs.len()).rev() {
                    if matches!(self.tabs[ix], Tab::Browser(_)) {
                        self.close(ix, w, cx);
                    }
                }
            }
            Kind::History => {
                for tab in &mut self.tabs {
                    if let Tab::Browser(page) = tab {
                        page.visit = None;
                    }
                }
                let scope = store::GLOBAL.to_owned();
                self.change_browser_store(store::Edit::Clear { scope }, cx);
            }
        }
        self.stay_in_list(w, cx);
    }

    fn stay_in_list(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.list_pages(cx);
        let query = self.query.focus_handle(cx);
        // Closing a tab gives the keyboard to the next one.
        w.defer(cx, move |w, cx| w.focus(&query, cx));
    }

    pub(in crate::workbench) fn pages_header(&self, menu: &Menu, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let glyph = match menu.kind {
            Kind::Tabs => ("close-all", '\u{eac1}'),
            Kind::History => ("trash", '\u{ea81}'),
        };
        let glyph = self.product_icons.get(glyph.0, icons::drawn(glyph.1));
        div()
            .flex()
            .flex_row()
            .items_center()
            .pb(px(6.))
            .child(div().flex_1().child(menu.title()))
            .child(
                tool_button("clear-pages", menu.clear_tip(), cx)
                    .child(icon(glyph, 15., colors.text))
                    .on_click(cx.listener(|app, _, w, cx| {
                        cx.stop_propagation();
                        app.clear_pages(w, cx);
                    })),
            )
    }

    pub(in crate::workbench) fn page_icon(
        &self,
        menu: &Menu,
        index: usize,
        cx: &gpui::App,
    ) -> Option<gpui::AnyElement> {
        let colors = theme::palette(cx);
        Some(match &menu.rows.get(index)?.icon {
            Icon::Drawn(name, glyph) => {
                let glyph = self.product_icons.get(name, icons::drawn(*glyph));
                icon(glyph, 16., colors.link).into_any_element()
            }
            Icon::Picture(image) => img(image.clone())
                .size(px(16.))
                .flex_shrink_0()
                .text_color(rgb(colors.text))
                .into_any_element(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_have_names() {
        let now: jiff::Zoned = "2026-03-01T00:30:00+01:00[Europe/Berlin]".parse().unwrap();
        let at = |text: &str| {
            let time: jiff::Zoned = text.parse().unwrap();
            day(time.timestamp().as_millisecond(), &now)
        };
        assert_eq!(at("2026-03-01T00:10:00+01:00[Europe/Berlin]"), "Today");
        assert_eq!(at("2026-02-28T23:50:00+01:00[Europe/Berlin]"), "Yesterday");
        assert_eq!(at("2026-02-28T23:50:00+00:00[UTC]"), "Today");
        assert_eq!(
            at("2025-12-05T12:00:00+01:00[Europe/Berlin]"),
            "December 5, 2025"
        );
    }
}
