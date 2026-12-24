//! The repository that the graph shows, and its files as a commit left them.
use super::*;
use diff::many::Entry;
use repositories::{Id, Known, Repo};
use repository::versions::Version;

impl Workbench {
    /// The repository that somebody chose for the graph. Otherwise it shows
    /// the active one.
    pub(in crate::workbench) fn graph_repository(&self) -> Option<&Known> {
        let own = (self.graph.own.as_ref()).filter(|_| self.changes.together.on)?;
        let mut all = self.repositories.all.iter();
        all.find(|known| known.place.root == *own)
    }

    pub(super) fn graph_root(&self) -> &Path {
        let own = self.graph_repository().map(|known| &*known.place.root);
        own.unwrap_or(self.git_root())
    }

    /// The names of the repositories that the graph can show. With one of them
    /// there is nothing to choose.
    pub(in crate::workbench) fn graph_repositories(&self) -> Vec<Repo> {
        let mut repos = self.all_repositories();
        repos.retain(|repo| matches!(repo.id, Id::Git(_)));
        if !self.changes.together.on || repos.len() < 2 {
            repos.clear();
        }
        repos
    }

    pub(in crate::workbench) fn choose_graph_repository(
        &mut self,
        root: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.graph.own = root;
        w.focus(&self.graph.focus, cx);
        cx.notify();
    }

    /// Commands for a commit are about the active repository, so make that of
    /// the graph the active one.
    pub(in crate::workbench) fn enter_graph(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let own = self.graph_repository().map(|known| Id::Git(known.id));
        own.is_none_or(|id| self.enter_repository(id, w, cx))
    }

    /// Whether a row is a file that its commit still has.
    pub(in crate::workbench) fn graph_has_file(&self, row: usize) -> bool {
        let Some(row) = self.graph.rows.get(row) else {
            return false;
        };
        let file = self.graph.files(row.node).get(row.item);
        matches!(row.place, Place::File(_)) && file.is_some_and(|file| file.status != "D")
    }

    /// Open a file as it is in its commit.
    pub(in crate::workbench) fn open_graph_file(
        &mut self,
        row: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.graph_has_file(row) || !self.require_trust(cx) {
            return;
        }
        let found = &self.graph.rows[row];
        let node = &self.graph.nodes[found.node];
        let label = match node.kind {
            Kind::Incoming => Some("Incoming Changes"),
            Kind::Outgoing => Some("Outgoing Changes"),
            _ => None,
        };
        let (Place::File(path), Some((commit, _)), Some(root)) =
            (&found.place, self.graph.compared(node), &self.graph.root)
        else {
            return;
        };
        let (path, root) = (path.clone(), root.clone());
        let Some(uri) = Version::Commit(commit).address(&path) else {
            return;
        };
        if self.compares_images(&path) {
            let entry = Entry {
                modified: Some(uri),
                ..Default::default()
            };
            return self.open_listed_pictures(root, &entry, w, cx);
        }
        self.open_version((root, &uri, label), None, w, cx);
    }
}
