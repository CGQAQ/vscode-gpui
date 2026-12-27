//! Where repositories come from: made in a folder, or cloned.
use super::*;
use crate::{
    remote,
    workbench::{
        file_dialogs::{Ask, Kind},
        windows::Place,
    },
};
use flow::{Flow, Step, Stop};
use repository::{create::Copying, remotes::without_password, tool::Tool};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// The button of a folder without a repository. There is nothing to choose.
pub(in crate::workbench) const INIT_HERE: &str = "git.init?%5Btrue%5D";

/// Extensions count their own from one.
const FIRST: u64 = 1 << 48;

/// Clones that Git works on, and what stops them.
#[derive(Default)]
pub(super) struct Clones {
    last: u64,
    running: BTreeMap<u64, Arc<AtomicBool>>,
}

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, "git.init" | "git.clone" | "git.cloneRecursive")
}

/// An address the way somebody copies it, maybe with the whole command.
fn address(typed: &str) -> &str {
    let typed = typed.trim();
    let rest = typed.strip_prefix("git").and_then(|rest| {
        let command = rest.trim_start().strip_prefix("clone")?;
        let gaps =
            rest.starts_with(char::is_whitespace) && command.starts_with(char::is_whitespace);
        gaps.then(|| command.trim_start())
    });
    rest.unwrap_or(typed)
}

/// A folder of the settings, where `~` is the home of the user.
fn at_home(root: &Path, path: &str, home: Option<PathBuf>) -> PathBuf {
    match path.strip_prefix('~').zip(home) {
        Some((rest, home)) => home.join(rest.trim_start_matches(['/', '\\'])),
        None => ground::named(root, path),
    }
}

/// Where a new repository goes without a question, if the setting says so.
fn place_after_clone(setting: &Value, has_folders: bool) -> Option<Place> {
    match setting.as_str()? {
        "always" => Some(Place::Same),
        "alwaysNewWindow" => Some(Place::New),
        "whenNoFolderOpen" if !has_folders => Some(Place::Same),
        _ => None,
    }
}

