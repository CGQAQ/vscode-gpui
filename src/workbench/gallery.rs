mod attention;
pub(super) mod auto;
mod by_id;
pub(super) mod commands;
pub(super) mod everywhere;
mod filter;
mod found;
pub(super) mod icons;
mod kept;
mod limits;
pub(super) mod manage;
pub(super) mod menus;
pub(super) mod needs;
pub(super) mod page;
pub(super) mod query;
pub(super) mod recommend;
mod recommendations;
pub(super) mod releases;
pub(super) mod rules;
pub(super) mod shelves;
pub(super) mod suggest;
mod suited;
pub(super) mod trust;
pub(super) mod updates;

use super::*;
use crate::registry::{self, Listing};
use crate::workbench::locale::Hint;
use anyhow::Context as _;
use query::{Query, Source};
use std::collections::BTreeSet;

pub(super) struct Gallery {
    pub profile: crate::installed::profiles::Selection,
    pub review_profile: bool,
    pub disabled: crate::installed::enablement::Disabled,
    /// Extensions that all profiles have.
    pub everywhere: BTreeSet<String>,
    pub inactive: Vec<host::Extension>,
    /// Extensions that belong to the editor.
    pub builtins: Vec<host::Extension>,
    pub updates: updates::Updates,
    pub auto: auto::Auto,
    pub channels: crate::installed::channels::Channels,
    pub suggest: Option<suggest::Suggest>,
    pub query: Entity<InputState>,
    /// Whether the search field has no text.
    pub blank: bool,
    /// What the text asks for, and the text itself.
    pub asked: Query,
    asked_text: String,
    pub shelves: shelves::Shelves,
    pub icons: icons::Icons,
    pub results: Vec<Listing>,
    pub searching: bool,
    pub error: Option<String>,
    /// IDs of the search that the registry doesn't have.
    pub missing: Vec<String>,
    pub installing: Option<String>,
    pub pending_install: Option<installs::PendingInstall>,
    /// The window loads again once this extension is installed.
    pub awaited: Option<String>,
    pub turned_on: Option<installs::TurnedOn>,
    pub next: Option<usize>,
    limits: limits::Limits,
    pub rules: rules::Rules,
    recommend: recommend::State,
    /// Whether the view was open in this window.
    visited: bool,
    recommendations: Vec<String>,
    recommendation_task: Option<Task<()>>,
    /// Looks for the version that a page should show.
    channel_lookup: Option<Task<()>>,
    /// Tells a screen reader what a search found.
    found: Option<Task<()>>,
    task: Option<Task<()>>,
}

impl Gallery {
    pub fn new(window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let query = cx.new(|cx| {
            InputState::new(window, cx).hint("Search by name, ID, link or @filter", window, cx)
        });
        cx.subscribe_here(
            &query,
            window,
            |app, _, event: &InputEvent, w, cx| match event {
                InputEvent::Change => {
                    app.suggest_filters(false, cx);
                    app.search_extensions(cx);
                }
                InputEvent::PressEnter { .. } => app.enter_extension_query(w, cx),
                InputEvent::Blur => {
                    app.gallery.suggest = None;
                    cx.notify();
                }
                _ => {}
            },
        )
        .detach();
        Self {
            profile: Default::default(),
            review_profile: false,
            disabled: Default::default(),
            everywhere: Default::default(),
            inactive: vec![],
            builtins: vec![],
            updates: Default::default(),
            auto: auto::Auto::new(),
            channels: Default::default(),
            suggest: None,
            query,
            blank: true,
            asked: Query::default(),
            asked_text: String::new(),
            shelves: shelves::Shelves::new(cx),
            icons: Default::default(),
            results: vec![],
            searching: false,
            error: None,
            missing: vec![],
            installing: None,
            pending_install: None,
            awaited: None,
            turned_on: None,
            next: None,
            limits: Default::default(),
            rules: rules::Rules::new(),
            recommend: Default::default(),
            visited: false,
            recommendations: vec![],
            recommendation_task: None,
            channel_lookup: None,
            found: None,
            task: None,
        }
    }

    pub fn term(&self, cx: &gpui::App) -> String {
        self.query.read(cx).value().trim().to_owned()
    }
}

impl Workbench {
    /// Another view opened in the side bar. `before` was there.
    pub(super) fn leave_view(&mut self, before: Sidebar, w: &mut Window, cx: &mut Context<Self>) {
        let now = self.sidebar == Sidebar::Extensions;
        self.gallery.visited |= now || before == Sidebar::Extensions;
        let key = "extensions.closeExtensionDetailsOnViewChange";
        if now || !self.gallery.visited || self.settings.get(key, "") != true {
            return;
        }
        let pages: Vec<_> = (0..self.tabs.len())
            .filter(|&ix| matches!(self.tabs[ix], Tab::Extension(_)))
            .collect();
        if !pages.is_empty() {
            self.remove_tabs(pages, &[], true, w, cx);
        }
    }

    pub(super) fn lookup_extension(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disable_extensions || registry::split(id).is_none() || id.len() > 200 {
            return;
        }
        self.show_side(Sidebar::Extensions, window, cx);
        self.set_extension_query(format!("@id:{id}"), window, cx);
    }

