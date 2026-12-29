//! Commands for the extensions that a workspace recommends: change the lists
//! in its files, hide a recommendation, and install them after a review.
use super::{
    recommendations::{
        self,
        edit::{self, List},
        ignored,
    },
    suited::{self, Suited},
    *,
};
use crate::workbench::locale::say;
use crate::workbench::{
    menus::items::{Fact, flag},
    tasks::{Source, Target},
};
use anyhow::{Context as _, Result, ensure};
use std::collections::BTreeSet;

pub(in crate::workbench) const ADD: &str =
    "workbench.extensions.action.addToWorkspaceRecommendations";
pub(in crate::workbench) const ADD_FOLDER: &str =
    "workbench.extensions.action.addToWorkspaceFolderRecommendations";
pub(in crate::workbench) const UNWANTED: &str =
    "workbench.extensions.action.addToWorkspaceIgnoredRecommendations";
pub(in crate::workbench) const UNWANTED_FOLDER: &str =
    "workbench.extensions.action.addToWorkspaceFolderIgnoredRecommendations";
pub(in crate::workbench) const CONFIGURE: &str =
    "workbench.extensions.action.configureWorkspaceRecommendedExtensions";
pub(in crate::workbench) const CONFIGURE_FOLDER: &str =
    "workbench.extensions.action.configureWorkspaceFolderRecommendedExtensions";
pub(in crate::workbench) const INSTALL: &str =
    "workbench.extensions.action.installWorkspaceRecommendedExtensions";
const LIST: &str = "workbench.extensions.action.addExtensionToWorkspaceRecommendations";
const UNLIST: &str = "workbench.extensions.action.removeExtensionFromWorkspaceRecommendations";
const IGNORE: &str = "workbench.extensions.action.ignoreRecommendation";
const UNDO_IGNORE: &str = "workbench.extensions.action.undoIgnoredRecommendation";

const FILE: &str = "extensions.json";
/// The usual list is this long, unless the workspace recommends more.
const SHOWN: usize = 8;
/// One installation can hold this many packages.
pub(in crate::workbench) const MOST: usize = 12;

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(
        id,
        ADD | ADD_FOLDER | UNWANTED | UNWANTED_FOLDER | CONFIGURE | CONFIGURE_FOLDER | INSTALL
    )
}

/// Commands that extensions run with the ID of an extension.
pub(super) fn takes_argument(id: &str) -> bool {
    matches!(id, LIST | UNLIST | IGNORE | UNDO_IGNORE)
}

#[derive(Default, PartialEq)]
enum Offer {
    #[default]
    Unknown,
    Open,
    Closed,
}

#[derive(Default)]
pub(super) struct State {
    /// What this user hides in all workspaces.
    ignored: Vec<String>,
    /// What the workspace hides.
    unwanted: Vec<String>,
    /// What the files in the folders suggest.
    suited: Vec<Suited>,
    offer: Offer,
}

enum Change {
    Set { id: String, list: List, add: bool },
    Edit,
}

/// Asks which folders, or the workspace file, a command is about.
pub(in crate::workbench) struct Places {
    items: Vec<(Option<usize>, String)>,
    checked: Option<BTreeSet<usize>>,
    change: Change,
    revision: u64,
}

impl Places {
    pub(in crate::workbench) fn prompt(&self) -> &'static str {
        match self.change {
            Change::Set { add: true, .. } => "Add extension recommendation to",
            Change::Set { .. } => "Remove extension recommendation from",
            Change::Edit => "Select workspace folder",
        }
    }

    pub(in crate::workbench) fn checked(&self) -> Option<&BTreeSet<usize>> {
        self.checked.as_ref()
    }

    pub(in crate::workbench) fn checked_mut(&mut self) -> Option<&mut BTreeSet<usize>> {
        self.checked.as_mut()
    }

    pub(in crate::workbench) fn choices(&self) -> impl Iterator<Item = (&str, &'static str)> {
        self.items.iter().map(|(folder, name)| {
            let detail = folder.map_or("", |_| say("Workspace Folder"));
            (name.as_str(), detail)
        })
    }
}

