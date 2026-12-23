//! Select a workspace folder explicitly. Two folders under the same worktree
//! remain distinct scopes, so a selection never expands a status request.
use super::*;
use gpui_kit::component::input::TextareaState;

pub(in crate::workbench) struct GitFolders {
    pub selected: usize,
    // Keep separate input entities so undo and redo cannot leak between drafts.
    drafts: BTreeMap<PathBuf, CommitBox>,
    /// Closes when the command that an extension runs is done.
    pub(super) caller: Option<async_channel::Sender<()>>,
    pub(super) clones: start::Clones,
    /// The folder that Git was last asked about.
    pub(in crate::workbench) asked: Option<PathBuf>,
    /// Whether Git was on for this folder when somebody last looked.
    pub(super) enabled: bool,
}

impl Default for GitFolders {
    fn default() -> Self {
        Self {
            selected: 0,
            drafts: BTreeMap::new(),
            caller: None,
            clones: Default::default(),
            asked: None,
            enabled: true,
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn remap_git_folders(
        &mut self,
        project: &workspace::Project,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.git_task = None;
        self.git_diff = None;
        self.git = Default::default();
        self.git_folders.asked = None;
        self.repositories.forget();
        // Keep the unsaved result as a normal untitled draft if its root leaves.
        self.git_merges
            .retain(|_, editor| editor.in_project(project));
        let current = self.git_root().to_owned();
        if let Some(i) = project.folders.iter().position(|f| f.path == current) {
            self.git_folders.selected = i;
        } else {
            let next = self
                .git_folders
                .drafts
                .remove(&project.root())
                .unwrap_or_else(|| CommitBox::new(w, cx));
            let old = std::mem::replace(&mut self.git_commit, next);
            self.git_folders.drafts.insert(current, old);
            self.git_folders.selected = 0;
            self.changes.forget(None);
            self.fill_message(w, cx);
        }
    }

    /// The message fields of all folders.
    pub(super) fn git_commit_inputs(&self) -> impl Iterator<Item = Entity<TextareaState>> {
        let drafts = self.git_folders.drafts.values();
        std::iter::once(&self.git_commit)
            .chain(drafts)
            .map(|commit| commit.input.clone())
    }

    pub(in crate::workbench) fn git_root(&self) -> &Path {
        self.workspace
            .project
            .folders
            .get(self.git_folders.selected)
            .map_or(&self.workspace.root, |folder| &folder.path)
    }

    pub(in crate::workbench) fn git_folder_name(&self) -> &str {
        self.workspace
            .project
            .folders
            .get(self.git_folders.selected)
            .map_or("", |folder| &folder.name)
    }

    pub(super) fn git_is_busy(&self, cx: &gpui::App) -> bool {
        self.git_update.is_some()
            || self.git_commit.running
            || self.git_commit.input.read(cx).is_composing()
    }

    fn can_select_repository(&mut self, cx: &mut Context<Self>) -> bool {
        if self.workspace.project.folders.len() <= 1 || !self.require_trust(cx) {
            return false;
        }
        if self.git_is_busy(cx) {
            self.message(
                "info",
                "Finish the current Git operation before switching repositories.",
                cx,
            );
            return false;
        }
        true
    }

    pub(super) fn pick_repository(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_select_repository(cx) {
            return;
        }
        let candidates = Repository::candidates(&self.workspace.project);
        if candidates.is_empty() {
            return self.message(
                "info",
                "No Git repositories found in the workspace folders.",
                cx,
            );
        }
        self.pick(Picker::Repositories(candidates), w, cx);
    }

    pub(in crate::workbench) fn select_repository(
        &mut self,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_select_repository(cx) || index >= self.workspace.project.folders.len() {
            return;
        }
        if self.git_folders.selected != index {
            self.show_folder(index, w, cx);
        }
        self.show_side(Sidebar::Git, w, cx);
    }

    /// Leave the repository that is shown for another one.
    pub(super) fn show_folder(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.note_changes();
        self.git_task = None;
        self.git_diff = None;
        self.git = Repository::default();
        self.changes.forget(None);
        let next = self
            .git_folders
            .drafts
            .remove(&self.workspace.project.folders[index].path)
            .unwrap_or_else(|| CommitBox::new(w, cx));
        let previous = std::mem::replace(&mut self.git_commit, next);
        let root = self.git_root().to_owned();
        self.git_folders.drafts.insert(root, previous);
        self.git_folders.selected = index;
        self.fill_message(w, cx);
    }
}

#[cfg(feature = "smoke")]
pub(in crate::workbench) fn exercise_selection(w: &mut Window, cx: &mut gpui::App) {
    let sandbox = tempfile::tempdir().unwrap();
    let mut folders = Vec::new();
    for name in ["client", "docs", "server"] {
        let path = sandbox.path().join(name);
        std::fs::create_dir(&path).unwrap();
        if name != "docs" {
            Repository::init_fixture(&path);
            std::fs::write(path.join("change.txt"), name).unwrap();
        }
        folders.push(path);
    }
    let project = workspace::Project::open(folders).unwrap();
    let view = cx.new(|cx| {
        Workbench::new(
            Launch {
                project,
                files: vec![],
                extensions: vec![],
                disable_extensions: true,
            },
            w,
            cx,
        )
    });
    view.update(cx, |app, cx| {
        app.git = Repository::load(app.git_root());
        let stale = app.git.changes[0].clone();
        app.git_commit
            .input
            .update(cx, |input, cx| input.set_value("Client draft", w, cx));
        app.command(&Cmd("git.selectRepository"), w, cx);
        assert_eq!(app.choices.len(), 2);
        app.query
            .update(cx, |input, cx| input.set_value("server", w, cx));
        app.filter(cx);
        assert_eq!(app.choices[0].index, 2);
        app.choose(0, w, cx);
        assert_eq!(app.git_folder_name(), "server");
        assert!(app.git.changes.is_empty());
        assert!(app.git_commit.input.read(cx).value().is_empty());
        app.git = Repository::load(app.git_root());
        assert!(app.changes_below(groups::CHANGES, &stale.path).is_empty());
        app.git_commit
            .input
            .update(cx, |input, cx| input.set_value("Server draft", w, cx));
        app.git_commit.running = true;
        app.select_repository(0, w, cx);
        assert_eq!(app.git_folder_name(), "server");
        app.git_commit.running = false;
        app.select_repository(0, w, cx);
        assert_eq!(
            app.git_commit.input.read(cx).value().as_ref(),
            "Client draft"
        );
        app.select_repository(2, w, cx);
        assert_eq!(
            app.git_commit.input.read(cx).value().as_ref(),
            "Server draft"
        );
        app.git_task = None;
        app.finish_session(true).unwrap();
    });
    println!(
        "Verified multi-root repository selection, stale row rejection and isolated commit drafts."
    );
}
