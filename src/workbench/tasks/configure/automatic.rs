//! A folder-open declaration offers one review. It never authorizes execution.
//! Discover from trusted local JSONC without activating any extension. Only
//! a specific native selection may enter the host's normal review workflow.
use super::*;
use crate::workbench::distant::Reach;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, io, time::Duration};

pub(in crate::workbench) const MANAGE: &str = "workbench.action.tasks.manageAutomaticRunning";
const SETTING: &str = "task.allowAutomaticTasks";
const MAX_OFFERS: usize = 256;
const AGAIN: Duration = Duration::from_secs(1);
type Identity = (PathBuf, usize, String);

#[derive(Clone)]
struct Offer {
    target: Target,
    digest: String,
    index: usize,
    label: String,
    kind: String,
}

impl Offer {
    fn identity(&self) -> Identity {
        (self.target.path.clone(), self.index, self.label.clone())
    }

    fn verify(&self, app: &Workbench, cx: &App) -> Result<()> {
        ensure!(
            !app.folder_changes.pending && enabled(&app.settings, &self.target),
            "Folder-open tasks are unavailable."
        );
        let target = &self.target;
        let project = &app.workspace.project;
        ensure!(
            match target.folder {
                Some(index) => project
                    .folders
                    .get(index)
                    .is_some_and(|f| f.path.join(".vscode/tasks.json") == target.path),
                None => project.file.as_ref() == Some(&target.path),
            },
            "The workspace changed."
        );
        // The extension host looks at a file over there before it asks, and
        // again before the task starts.
        if target.is_away() {
            return Ok(());
        }
        let source = Source::open(target.clone(), app, cx)?;
        ensure!(
            source.existing() && digest(source.text()) == self.digest,
            "The task configuration changed."
        );
        source.verify(app, cx)
    }
}

fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn enabled(settings: &settings::Settings, target: &Target) -> bool {
    let path = target.folder.map(|_| target.path.as_path());
    settings.user[SETTING] != "off" && settings.at(path, SETTING, "") != "off"
}

/// Whether a file could have a task for new worktrees. The host knows for sure.
fn is_for_worktrees(text: Vec<u8>) -> bool {
    let name = b"worktreeCreated";
    let mut parts = text.windows(name.len());
    parts.any(|part| part.eq_ignore_ascii_case(name))
}

/// Whether the connection to the other computer has ended meanwhile.
fn is_cut(error: &anyhow::Error) -> bool {
    let error = error.downcast_ref::<io::Error>();
    error.is_some_and(|error| error.kind() == io::ErrorKind::NotConnected)
}

fn scan(target: Target) -> Result<Vec<Offer>> {
    let source = Source::load(target)?;
    if !source.existing() {
        return Ok(Vec::new());
    }
    let file = source.file()?;
    let hash = digest(source.text());
    Ok(file
        .entries
        .into_iter()
        .enumerate()
        .filter(|(_, entry)| {
            entry.folder_open && safe_label(&entry.label) && safe_label(&entry.kind)
        })
        .take(MAX_OFFERS)
        .map(|(index, entry)| Offer {
            target: source.target.clone(),
            digest: hash.clone(),
            index,
            label: entry.label,
            kind: entry.kind,
        })
        .collect())
}

#[derive(Default)]
pub(in crate::workbench::tasks) struct FolderTasks {
    // A refresh is needed when the roots, trust, or suppression policy change.
    // Host restarts and unrelated settings changes never re-offer tasks.
    scope: Option<(u64, Vec<PathBuf>)>,
    generation: u64,
    next: u64,
    pending: BTreeMap<u64, Offer>,
    active: BTreeMap<u64, Offer>,
    handled: BTreeSet<Identity>,
}

