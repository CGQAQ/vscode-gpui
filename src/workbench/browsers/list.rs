//! The lists of open browser tabs and of the pages that were open.
use super::*;
use crate::webview::{Right, origin};
use crate::workbench::locale::say;
use crate::workbench::view::{icon, roles::Spoken as _, tool_button};
use gpui::{Div, Role, div, img, px, rgb};
use quick_input::matching::Query;
use suggest::Icon;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Tabs,
    History,
    /// What a site may use.
    Rights,
    /// The devices that a page can be shown on.
    Devices,
    /// The name that sites get, which is typed.
    Agent,
}

#[derive(Clone, Debug, PartialEq)]
enum Target {
    Tab(String),
    New,
    Visit(u64, String),
    Right(Right, Option<bool>),
    Device(usize),
}

/// The site of a list of permissions, and what changes when it is saved.
struct Site {
    shared: Rc<storage::Shared>,
    origin: String,
    changes: BTreeMap<Right, Option<bool>>,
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
    site: Option<Site>,
}

impl Menu {
    pub fn title(&self) -> String {
        match &self.site {
            Some(site) => format!("Permissions for {}", rights::displayed(&site.origin)),
            None => match self.kind {
                Kind::Tabs => "Browser Tabs".into(),
                Kind::Devices => "Emulate Device".into(),
                Kind::Agent => "Emulate User Agent".into(),
                _ => say("Browser History").into(),
            },
        }
    }

    /// Whether it has no rows, only a text to type.
    pub fn is_input(&self) -> bool {
        self.kind == Kind::Agent
    }