impl Flow {
    pub(super) async fn pick_folder(&mut self, label: &str) -> Step<PathBuf> {
        let there = self.app(|app, w, cx| {
            app.authority()?;
            let ask = Ask::new(Kind::Folder, app.folder_folder()).title(label);
            Some(app.ask_path(ask.there(), w, cx))
        })?;
        if let Some(there) = there {
            return match there.await {
                Some(path) if remote::is(&path) => Ok(path),
                Some(_) => Stop::info("Choose a folder of the other computer. Git runs there."),
                None => Err(Stop::Quiet),
            };
        }
        let label = SharedString::from(label.to_owned());
        let picked = self.app(|_, _, cx| {
            cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(label),
            })
        })?;
        match picked.await {
            Ok(Ok(Some(mut paths))) if !paths.is_empty() => Ok(paths.swap_remove(0)),
            _ => Err(Stop::Quiet),
        }
    }

    /// Choose one of these folders, or another one in a dialog.
    async fn pick_known_folder(
        &mut self,
        placeholder: &str,
        label: &str,
        known: &[(String, PathBuf)],
    ) -> Step<PathBuf> {
        let rows = known.iter().enumerate();
        let mut rows: Vec<_> = rows
            .map(|(handle, (name, path))| host::PickItem {
                handle,
                label: name.clone(),
                description: Some(remote::label(path)),
                ..Default::default()
            })
            .collect();
        rows.push(host::PickItem {
            handle: known.len(),
            label: "Choose Folder...".into(),
            always_show: true,
            ..Default::default()
        });
        let (row, _) = self.choose(placeholder, rows).await?;
        match known.get(row) {
            Some((_, path)) => Ok(path.clone()),
            None => self.pick_folder(label).await,
        }
    }

    fn folders(&mut self) -> Step<Vec<(String, PathBuf)>> {
        self.app(|app, _, _| {
            let folders = app.workspace.project.on_disks();
            folders
                .map(|(_, folder)| (folder.name.clone(), folder.path.clone()))
                .collect()
        })
    }

    async fn init(&mut self, only_choice: bool) -> Step {
        const LABEL: &str = "Initialize Repository";
        let known = self.folders()?;
        let folder = match known.as_slice() {
            [(_, path)] if only_choice => path.clone(),
            [] => self.pick_folder(LABEL).await?,
            _ => {
                let placeholder = "Pick workspace folder to initialize git repo in";
                self.pick_known_folder(placeholder, LABEL, &known).await?
            }
        };
        let is_open = known.iter().any(|(_, path)| *path == folder);
        let home = ground::home(&self.root);
        if !is_open && home.is_some_and(|home| home.starts_with(&folder)) {
            let text = format!(
                "This will create a Git repository in \"{}\". Are you sure you want to continue?",
                remote::label(&folder)
            );
            self.ask(&text, &[LABEL]).await?;
        }
        let branch = self.app(|app, _, _| {
            let name = app.git_setting("defaultBranchName").as_str();
            branch_names::sanitize(name.unwrap_or("main"), &app.branch_rules().space)
        })?;
        let new = folder.clone();
        let done = self
            .background(async move { Tool::init(&new, &branch) })
            .await;
        done.map_err(Stop::Failed)?;
        if is_open {
            return self.app(|app, _, cx| app.look_again(cx));
        }
        self.offer_to_open(folder, "initialized repository").await
    }

    /// Ask where to show a repository that is not open yet.
    async fn offer_to_open(&mut self, folder: PathBuf, what: &str) -> Step {
        let mut buttons = vec!["Open", "Open in New Window"];
        let text = if self.folders()?.is_empty() {
            format!("Would you like to open the {what}?")
        } else {
            buttons.push("Add to Workspace");
            format!("Would you like to open the {what}, or add it to the current workspace?")
        };
        let place = match self.ask(&text, &buttons).await? {
            0 => Place::Same,
            1 => Place::New,
            _ => return self.app(|app, w, cx| app.change_folders(None, vec![folder], w, cx)),
        };
        self.open_folder(folder, place)
    }

    pub(super) fn open_folder(&mut self, folder: PathBuf, place: Place) -> Step {
        self.app(|app, w, cx| {
            let project = workspace::Project::open(vec![folder]);
            app.open_project(project, place, w, cx);
        })
    }

    async fn clone_repository(
        &mut self,
        url: Option<String>,
        parent: Option<PathBuf>,
        recursive: bool,
    ) -> Step {
        let url = match url {
            Some(url) => Some(url),
            None => self.source_from_extensions().await?,
        };
        let url = match url {
            Some(url) => url,
            None => {
                let prompt = "Clone from URL";
                self.input(prompt, "Provide repository URL".into()).await?
            }
        };
        let url = address(&url).to_owned();
        if url.is_empty() {
            return Ok(());
        }
        let parent = match parent {
            Some(parent) => parent,
            None => {
                let label = "Select as Repository Destination";
                let root = self.root.clone();
                let usual = self.app(|app, _, _| {
                    if app.authority().is_some() {
                        // The setting of this window is about this computer.
                        return ground::clones(&root);
                    }
                    let path = app.git_setting("defaultCloneDirectory").as_str();
                    path.filter(|path| !path.is_empty()).map(str::to_owned)
                })?;
                match usual.map(|path| at_home(&root, &path, ground::home(&root))) {
                    // The dialog of the system starts where it likes.
                    Some(path) => {
                        let known = [("Default Clone Directory".to_owned(), path)];
                        self.pick_known_folder(label, label, &known).await?
                    }
                    None => self.pick_folder(label).await?,
                }
            }
        };
        let title = format!("Cloning git repository \"{}\"...", without_password(&url));
        let (id, stop) = self.app(|app, _, cx| app.begin_stoppable(title, cx))?;
        let (sender, percents) = async_channel::unbounded();
        let mut copying = Copying::new(&url, &parent, recursive);
        copying.env = self.app(|app, w, cx| app.git_env(w, cx))?;
        let copy = {
            let stop = stop.clone();
            let work = async move {
                copying.run(&stop, |percent| {
                    let _ = sender.send_blocking(percent);
                })
            };
            self.background(work)
        };
        while let Ok(percent) = percents.recv().await {
            let shown = self.app(|app, _, cx| {
                app.set_percent(id, f64::from(percent), cx);
            });
            if shown.is_err() {
                // Nobody waits for it any more.
                stop.store(true, Ordering::Relaxed);
            }
        }
        let done = copy.await;
        self.app(|app, _, cx| app.end_stoppable(id, cx))?;
        let Some(folder) = done.map_err(Stop::Failed)? else {
            return Ok(());
        };
        let place = self.app(|app, _, _| {
            let has_folders = !app.workspace.project.is_empty();
            place_after_clone(app.git_setting("openAfterClone"), has_folders)
        })?;
        match place {
            Some(place) => self.open_folder(folder, place),
            None => self.offer_to_open(folder, "repository").await,
        }
    }
}