impl FolderTasks {
    fn allocate(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
    fn reset(&mut self) {
        self.generation += 1;
        self.pending.clear();
        self.active.clear();
    }
    fn publish(&mut self, generation: u64, offers: Vec<Offer>) -> bool {
        if generation != self.generation {
            return false;
        }
        for offer in offers {
            if self.handled.contains(&offer.identity()) {
                continue;
            }
            let id = self.allocate();
            self.pending.insert(id, offer);
        }
        !self.pending.is_empty()
    }
    fn take(&mut self, key: u64) -> Option<Offer> {
        let offer = self.pending.remove(&key)?;
        self.handled.insert(offer.identity());
        Some(offer)
    }
    pub(in crate::workbench::tasks) fn count(&self) -> usize {
        self.pending.len()
    }
    pub(in crate::workbench::tasks) fn finish(&mut self, token: u64) {
        self.active.remove(&token);
    }
    pub(in crate::workbench::tasks) fn disconnect(&mut self) {
        self.active.clear();
    }
}

enum Action {
    Close,
    Review(u64),
    Skip(u64),
    SkipAll,
    Disable,
    Enable,
}

pub(in crate::workbench) struct FolderMenu {
    generation: u64,
    items: Vec<(String, String, Action)>,
}

impl FolderMenu {
    pub(in crate::workbench) fn choices(&self) -> impl Iterator<Item = (&str, &str)> {
        self.items
            .iter()
            .map(|(name, detail, _)| (name.as_str(), detail.as_str()))
    }
    pub(in crate::workbench) fn submit(
        self,
        app: &mut Workbench,
        item: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let Some((_, _, action)) = item.and_then(|i| self.items.into_iter().nth(i)) else {
            return;
        };
        if !app.require_trust_in_folder(cx) || self.generation != app.tasks.folder.generation {
            return;
        }
        match action {
            Action::Close => return,
            Action::Enable | Action::Disable => {
                let mode = if matches!(action, Action::Enable) {
                    "on"
                } else {
                    "off"
                };
                app.set_preference(false, SETTING, json!(mode), cx);
            }
            Action::SkipAll => {
                let folder = &mut app.tasks.folder;
                for (_, offer) in std::mem::take(&mut folder.pending) {
                    folder.handled.insert(offer.identity());
                }
            }
            Action::Skip(id) => {
                app.tasks.folder.take(id);
            }
            Action::Review(id) => {
                let Some(offer) = app.tasks.folder.pending.get(&id) else {
                    return;
                };
                if let Err(error) = offer.verify(app, cx) {
                    app.tasks.folder.take(id);
                    app.message("warn", format!("Folder-open task skipped. {error:#}"), cx);
                    return;
                }
                if app.host.is_none() && !app.start_host(w, cx) {
                    return;
                }
                let Some(offer) = app.tasks.folder.take(id) else {
                    return;
                };
                let token = app.tasks.folder.allocate();
                let message = json!({"type":"task","op":"folderOpen","token":token,"folder":offer.target.folder,
                    "index":offer.index,"label":offer.label,"digest":offer.digest,"configPath":offer.target.path});
                app.tasks.folder.active.insert(token, offer);
                app.send(message);
            }
        }
        cx.notify();
    }
}

impl Workbench {
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn pending_folder_tasks(&self) -> usize {
        self.tasks.folder.count()
    }
    pub(in crate::workbench) fn manage_folder_tasks(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust_in_folder(cx) {
            return;
        }
        let folder = &self.tasks.folder;
        let mut items = vec![];
        for (&key, offer) in &folder.pending {
            let scope = offer
                .target
                .folder
                .and_then(|index| self.workspace.project.folders.get(index))
                .map(|f| f.name.as_str())
                .unwrap_or("Workspace");
            let detail = format!(
                "{} · {} · {}",
                scope,
                offer.kind,
                workspace::full_label(&offer.target.path)
            );
            items.push((
                format!("Review {}", offer.label),
                detail.clone(),
                Action::Review(key),
            ));
            items.push((format!("Skip {}", offer.label), detail, Action::Skip(key)));
        }
        if items.is_empty() {
            items.push((
                "No Pending Folder-Open Tasks".into(),
                "Close".into(),
                Action::Close,
            ));
        }
        if folder.count() > 1 {
            items.push((
                "Skip All Pending Tasks".into(),
                "This window".into(),
                Action::SkipAll,
            ));
        }
        if self.settings.user[SETTING] == "off" {
            items.push((
                "Enable Folder-Open Task Prompts".into(),
                "User settings · Each task still requires approval".into(),
                Action::Enable,
            ));
        } else {
            items.push((
                "Disable Folder-Open Task Prompts".into(),
                "User settings · Suppress prompts in all workspaces".into(),
                Action::Disable,
            ));
        }
        self.pick(
            Picker::FolderTasks(FolderMenu {
                generation: folder.generation,
                items,
            }),
            w,
            cx,
        );
    }