    pub fn prompt(&self) -> &'static str {
        match self.kind {
            Kind::Tabs => "Select a browser tab",
            Kind::History => "Filter browser history",
            Kind::Rights => "Filter permissions",
            Kind::Devices => "Select a device preset",
            Kind::Agent => "User agent string (leave empty for the usual one)",
        }
    }

    pub fn buttons(&self, choice: &Choice) -> Vec<quick_access::Button> {
        use quick_access::Button;
        match self.rows.get(choice.index).map(|row| &row.target) {
            Some(Target::Visit(..)) if choice.group.is_some() => {
                vec![Button::Forget, Button::Day]
            }
            Some(Target::Visit(..) | Target::Tab(_)) => vec![Button::Forget],
            Some(Target::Right(right, decision)) => {
                let allowed = decision.or(right.is_free().then_some(true));
                let mut buttons = vec![];
                if allowed != Some(true) {
                    buttons.push(Button::Allow);
                }
                if allowed != Some(false) {
                    buttons.push(Button::Block);
                }
                if decision.is_some() {
                    buttons.push(Button::Reset);
                }
                buttons
            }
            _ => vec![],
        }
    }

    /// What the button of a row does.
    pub fn tip(&self) -> &'static str {
        match self.kind {
            Kind::Tabs => "Close",
            _ => "Remove from History",
        }
    }

    fn clear_tip(&self) -> &'static str {
        match self.kind {
            Kind::Tabs => "Close All",
            _ => "Clear All History",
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

    pub(super) fn list_rights(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.load_browser_store(cx);
        let Some(page) = self.shown_browser() else {
            return;
        };
        let Some(origin) = origin(&page.url) else {
            let text = "Permissions can only be managed for web pages.";
            return self.message("info", text, cx);
        };
        let site = Site {
            shared: page.shared.clone(),
            origin,
            changes: BTreeMap::new(),
        };
        let menu = Menu {
            kind: Kind::Rights,
            rows: vec![],
            site: Some(site),
        };
        self.pick(Picker::Browser(Box::new(menu)), w, cx);
    }

    /// Choose a device, or type the name that sites get.
    pub(super) fn list_devices(&mut self, agent: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !agent {
            return self.show_pages(Kind::Devices, w, cx);
        }
        let menu = Menu {
            kind: Kind::Agent,
            rows: vec![],
            site: None,
        };
        let now = self.shown_agent().unwrap_or("").to_owned();
        self.pick_with_query(Picker::Browser(Box::new(menu)), &now, w, cx);
        self.query.update(cx, |query, cx| {
            query.set_selected_range(0..query.value().len(), cx);
        });
    }

    fn show_pages(&mut self, kind: Kind, w: &mut Window, cx: &mut Context<Self>) {
        let menu = Menu {
            kind,
            rows: vec![],
            site: None,
        };
        self.pick(Picker::Browser(Box::new(menu)), w, cx);
    }

    fn right_rows(&self, site: &Site) -> Vec<Row> {
        let rows = Right::offered().map(|right| {
            let store = &self.browsers.store;
            let stored = store.right(&site.shared.key, &site.origin, right);
            let decision = site.changes.get(&right).copied().unwrap_or(stored);
            let (title, what) = rights::words(right);
            Row {
                target: Target::Right(right, decision),
                icon: match right {
                    Right::Location => Icon::Drawn("location", '\u{eb1a}'),
                    Right::Camera => Icon::Drawn("device-camera", '\u{eada}'),
                    Right::Microphone => Icon::Drawn("mic", '\u{ec12}'),
                    Right::Sensors => Icon::Drawn("compass", '\u{ebd5}'),
                    Right::Clipboard => Icon::Drawn("clippy", '\u{eac0}'),
                    Right::Notifications => Icon::Drawn("bell", '\u{eaa2}'),
                },
                title: title.to_owned(),
                detail: format!("{} · {what}", rights::state(right, decision)),
                group: String::new(),
            }
        });
        rows.collect()
    }

    /// The history of the page in the editor, or of new tabs.
    fn visits_scope(&self) -> &str {
        self.shown_browser()
            .map_or(store::GLOBAL, |page| &page.shared.key)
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
        let visits = self.browsers.store.visits(self.visits_scope());
        let rows = store::newest(visits).into_iter().map(|visit| Row {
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
            Kind::Rights => match &menu.site {
                Some(site) => self.right_rows(site),
                None => vec![],
            },
            Kind::Devices => {
                let rows = devices::preset_rows().enumerate();
                let rows = rows.map(|(at, (name, size))| Row {
                    target: Target::Device(at),
                    icon: Icon::Drawn("device-mobile", '\u{eadb}'),
                    title: name.to_owned(),
                    detail: size,
                    group: String::new(),
                });
                rows.collect()
            }
            Kind::Agent => vec![],
        };
        let query = Query::new(&self.query.read(cx).value());
        // The tabs and the permissions keep their order while someone types.
        let sorted = matches!(kind, Kind::History | Kind::Devices) && !query.is_empty();
        let mut group = String::new();
        let mut choices = vec![];
        for (index, row) in rows.iter().enumerate() {
            let (title, detail) = (&row.title, &row.detail);
            let marks = query.marks(title);
            let detail_marks = query.marks(detail).filter(|_| kind != Kind::Rights);
            if marks.is_none() && detail_marks.is_none() {
                continue;
            }
            let starts = row.group != group;
            group.clone_from(&row.group);
            choices.push(Choice {
                index,
                title: title.clone(),
                detail: detail.clone(),
                score: usize::from(marks.is_none()),
                marks: marks.unwrap_or_default(),
                detail_marks: detail_marks.unwrap_or_default(),
                group: (starts && !group.is_empty() && !sorted).then(|| group.clone().into()),
                ..Default::default()
            });
        }
        if sorted {
            let name = |row: &Choice| (row.score == 0).then(|| row.title.clone());
            choices.sort_by_cached_key(|row| query.rank(name(row).as_deref()));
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
        if let Some(site) = menu.site {
            // Enter saves, as the button does.
            return self.set_rights(&site.shared, &site.origin, &site.changes, cx);
        }
        if menu.kind == Kind::Agent {
            let agent = self.query.read(cx).value();
            return self.use_agent(&agent, w, cx);
        }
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
            Some(Target::Device(at)) => self.use_preset(at, w, cx),
            Some(Target::Right(..)) | None => {}
        }
    }

    /// A tab that belongs to a file cannot show another page.
    fn reopen_page(&mut self, url: &str, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        self.open_placed(
            false,
            w,
            cx,
            |app, place, w, cx| match crate::webview::file_path(url) {
                Some(path) => app.open_browser_file(&path, place, w, cx),
                None => app.open_browser(url, place, w, cx),
            },
        )?;
        Ok(())
    }

    /// Close the tab of a row, forget its visit or its whole day, or change a
    /// permission. The list stays open.
    pub(in crate::workbench) fn press_page_button(
        &mut self,
        index: usize,
        button: quick_access::Button,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use quick_access::Button;
        let decision = match button {
            Button::Allow => Some(true),
            Button::Block => Some(false),
            _ => None,
        };
        let Some(Picker::Browser(menu)) = &mut self.picker else {
            return;
        };
        let day = button == Button::Day;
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
                let ids = ids.collect();
                self.forget_visits(ids, cx);
            }
            Some(Target::Visit(id, _)) => self.forget_visits([id].into(), cx),
            Some(Target::Right(right, _)) => {
                if let Some(site) = &mut menu.site {
                    let store = &self.browsers.store;
                    let stored = store.right(&site.shared.key, &site.origin, right);
                    match stored == decision {
                        true => site.changes.remove(&right),
                        false => site.changes.insert(right, decision),
                    };
                }
            }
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
        let scope = self.visits_scope().to_owned();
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
            Kind::Rights | Kind::Devices | Kind::Agent => {}
            Kind::History => {
                for tab in &mut self.tabs {
                    if let Tab::Browser(page) = tab {
                        page.visit = None;
                    }
                }
                let scope = self.visits_scope().to_owned();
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
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .pb(px(6.))
            .child(div().flex_1().child(menu.title()));
        if let Some(site) = &menu.site {
            let count = site.changes.len();
            let text = match count {
                1 => "Save 1 Change".to_owned(),
                _ => format!("Save {count} Changes"),
            };
            let save = div()
                .id("save-permissions")
                .named(Role::Button, text.clone())
                .px(px(9.))
                .py(px(2.))
                .rounded(px(3.))
                .cursor_pointer()
                .filled(colors)
                .hover(|s| s.bg(rgb(colors.button_hover)))
                .text_size(px(12.))
                .child(text)
                .on_click(cx.listener(|app, _, w, cx| {
                    cx.stop_propagation();
                    app.choose(app.selected, w, cx);
                }));
            return header
                .min_h(px(28.))
                .when(count > 0, |header| header.child(save));
        }
        let glyph = match menu.kind {
            Kind::Tabs => ("close-all", '\u{eac1}'),
            Kind::Devices | Kind::Agent => return header,
            _ => ("trash", '\u{ea81}'),
        };
        let glyph = self.product_icons.get(glyph.0, icons::drawn(glyph.1));
        header.child(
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