fn marker(project: &crate::workspace::Project) -> Result<PathBuf> {
    Ok(project.profile()?.with_extension("recommendations"))
}

/// The question of the notice.
fn question(ids: &[&str]) -> String {
    match ids {
        [id] => {
            format!("Do you want to install the recommended extension {id} for this repository?")
        }
        _ => format!(
            "Do you want to install the {} recommended extensions for this repository?",
            ids.len()
        ),
    }
}

impl Workbench {
    /// Read the lists now, and again whenever one of their files changes.
    pub(in crate::workbench) fn refresh_recommendations(&mut self, cx: &mut Context<Self>) {
        self.gallery.recommendation_task = None;
        if self.disable_extensions || !self.is_trusted() {
            self.gallery.recommendations.clear();
            self.gallery.recommend.suited.clear();
            return;
        }
        let project = self.workspace.project.clone();
        // Another computer says itself when something is new.
        let told = !recommendations::there(&project).is_empty();
        self.gallery.recommendation_task = Some(cx.spawn(async move |this, cx| {
            let mut stamps = None;
            loop {
                let (project, old) = (project.clone(), stamps.clone());
                let (next, read) = cx
                    .background_spawn(async move {
                        let next = Some(recommendations::stamps(&project));
                        let read = (next != old).then(|| {
                            let hidden = marker(&project).is_ok_and(|path| path.exists());
                            let ignored = settings::profile().and_then(|dir| ignored::read(&dir));
                            let ids = recommendations::load(&project);
                            let places = recommendations::places(&project, List::Unwanted);
                            let unwanted = places.into_iter().flat_map(|place| place.ids);
                            let state = State {
                                ignored: ignored.unwrap_or_default(),
                                unwanted: unwanted.collect(),
                                suited: suited::for_folders(&project),
                                offer: match hidden {
                                    true => Offer::Closed,
                                    false => Offer::Unknown,
                                },
                            };
                            (ids, state)
                        });
                        (next, read)
                    })
                    .await;
                stamps = next;
                if let Some((ids, mut state)) = read {
                    let updated = this.update(cx, |app, cx| {
                        app.gallery.recommendations = ids;
                        if state.offer == Offer::Unknown {
                            state.offer = match app.gallery.recommend.offer {
                                Offer::Unknown | Offer::Open => Offer::Open,
                                Offer::Closed => Offer::Closed,
                            };
                        }
                        app.gallery.recommend = state;
                        cx.notify();
                    });
                    if updated.is_err() {
                        return;
                    }
                }
                if told {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.read_with(cx, |_, _| ()).is_err() {
                    return;
                }
            }
        }));
    }

    /// Another folder may ask again.
    pub(in crate::workbench) fn reset_recommendations(&mut self, cx: &mut Context<Self>) {
        self.gallery.recommendations.clear();
        self.gallery.recommend.offer = Offer::Unknown;
        self.refresh_recommendations(cx);
    }

    pub(in crate::workbench) fn is_recommended(&self, id: &str) -> bool {
        self.is_trusted()
            && self.listed_here(id)
            && !self.ignores(id)
            && !self.is_anywhere(id)
            && self.local_info(id).is_none()
    }

    fn listed_here(&self, id: &str) -> bool {
        self.gallery.recommendations.iter().any(|item| item == id)
    }

    fn ignores(&self, id: &str) -> bool {
        self.gallery.recommend.ignored.iter().any(|item| item == id)
    }

    pub(in crate::workbench) fn recommended_extensions(&self, terms: &str) -> Vec<&str> {
        // IDs are normalized when loaded. Limit rows after matching so an
        // exact search can reach suggestions beyond the first page.
        self.gallery
            .recommendations
            .iter()
            .filter(|id| terms.split_whitespace().all(|term| id.contains(term)))
            .filter(|id| !self.ignores(id))
            .filter(|id| !self.is_anywhere(id) && self.local_info(id).is_none())
            .take(100)
            .map(String::as_str)
            .collect()
    }

    /// What suits the files in this window, beside what the workspace recommends.
    pub(in crate::workbench) fn other_recommendations(&self, terms: &str) -> Vec<&str> {
        let all = self.suited_extensions();
        let ids = all.into_iter().map(|item| item.id);
        ids.filter(|id| terms.split_whitespace().all(|term| id.contains(term)))
            .collect()
    }

    fn suited_extensions(&self) -> Vec<Suited> {
        if self.disable_extensions || !self.is_trusted() {
            return vec![];
        }
        let state = &self.gallery.recommend;
        let mut all = state.suited.clone();
        for tab in &self.tabs {
            let path = tab.doc().and_then(|doc| doc.path.as_deref());
            if let Some(name) = path.and_then(|path| path.file_name()?.to_str()) {
                all.extend(suited::by_file(name).map(|id| Suited {
                    id,
                    file: name.to_owned(),
                }));
            }
        }
        suited::sort(&mut all);
        all.retain(|Suited { id, .. }| {
            !self.listed_here(id)
                && !self.ignores(id)
                && !state.unwanted.iter().any(|own| own == id)
                && !self.is_anywhere(id)
                && self.local_info(id).is_none()
        });
        all
    }

    /// What the view lists without a search: first what the workspace recommends.
    pub(super) fn all_recommendations(&self) -> Vec<&str> {
        let mut ids = self.recommended_extensions("");
        let room = SHOWN.saturating_sub(ids.len());
        ids.extend(self.other_recommendations("").into_iter().take(room));
        ids
    }

    pub(in crate::workbench) fn recommended_because(&self, id: &str) -> Option<String> {
        if self.is_recommended(id) {
            return Some("Recommended by this workspace.".to_owned());
        }
        let mut all = self.suited_extensions().into_iter();
        let item = all.find(|item| item.id == id)?;
        Some(format!("Recommended because of {}.", item.file))
    }

    /// Whether the view lists recommendations before anyone asks for them.
    pub(in crate::workbench) fn lists_recommendations(&self) -> bool {
        let quiet = "extensions.showRecommendationsOnlyOnDemand";
        self.settings.get(quiet, "") != true
    }

    /// The question about recommended extensions, while nobody answered it.
    pub(in crate::workbench) fn recommendation_notice(&self) -> Option<String> {
        if self.gallery.recommend.offer != Offer::Open
            || !self.is_trusted()
            || !self.lists_recommendations()
            || self.settings.get("extensions.ignoreRecommendations", "") == true
            || self.zen_option("silentNotifications")
        {
            return None;
        }
        let ids = self.recommended_extensions("");
        (!ids.is_empty()).then(|| question(&ids))
    }

    /// The user doesn't want to answer.
    pub(in crate::workbench) fn close_recommendations(&mut self, cx: &mut Context<Self>) {
        self.gallery.recommend.offer = Offer::Closed;
        cx.notify();
    }

    pub(in crate::workbench) fn answer_recommendations(
        &mut self,
        answer: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_recommendations(cx);
        match answer {
            "install" => self.install_recommended(w, cx),
            "show" => self.gallery_command(commands::RECOMMENDED, w, cx),
            "never" => {
                let saved = marker(&self.workspace.project).and_then(|path| {
                    std::fs::create_dir_all(path.parent().context("Missing profile")?)?;
                    Ok(std::fs::write(path, "")?)
                });
                if let Err(error) = saved {
                    let text = format!("Code GPUI will ask again next time. {error:#}");
                    self.message("warn", text, cx);
                }
            }
            _ => {}
        }
    }

    /// Whether the palette offers one of these commands now.
    pub(in crate::workbench) fn recommend_available(&self, id: &str) -> bool {
        let project = &self.workspace.project;
        let page = matches!(self.tabs.get(self.active), Some(Tab::Extension(_)));
        match id {
            ADD | UNWANTED => page && project.file.is_some(),
            ADD_FOLDER | UNWANTED_FOLDER => {
                page && project.file.is_none() && !project.folders.is_empty()
            }
            CONFIGURE => project.file.is_some(),
            CONFIGURE_FOLDER => !project.folders.is_empty(),
            INSTALL => !self.recommended_extensions("").is_empty(),
            _ => true,
        }
    }

    pub(in crate::workbench) fn recommend_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == INSTALL {
            return self.install_recommended(w, cx);
        }
        let project = &self.workspace.project;
        if project.is_empty() {
            return self.message("info", "Open a folder first.", cx);
        }
        let folder = match id {
            CONFIGURE => (project.folders.len() == 1).then_some(0),
            CONFIGURE_FOLDER if project.folders.len() > 1 => {
                let folders = project.folders.iter().enumerate();
                let items = folders.map(|(index, folder)| (Some(index), folder.name.clone()));
                let items = items.collect();
                return self.ask_where_to_add(items, Change::Edit, w, cx);
            }
            CONFIGURE_FOLDER => Some(0),
            _ => {
                let Some(Tab::Extension(page)) = self.tabs.get(self.active) else {
                    return self.message("info", "Open the page of an extension first.", cx);
                };
                let extension = page.listing.id.to_ascii_lowercase();
                let list = match id {
                    ADD | ADD_FOLDER => List::Wanted,
                    _ => List::Unwanted,
                };
                return self.toggle_recommendation(&extension, list, Some(true), w, cx);
            }
        };
        let folder = folder.filter(|_| project.file.is_none() || id == CONFIGURE_FOLDER);
        self.apply_places(vec![folder], Change::Edit, w, cx);
    }