    pub(in crate::workbench::tasks) fn check_folder_task(
        &mut self,
        token: Option<u64>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(token) = token else { return true };
        let Some(offer) = self.tasks.folder.active.get(&token) else {
            return false;
        };
        if let Err(error) = offer.verify(self, cx) {
            self.message("warn", format!("Folder-open task skipped. {error:#}"), cx);
            return false;
        }
        true
    }

    /// Offer the tasks that are meant for a new worktree. As others that
    /// start by themselves, each asks before it runs.
    pub(in crate::workbench) fn offer_worktree_tasks(
        &mut self,
        tree: PathBuf,
        cx: &mut Context<Self>,
    ) {
        if !self.is_trusted() || self.settings.user[SETTING] == "off" {
            return;
        }
        let project = &self.workspace.project;
        let folders = project.on_disks().map(|(index, _)| Some(index));
        let mut targets: Vec<_> = folders.map(|ix| Target::new(project, ix)).collect();
        targets.extend(project.file.is_some().then(|| Target::new(project, None)));
        targets.retain(|target| enabled(&self.settings, target));
        let mut files: Vec<_> = targets.into_iter().map(|target| target.path).collect();
        files.extend(settings::profile().map(|own| own.join("tasks.json")));
        // Only the host over there reads the files of that computer.
        let is_far = self.is_off_disk();
        let look = cx.background_spawn(async move {
            is_far
                || files
                    .iter()
                    .any(|path| fs::read(path).is_ok_and(is_for_worktrees))
        });
        cx.spawn(async move |this, cx| {
            if !look.await {
                return;
            }
            let _ = this.update_here(cx, |app, w, cx| {
                if app.is_trusted() && (app.host.is_some() || app.start_host(w, cx)) {
                    let path = crate::remote::label(&tree);
                    app.send(json!({"type":"task","op":"worktreeCreated","path":path}));
                }
            });
        })
        .detach();
    }