impl Workbench {
    /// Extensions can name a folder or an address.
    pub(in crate::workbench) fn start_git(
        &mut self,
        id: &str,
        arg: &Value,
        text: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.git_enabled(self.git_root()) {
            return false;
        }
        if id == "git.init" {
            let only_choice = arg == true;
            self.free_flow(w, cx, async move |flow| flow.init(only_choice).await);
            return true;
        }
        let url = arg.as_str().map(str::to_owned);
        let parent = text.map(|text| ground::named(self.git_root(), &text));
        let recursive = id == "git.cloneRecursive";
        self.free_flow(w, cx, async move |flow| {
            flow.clone_repository(url, parent, recursive).await
        });
        true
    }

    pub(in crate::workbench) fn init_here(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        id == INIT_HERE && self.start_git("git.init", &json!(true), None, w, cx)
    }

    /// Something in the status bar with a button to stop it.
    pub(super) fn begin_stoppable(
        &mut self,
        title: String,
        cx: &mut Context<Self>,
    ) -> (u64, Arc<AtomicBool>) {
        let clones = &mut self.git_folders.clones;
        clones.last += 1;
        let id = FIRST + clones.last;
        let stop = Arc::new(AtomicBool::new(false));
        clones.running.insert(id, stop.clone());
        let progress = host::Progress {
            id,
            title,
            message: String::new(),
            cancellable: true,
            percent: None,
            done: false,
            place: host::ProgressPlace::Notification,
            view: None,
            late: false,
            skips: false,
            source: None,
        };
        self.show_progress(progress, cx);
        (id, stop)
    }

    pub(super) fn end_stoppable(&mut self, id: u64, cx: &mut Context<Self>) {
        self.git_folders.clones.running.remove(&id);
        self.progress.remove(&id);
        self.end_progress(id, cx);
        cx.notify();
    }

    /// The operations of extensions end with their host. Tells what goes on.
    pub(in crate::workbench) fn forget_host_progress(&mut self) -> Vec<u64> {
        let running = &self.git_folders.clones.running;
        self.progress.retain(|id, _| running.contains_key(id));
        running.keys().copied().collect()
    }

    /// The button beside something that takes a while.
    pub(in crate::workbench) fn cancel_progress(&self, id: u64) {
        match self.git_folders.clones.running.get(&id) {
            Some(stop) => stop.store(true, Ordering::Relaxed),
            None => self.send(json!({"type":"cancelProgress","id":id})),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_can_come_with_the_command() {
        let url = "https://example.invalid/a.git";
        for typed in [
            "https://example.invalid/a.git",
            "  https://example.invalid/a.git\n",
            "git clone https://example.invalid/a.git",
            " git  clone   https://example.invalid/a.git ",
        ] {
            assert_eq!(address(typed), url);
        }
        assert_eq!(
            address("git@example.invalid:a.git"),
            "git@example.invalid:a.git"
        );
        assert_eq!(address("gitclone x"), "gitclone x");
        assert_eq!(address("git clones"), "git clones");
    }

    #[test]
    fn a_folder_can_start_at_home() {
        let home = || Some(PathBuf::from("/home/me"));
        let at_home = |path| at_home(Path::new("/work"), path, home());
        assert_eq!(at_home("~/src"), Path::new("/home/me/src"));
        assert_eq!(at_home("~"), Path::new("/home/me"));
        assert_eq!(at_home("/a/~b"), Path::new("/a/~b"));
    }

    #[test]
    fn the_setting_opens_a_clone_or_leaves_it_to_a_question() {
        let place = |setting: &str, folders| place_after_clone(&json!(setting), folders);
        assert_eq!(place("always", true), Some(Place::Same));
        assert_eq!(place("alwaysNewWindow", true), Some(Place::New));
        assert_eq!(place("whenNoFolderOpen", true), None);
        assert_eq!(place("whenNoFolderOpen", false), Some(Place::Same));
        assert_eq!(place("prompt", false), None);
        assert_eq!(place_after_clone(&Value::Null, false), None);
    }
}