    /// Add an ID to a list, or take it out where it is. `only` leaves it alone
    /// if that is not the direction.
    fn toggle_recommendation(
        &mut self,
        id: &str,
        list: List,
        only: Option<bool>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.project.is_empty() {
            return self.message("info", "Open a folder first.", cx);
        }
        let id = id.to_owned();
        let files = recommendations::there(&self.workspace.project);
        self.with_newest(&files, w, cx, move |app, w, cx| {
            app.turn_recommendation(&id, list, only, w, cx);
        });
    }

    fn turn_recommendation(
        &mut self,
        id: &str,
        list: List,
        only: Option<bool>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut places = recommendations::places(&self.workspace.project, list);
        let add = !places.iter().any(|place| place.holds(id));
        if only.is_some_and(|only| only != add) {
            let state = match (list, add) {
                (List::Wanted, false) => "already recommended",
                (List::Wanted, true) => "not recommended",
                (List::Unwanted, _) => "already ignored",
            };
            return self.message("info", format!("{id} is {state} here."), cx);
        }
        places.retain(|place| add || place.holds(id));
        let change = Change::Set {
            id: id.to_owned(),
            list,
            add,
        };
        let items: Vec<_> = places.into_iter().map(|p| (p.folder, p.name)).collect();
        match &items[..] {
            [(folder, _)] => self.apply_places(vec![*folder], change, w, cx),
            _ => self.ask_where_to_add(items, change, w, cx),
        }
    }