    pub(super) fn set_extension_query(
        &mut self,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.gallery.suggest = None;
        self.gallery
            .query
            .update(cx, |input, cx| input.set_value(value, window, cx));
        window.focus(&self.gallery.query.focus_handle(cx), cx);
        self.search_extensions(cx);
    }

    pub(super) fn search_extensions(&mut self, cx: &mut Context<Self>) {
        // Dropping the old task cancels its debounce and ignores any in-flight response.
        self.gallery.task = None;
        self.gallery.results.clear();
        self.gallery.missing.clear();
        self.gallery.next = None;
        self.fetch_page(0, cx);
    }

    pub(super) fn more_results(&mut self, cx: &mut Context<Self>) {
        if !self.gallery.searching
            && let Some(offset) = self.gallery.next
        {
            self.fetch_page(offset, cx);
        }
    }

    fn fetch_page(&mut self, offset: usize, cx: &mut Context<Self>) {
        let term = self.gallery.term(cx);
        self.gallery.error = None;
        self.gallery.blank = term.is_empty();
        let query = Query::parse(&term);
        self.gallery.searching =
            !self.disable_extensions && !term.is_empty() && query.source() == Source::Registry;
        self.gallery.asked = query.clone();
        self.gallery.asked_text = term.clone();
        self.read_limits(cx);
        cx.notify();
        if !self.gallery.searching {
            self.tell_found_later(cx);
            return;
        }
        self.gallery.found = None;
        self.gallery.task = Some(cx.spawn(async move |this, cx| {
            if offset == 0 {
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
            }
            let search = query.search();
            let result = cx
                .background_spawn(async move { registry::search::find(&search, offset) })
                .await;
            let _ = this.update(cx, |app, cx| {
                let gallery = &mut app.gallery;
                if gallery.term(cx) != term {
                    return;
                }
                gallery.searching = false;
                match result {
                    Ok(found) => {
                        gallery.next = found.page.next;
                        gallery.missing.extend(found.missing);
                        for item in found.page.items {
                            if !gallery
                                .results
                                .iter()
                                .any(|ext| ext.id.eq_ignore_ascii_case(&item.id))
                            {
                                gallery.results.push(item);
                            }
                        }
                    }
                    Err(error) => gallery.error = Some(format!("{error:#}")),
                }
                if offset == 0 {
                    app.tell_found(cx);
                }
                cx.notify();
            });
        }));
    }

    /// What the registry said about an extension in this window.
    pub(super) fn listing(&self, id: &str) -> Option<&Listing> {
        let popular = &self.gallery.shelves.popular.items;
        let mut all = self.gallery.results.iter().chain(popular);
        all.find(|item| item.id.eq_ignore_ascii_case(id))
    }

    pub(super) fn is_installed(&self, id: &str) -> bool {
        self.installed_package(id).is_some()
    }

    /// Here or on the computer that has the folder.
    pub(super) fn is_anywhere(&self, id: &str) -> bool {
        self.is_installed(id) || self.far_version(id).is_some()
    }

    pub(super) fn installed_package(&self, id: &str) -> Option<&PathBuf> {
        self.installed.iter().find(|path| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case(id))
        })
    }

    pub(super) fn explicitly_disabled(&self, id: &str) -> bool {
        self.gallery.disabled.contains(&id.to_ascii_lowercase())
    }

    pub(super) fn disabled_reason(&self, id: &str) -> Option<String> {
        if let Some(search) = self.developer.hides(id) {
            return Some(format!("Off during {search}"));
        }
        if crate::cli::session().is_without(id) {
            return Some("Off until the app closes, by --disable-extension".into());
        }
        if self.explicitly_disabled(id) {
            return Some(self.gallery.profile.name().map_or_else(
                || "Disabled for workspace".into(),
                |name| format!("Disabled in {name}"),
            ));
        }
        if let Some(reason) = self.refusal(id).filter(|_| self.is_installed(id)) {
            return Some(reason);
        }
        if let Some(reason) = self.restricted_limits(id).and_then(|it| it.reason()) {
            return Some(reason);
        }
        let dependency = self
            .gallery
            .inactive
            .iter()
            .find(|ext| ext.id.eq_ignore_ascii_case(id))?
            .blocked_by
            .as_ref()?;
        Some(format!("Requires disabled extension {dependency}"))
    }

    pub(super) fn local_info(&self, id: &str) -> Option<&host::Extension> {
        self.extensions
            .iter()
            .chain(&self.gallery.inactive)
            .chain(&self.gallery.builtins)
            .find(|ext| ext.id.eq_ignore_ascii_case(id))
    }

    pub(super) fn is_builtin(&self, id: &str) -> bool {
        let mut own = self.gallery.builtins.iter();
        own.any(|ext| ext.id.eq_ignore_ascii_case(id))
    }

    pub(super) fn can_update(&self, listing: &Listing) -> bool {
        let newer = |version: &str| crate::installed::plan::newer(&listing.version, version);
        let is_older = match self.is_installed(&listing.id) {
            true => self
                .local_info(&listing.id)
                .is_none_or(|ext| newer(&ext.version)),
            false => self.far_version(&listing.id).is_some_and(newer),
        };
        is_older && listing.version_refusal().is_none()
    }

    pub(super) fn is_loaded(&self, id: &str) -> bool {
        self.extensions
            .iter()
            .any(|ext| ext.id.eq_ignore_ascii_case(id))
    }
}