    pub(in crate::workbench) fn refresh_folder_tasks(&mut self, cx: &mut Context<Self>) {
        let runs = self.is_trusted();
        let waits = self.is_off_disk() && self.reach_of(&self.workspace.root) != Reach::Here;
        let folder = &mut self.tasks.folder;
        if !runs {
            folder.reset();
            folder.scope = None;
            folder.handled.clear();
            return;
        }
        let project = &self.workspace.project;
        let mut targets = project
            .with_tasks()
            .map(|(i, _)| Target::new(project, Some(i)))
            .collect::<Vec<_>>();
        if project.file.is_some() {
            targets.push(Target::new(project, None));
        }
        folder
            .handled
            .retain(|(path, _, _)| targets.iter().any(|target| &target.path == path));
        targets.retain(|target| enabled(&self.settings, target));
        let scope = (
            self.folder_changes.revision,
            targets.iter().map(|t| t.path.clone()).collect(),
        );
        if waits || folder.scope.as_ref() == Some(&scope) {
            return;
        }
        folder.scope = Some(scope);
        folder.reset();
        if targets.is_empty() {
            return;
        }
        let generation = folder.generation;
        cx.spawn(async move |this, cx| {
            let offers = loop {
                let all = targets.clone();
                let offers = cx.background_spawn(async move {
                    let mut offers = vec![];
                    for target in all {
                        match scan(target) {
                            Ok(found) => offers.extend(found),
                            Err(error) if is_cut(&error) => return None,
                            Err(_) => {}
                        }
                    }
                    offers.truncate(MAX_OFFERS);
                    Some(offers)
                });
                if let Some(offers) = offers.await {
                    break offers;
                }
                // The connection to the other computer comes back, or the
                // extension with the files.
                cx.background_executor().timer(AGAIN).await;
                let waits = |app: &Self, _: &App| app.tasks.folder.generation == generation;
                if !this.read_with(cx, waits).unwrap_or_default() {
                    return;
                }
            };
            let _ = this.update(cx, |app, cx| {
                if app.is_trusted() && app.tasks.folder.publish(generation, offers) {
                    // Never replace an active terminal or steal focus on launch.
                    if !app.bottom_visible {
                        app.raise_tab(Bottom::Tasks);
                    } else if !app.tab_open(Bottom::Tasks) {
                        app.message(
                            "info",
                            "Folder-open tasks are available in Tasks: Manage Automatic Tasks.",
                            cx,
                        );
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn target() -> (tempfile::TempDir, Target) {
        let tmp = tempfile::tempdir().unwrap();
        let root = workspace::canonicalize(tmp.path()).unwrap();
        fs::create_dir(root.join(".vscode")).unwrap();
        (tmp, Target::new(&workspace::Project::single(root), Some(0)))
    }

    #[test]
    fn only_a_task_itself_says_that_it_starts_with_the_folder() {
        let (_tmp, target) = target();
        let platform = if cfg!(target_os = "macos") {
            "osx"
        } else if cfg!(windows) {
            "windows"
        } else {
            "linux"
        };
        let contents = json!({"runOptions":{"runOn":"folderOpen"},"tasks":[
            {"type":"shell","label":"Start","command":"unused","runOptions":{"runOn":"folderopen"}},
            {"label":"Skip"},
            {"label":"On a system", platform:{"runOptions":{"runOn":"folderOpen"}}},
            {"label":"Provider","type":"custom","hide":true,"runOptions":{"runOn":"folderOpen"}},
        ]})
        .to_string();
        fs::write(&target.path, &contents).unwrap();
        let offers = scan(target).unwrap();
        assert_eq!(offers.len(), 2);
        assert_eq!(offers[0].label, "Start");
        assert_eq!(offers[1].index, 3);
        assert_eq!(offers[1].kind, "custom");
        assert_eq!(offers[1].digest, digest(&contents));
    }

    #[test]
    fn handled_tasks_are_not_replayed_by_background_scans_or_host_restarts() {
        let (_tmp, target) = target();
        fs::write(
            &target.path,
            r#"{"tasks":[{"label":"Start","runOptions":{"runOn":"folderOpen"}}]}"#,
        )
        .unwrap();
        let offers = scan(target).unwrap();
        let mut state = FolderTasks::default();
        assert!(state.publish(0, offers.clone()));
        let key = *state.pending.keys().next().unwrap();
        let chosen = state.take(key).unwrap();
        assert!(state.take(key).is_none());
        let token = state.allocate();
        state.active.insert(token, chosen);
        state.disconnect();
        assert!(state.active.is_empty());
        state.reset();
        assert!(!state.publish(state.generation, offers.clone()));
        state.handled.clear();
        assert!(!state.publish(0, offers.clone()));
        assert!(state.publish(state.generation, offers));
        assert!(state.take(key).is_none());
        assert_eq!(state.count(), 1);
    }

    #[test]
    fn user_suppression_wins_over_workspace_and_no_task_files_are_created() {
        let (_tmp, target) = target();
        let mut settings = settings::Settings {
            user: json!({(SETTING):"off"}),
            workspace: json!({(SETTING):"on"}),
            ..Default::default()
        };
        assert!(!enabled(&settings, &target));
        settings.user = json!({});
        assert!(enabled(&settings, &target));
        settings.workspace = json!({(SETTING):"off"});
        assert!(!enabled(&settings, &target));
        assert!(scan(target.clone()).unwrap().is_empty());
        assert!(!target.path.exists());
    }
}