    fn ask_where_to_add(
        &mut self,
        items: Vec<(Option<usize>, String)>,
        change: Change,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let places = Places {
            items,
            checked: matches!(change, Change::Set { .. }).then(BTreeSet::new),
            change,
            revision: self.folder_changes.revision,
        };
        self.pick(Picker::Places(Box::new(places)), w, cx);
    }

    pub(in crate::workbench) fn choose_places(
        &mut self,
        places: Places,
        item: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if places.revision != self.folder_changes.revision {
            return self.message("info", "Workspace changed. Try again.", cx);
        }
        let chosen: Vec<_> = match &places.checked {
            Some(checked) => checked.iter().copied().collect(),
            None => item.into_iter().collect(),
        };
        let folders = chosen.iter().filter_map(|i| places.items.get(*i));
        let folders = folders.map(|(folder, _)| *folder).collect();
        self.apply_places(folders, places.change, w, cx);
    }

    fn apply_places(
        &mut self,
        folders: Vec<Option<usize>>,
        change: Change,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust_in_folder(cx) {
            return;
        }
        let files = recommendations::there(&self.workspace.project);
        self.with_newest(&files, w, cx, move |app, w, cx| {
            app.change_recommendations(folders, change, w, cx);
        });
    }

    fn change_recommendations(
        &mut self,
        folders: Vec<Option<usize>>,
        change: Change,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for folder in folders {
            if let Err(error) = self.change_place(folder, &change, w, cx) {
                let text = format!("Cannot change the recommendations. {error:#}");
                return self.message("error", text, cx);
            }
        }
        self.refresh_recommendations(cx);
    }

