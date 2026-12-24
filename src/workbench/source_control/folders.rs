//! The repository on screen, and a field for the message of each one.
use super::*;
use gpui_kit::component::input::TextareaState;
use std::collections::btree_map::Entry;

pub(in crate::workbench) struct GitFolders {
    /// The repository that has the field on screen.
    field_of: Option<PathBuf>,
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
            field_of: None,
            drafts: BTreeMap::new(),
            caller: None,
            clones: Default::default(),
            asked: None,
            enabled: true,
        }
    }
}

impl Workbench {
    /// The folders of the window are about to change.
    pub(in crate::workbench) fn remap_git_folders(&mut self, project: &workspace::Project) {
        self.git_task = None;
        self.git_diff = None;
        self.git_folders.asked = None;
        // Keep the unsaved result as a normal untitled draft if its root leaves.
        self.git_merges
            .retain(|_, editor| editor.in_project(project));
        let files: Vec<_> = self.tabs.iter().filter_map(Tab::path).collect();
        let stays = |root: &Path| {
            let holds = |path: &Path| path.starts_with(root);
            project.folder(root).is_some()
                || project.folders.iter().any(|folder| holds(&folder.path))
                || files.iter().any(|file| holds(file))
        };
        let gone = self.known_roots().into_iter().filter(|root| !stays(root));
        let gone: Vec<_> = gone.collect();
        self.leave_repositories(&gone);
        self.changes.forget(None);
        self.repositories.finding.hurry();
    }

    /// Give the repository on screen its own field for the message.
    pub(super) fn sync_message_field(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let root = self.git_root().to_owned();
        let Some(old) = self.git_folders.field_of.replace(root.clone()) else {
            return;
        };
        if old == root {
            return;
        }
        let next = self.git_folders.drafts.remove(&root);
        let next = next.unwrap_or_else(|| CommitBox::new(w, cx));
        let old_box = std::mem::replace(&mut self.git_commit, next);
        self.git_folders.drafts.insert(old, old_box);
        self.fill_message(w, cx);
    }

    /// Make a field for the message of a repository that is not on screen.
    pub(super) fn add_field(
        &mut self,
        root: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_new = !self.git_folders.drafts.contains_key(root);
        if is_new {
            let field = CommitBox::new(w, cx);
            self.git_folders.drafts.insert(root.to_owned(), field);
        }
        is_new
    }

    /// The repository of a field.
    pub(super) fn field_with(
        &self,
        is_it: impl Fn(&Entity<TextareaState>) -> bool,
    ) -> Option<&Path> {
        if is_it(&self.git_commit.input) {
            return Some(
                self.git_folders
                    .field_of
                    .as_deref()
                    .unwrap_or(self.git_root()),
            );
        }
        let mut drafts = self.git_folders.drafts.iter();
        let found = drafts.find(|(_, commit)| is_it(&commit.input));
        found.map(|(root, _)| root.as_path())
    }

    /// Lend the place on screen to another repository, or give it back.
    pub(super) fn trade_places(&mut self, id: usize) {
        let mut all = self.repositories.all.iter_mut();
        let Some(known) = all.find(|known| known.id == id) else {
            return;
        };
        std::mem::swap(&mut self.git, &mut known.git);
        if let Some(field) = self.git_folders.drafts.get_mut(&known.place.root) {
            std::mem::swap(&mut self.git_commit, field);
        }
    }

    /// What somebody has written for the next commit of a repository.
    pub(super) fn message_of(&self, root: &Path, cx: &gpui::App) -> String {
        let commit = match &self.git_folders.field_of {
            Some(shown) if shown != root => self.git_folders.drafts.get(root),
            _ => (self.git_root() == root).then_some(&self.git_commit),
        };
        commit.map_or_else(String::new, |commit| {
            commit.input.read(cx).value().to_string()
        })
    }

