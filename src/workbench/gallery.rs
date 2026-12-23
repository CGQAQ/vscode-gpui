pub(super) mod commands;
mod filter;
pub(super) mod manage;
pub(super) mod query;
mod recommendations;
pub(super) mod suggest;
pub(super) mod updates;

use super::*;
use crate::registry::{self, Listing};
use query::{Query, Source};

pub(super) struct Gallery {
    pub profile: crate::installed::profiles::Selection,
    pub review_profile: bool,
    pub disabled: crate::installed::enablement::Disabled,
    pub inactive: Vec<host::Extension>,
    /// Extensions that belong to the editor.
    pub builtins: Vec<host::Extension>,
    pub updates: updates::Updates,
    pub suggest: Option<suggest::Suggest>,
    pub query: Entity<InputState>,
    /// Whether the search field has no text.
    pub blank: bool,
    pub results: Vec<Listing>,
    pub searching: bool,
    pub error: Option<String>,
    /// IDs of the search that the registry doesn't have.
    pub missing: Vec<String>,
    pub installing: Option<String>,
    pub pending_install: Option<installs::PendingInstall>,
    pub next: Option<usize>,
    recommendations: Vec<String>,
    recommendation_task: Option<Task<()>>,
    task: Option<Task<()>>,
}

impl Gallery {
    pub fn new(window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search by name, ID, link or @filter")
        });
        cx.subscribe_in(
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
            inactive: vec![],
            builtins: vec![],
            updates: Default::default(),
            suggest: None,
            query,
            blank: true,
            results: vec![],
            searching: false,
            error: None,
            missing: vec![],
            installing: None,
            pending_install: None,
            next: None,
            recommendations: vec![],
            recommendation_task: None,
            task: None,
        }
    }

    pub fn term(&self, cx: &gpui::App) -> String {
        self.query.read(cx).value().trim().to_owned()
    }
}

impl Workbench {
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
        cx.notify();
        if !self.gallery.searching {
            return;
        }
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
                cx.notify();
            });
        }));
    }

    pub(super) fn is_installed(&self, id: &str) -> bool {
        self.installed_package(id).is_some()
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
        if self.explicitly_disabled(id) {
            return Some(self.gallery.profile.name().map_or_else(
                || "Disabled for workspace".into(),
                |name| format!("Disabled in {name}"),
            ));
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
        self.is_installed(&listing.id)
            && self
                .local_info(&listing.id)
                .is_none_or(|ext| crate::installed::plan::newer(&listing.version, &ext.version))
    }

    pub(super) fn is_loaded(&self, id: &str) -> bool {
        self.extensions
            .iter()
            .any(|ext| ext.id.eq_ignore_ascii_case(id))
    }

    pub(super) fn refresh_recommendations(&mut self, cx: &mut Context<Self>) {
        self.gallery.recommendation_task = None;
        self.gallery.recommendations.clear();
        if self.disable_extensions || !self.trust.trusted || !self.side_visible(Sidebar::Extensions)
        {
            return;
        }
        let project = self.workspace.project.clone();
        self.gallery.recommendation_task = Some(cx.spawn(async move |this, cx| {
            let ids = cx
                .background_spawn(async move { recommendations::load(&project) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.trust.trusted {
                    app.gallery.recommendations = ids;
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn is_recommended(&self, id: &str) -> bool {
        self.trust.trusted
            && self.gallery.recommendations.iter().any(|item| item == id)
            && !self.is_installed(id)
            && self.local_info(id).is_none()
    }

    pub(super) fn recommended_extensions(&self, terms: &str) -> Vec<&str> {
        // IDs are normalized when loaded. Limit rows after matching so an
        // exact search can reach suggestions beyond the first page.
        self.gallery
            .recommendations
            .iter()
            .filter(|id| terms.split_whitespace().all(|term| id.contains(term)))
            .filter(|id| !self.is_installed(id) && self.local_info(id).is_none())
            .take(100)
            .map(String::as_str)
            .collect()
    }
}