    fn change_place(
        &mut self,
        folder: Option<usize>,
        change: &Change,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let project = &self.workspace.project;
        ensure!(
            folder.is_some() || project.file.is_some(),
            "Save the workspace to a file first"
        );
        let target = Target::named(project, folder, FILE);
        let source = Source::open(target, self, cx)?;
        let workspace = folder.is_none();
        match change {
            Change::Set { id, list, add } => {
                let raw = source.original().unwrap_or_default();
                let text = edit::change(raw, workspace, *list, id, *add)?;
                source.save(text, self, w, cx)
            }
            Change::Edit => {
                let raw = source.original().unwrap_or(edit::TEMPLATE);
                // Open a file that nobody can parse, so that it can be mended.
                let text = match workspace {
                    true => edit::with_list(raw, true)?,
                    false => raw.to_owned(),
                };
                let position = edit::position(&text, workspace).ok();
                source.reveal(Some(text), position, self, w, cx)
            }
        }
    }

    fn ignore_recommendation(&mut self, id: &str, ignored: bool, cx: &mut Context<Self>) {
        match settings::profile().and_then(|dir| ignored::change(&dir, id, ignored)) {
            Ok(ids) => {
                self.gallery.recommend.ignored = ids;
                cx.notify();
            }
            Err(error) => {
                let text = format!("Cannot save the ignored recommendations. {error:#}");
                self.message("error", text, cx);
            }
        }
    }

    /// Commands about one extension. False if the command does nothing here.
    pub(super) fn recommend_request(
        &mut self,
        command: &str,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let id = id.to_ascii_lowercase();
        match command {
            LIST => self.toggle_recommendation(&id, List::Wanted, Some(true), w, cx),
            UNLIST => self.toggle_recommendation(&id, List::Wanted, Some(false), w, cx),
            IGNORE | UNDO_IGNORE => self.ignore_recommendation(&id, command == IGNORE, cx),
            _ => return false,
        }
        true
    }

    /// Rows of the context menu of an extension.
    /// What the menu of an extension asks before it offers the commands.
    pub(super) fn recommend_facts(&self, id: &str) -> [Fact; 3] {
        let id = id.to_ascii_lowercase();
        let ignored = self.ignores(&id);
        let listed = self.listed_here(&id) && !ignored;
        let recommended = listed || self.recommended_because(&id).is_some();
        [
            ("isExtensionRecommended", flag(recommended)),
            ("isExtensionWorkspaceRecommended", flag(listed)),
            ("isUserIgnoredRecommendation", flag(ignored)),
        ]
    }

    fn install_recommended(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ids = self.recommended_extensions("");
        if ids.is_empty() {
            let text = "All extensions that this workspace recommends are here already.";
            return self.message("info", text, cx);
        }
        let all = ids.len();
        let ids: Vec<_> = ids.into_iter().take(MOST).map(str::to_owned).collect();
        self.install_ids(ids, all, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notice_names_one_extension_and_counts_several() {
        assert!(question(&["a.b"]).contains("the recommended extension a.b for"));
        assert!(question(&["a.b", "c.d"]).contains("the 2 recommended extensions for"));
    }

    #[test]
    fn a_question_about_places_names_the_direction() {
        let places = |change| Places {
            items: vec![(Some(0), "app".into()), (None, "Workspace".into())],
            checked: None,
            change,
            revision: 0,
        };
        let set = |add| Change::Set {
            id: "a.b".into(),
            list: List::Wanted,
            add,
        };
        assert!(places(set(true)).prompt().starts_with("Add"));
        assert!(places(set(false)).prompt().starts_with("Remove"));
        let rows = places(Change::Edit);
        let rows: Vec<_> = rows.choices().collect();
        assert_eq!(rows, [("app", "Workspace Folder"), ("Workspace", "")]);
    }
}