    /// An extension writes the message. Without a text the field starts again.
    pub(super) fn set_message(
        &mut self,
        root: &Path,
        text: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.known_roots().iter().any(|known| known == root) {
            return;
        }
        if self.git_root() == root {
            self.sync_message_field(w, cx);
            let text = text.unwrap_or_else(|| self.git.progress.template.clone());
            return self.fill_commit_message(text, w, cx);
        }
        let drafts = &mut self.git_folders.drafts;
        let commit = match drafts.entry(root.to_owned()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(CommitBox::new(w, cx)),
        };
        let text = text.unwrap_or_else(|| commit.template.clone());
        let before = commit.input.read(cx).value();
        let shown = text.clone();
        (commit.input).update(cx, |input, cx| input.set_value(shown, w, cx));
        self.message_replaced(("Git".into(), root.to_owned()), &before, &text);
        self.tell_message(root, &text);
    }

    /// The message fields of all repositories.
    pub(super) fn git_commit_inputs(&self) -> impl Iterator<Item = Entity<TextareaState>> {
        let drafts = self.git_folders.drafts.values();
        std::iter::once(&self.git_commit)
            .chain(drafts)
            .map(|commit| commit.input.clone())
    }

    /// The repository on screen. Without one it is the first folder.
    pub(in crate::workbench) fn git_root(&self) -> &Path {
        self.repositories.shown_root().unwrap_or_else(|| {
            let folder = self.workspace.project.folders.first();
            folder.map_or(&self.workspace.root, |folder| &folder.path)
        })
    }

    pub(in crate::workbench) fn git_folder_name(&self) -> String {
        match self.repositories.shown_root() {
            Some(root) => self.repository_name(root),
            None => String::new(),
        }
    }

    pub(in crate::workbench) fn git_is_busy(&self, cx: &gpui::App) -> bool {
        self.git_update.is_some()
            || self.git_commit.running
            || self.git_commit.input.read(cx).is_composing()
    }

    /// Whether what Git says now would only be half of it.
    pub(super) fn git_is_writing(&self) -> bool {
        (self.git_update.is_some() || self.git_commit.running) && !self.git_helpers.is_editing()
    }

    pub(super) fn can_select_repository(&mut self, cx: &mut Context<Self>) -> bool {
        if self.repositories.all.len() <= 1 || !self.require_trust(cx) {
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
        let mut repos = self.all_repositories();
        repos.retain(|repo| matches!(repo.id, repositories::Id::Git(_)));
        self.pick(Picker::Repositories(repos), w, cx);
    }

    pub(in crate::workbench) fn select_repository(
        &mut self,
        id: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_select_repository(cx) || self.repositories.get(id).is_none() {
            return;
        }
        self.add_to_choice(repositories::Id::Git(id));
        if self.repositories.shown != Some(id) {
            self.show_known(id, w, cx);
        }
        self.show_side(Sidebar::Git, w, cx);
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
        app.find_now(cx);
        let ids: Vec<_> = app.repositories.all.iter().map(|known| known.id).collect();
        let [client, server] = ids[..] else {
            panic!("{ids:?}")
        };
        app.sync_repositories(w, cx);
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
        assert_eq!(app.choices[0].index, 1);
        app.choose(0, w, cx);
        assert_eq!(app.git_folder_name(), "server");
        assert!(app.git_commit.input.read(cx).value().is_empty());
        app.git = Repository::load(app.git_root());
        assert!(app.changes_below(groups::CHANGES, &stale.path).is_empty());
        app.git_commit
            .input
            .update(cx, |input, cx| input.set_value("Server draft", w, cx));
        app.git_commit.running = true;
        app.select_repository(client, w, cx);
        assert_eq!(app.git_folder_name(), "server");
        app.git_commit.running = false;
        app.select_repository(client, w, cx);
        assert_eq!(
            app.git_commit.input.read(cx).value().as_ref(),
            "Client draft"
        );
        app.select_repository(server, w, cx);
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
