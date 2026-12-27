//! Extensions on the other computer. The connection to the files copies what
//! the window needs of them, such as commands and grammars. The extension host
//! starts with these copies, and their code runs over there.
use super::*;
use crate::{
    cli::extensions::there::Known,
    host::restricted::{Copied, Far, Place},
    installed,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::ErrorKind};

/// The API that both sides have to share.
const API: &str = "1.150";

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct Item {
    root: PathBuf,
    #[serde(default)]
    id: String,
    #[serde(default)]
    version: String,
    #[serde(flatten)]
    copied: Copied,
}

/// What the server has said about itself and its extensions.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct List {
    /// Without a version, it is a server that nothing runs on for this app.
    version: Option<String>,
    commit: Option<String>,
    extensions: Vec<Item>,
}

impl List {
    /// The list of the last time. Copies can be gone since then.
    fn read(path: &Path) -> Option<Self> {
        let mut list: Self = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        let is_there = |item: &Item| item.root.join("package.json").is_file();
        list.extensions.retain(is_there);
        Some(list)
    }
}

#[derive(Default)]
pub(in crate::workbench) struct Extensions {
    /// Nobody knows before the server has answered.
    server: Option<List>,
    /// Each connection asks once.
    pub(super) asked: bool,
    /// What the extension host that runs now has started with, and whether
    /// the folder was trusted.
    pub(super) started: Option<(List, bool)>,
    /// The window has started its extension host again, although it had a
    /// connection. The server ends with it, if an extension runs that too.
    restarted: bool,
    question: Option<Task<()>>,
    /// Extensions come or go over there now. A restart could end the
    /// connection in between.
    changes: bool,
    /// Whether the window has offered those that the user wants everywhere.
    offered: bool,
    /// Packages for this computer that wait until those over there are known.
    next: Option<installed::plan::Plan>,
}

/// Whether something can be installed over there now.
#[derive(Clone)]
pub(in crate::workbench) enum Door {
    Open(Arc<Link>),
    /// Why not.
    Closed(String),
}

#[derive(Deserialize)]
struct Answer {
    version: Option<String>,
    #[serde(default)]
    fits: bool,
    list: Option<PathBuf>,
}

/// The copies of all computers. Each has a folder of its own.
fn cache() -> anyhow::Result<PathBuf> {
    Ok(installed::data()?.join("remote-extensions"))
}

/// Where the link keeps the list of a computer.
fn list_of(authority: &str) -> anyhow::Result<PathBuf> {
    let name = format!("{:x}", Sha256::digest(authority));
    Ok(cache()?.join(&name[..16]).join("list.json"))
}

impl Workbench {
    /// What the next extension host starts with. Before the server has
    /// answered, this is what it had the last time.
    fn far_list(&self) -> List {
        let Some(authority) = self.authority().filter(|_| !self.disable_extensions) else {
            return List::default();
        };
        let known = self.distant.extensions.server.clone();
        known
            .or_else(|| List::read(&list_of(authority).ok()?))
            .unwrap_or_default()
    }

    /// Add the copies to the extensions of the next extension host.
    pub(in crate::workbench) fn add_far_extensions(&mut self, paths: &mut Vec<PathBuf>) -> usize {
        let first = paths.len();
        if self.authority().is_some() {
            let list = self.far_list();
            paths.extend(list.extensions.iter().map(|item| item.root.clone()));
            self.distant.extensions.started = Some((list, self.distant.trusted));
            // A second start can come before the end of the connection is known.
            self.distant.extensions.restarted |= self.distant.reach() == Reach::Here;
        }
        first
    }

    /// What that extension host has to know about the other computer.
    pub(in crate::workbench) fn far_side(&self, first: usize) -> Option<Far> {
        let (list, _) = self.distant.extensions.started.as_ref()?;
        // Such a server runs nothing for this app.
        list.version.as_ref()?;
        let extensions = list.extensions.iter().map(|item| item.copied.clone());
        Some(Far {
            first,
            extensions: extensions.collect(),
        })
    }

    /// The folders of a window that aren't on this computer.
    pub(in crate::workbench) fn far_folders(&self) -> Vec<Place> {
        let folders = self.workspace.project.folders.iter();
        let folders = folders.filter_map(|folder| {
            Some(Place {
                uri: remote::uri(&folder.path)?,
                name: folder.name.clone(),
            })
        });
        folders.collect()
    }

    pub(in crate::workbench) fn far_door(&self) -> Door {
        let place = remote::place(self.authority().unwrap_or_default());
        let server = self.distant.extensions.server.as_ref();
        match (&self.distant.link, server) {
            (Some(link), Some(server)) if self.distant.reach() == Reach::Here => {
                match server.version {
                    Some(_) => Door::Open(link.clone()),
                    None => Door::Closed(format!("Extensions can't run on {place}.")),
                }
            }
            _ => Door::Closed(self.unconnected()),
        }
    }

    /// Whether it is certain that no extension can run over there.
    pub(super) fn runs_none_there(&self) -> bool {
        let server = self.distant.extensions.server.as_ref();
        server.is_some_and(|server| server.version.is_none())
    }

    /// What the user has installed over there. The server brings more.
    fn far_items(&self) -> impl Iterator<Item = &Item> {
        let server = self.distant.extensions.server.iter();
        let items = server.flat_map(|server| &server.extensions);
        items.filter(|item| !item.copied.builtin)
    }

    pub(in crate::workbench) fn far_versions(&self) -> BTreeMap<String, String> {
        self.far_items()
            .map(|item| (item.id.to_ascii_lowercase(), item.version.clone()))
            .collect()
    }

    pub(in crate::workbench) fn far_version(&self, id: &str) -> Option<&str> {
        let mut items = self.far_items();
        let item = items.find(|item| item.id.eq_ignore_ascii_case(id))?;
        Some(&item.version)
    }

    /// What the user has installed over there: ID, version and its copy.
    pub(in crate::workbench) fn far_packages(&self) -> impl Iterator<Item = (&str, &str, &Path)> {
        self.far_items()
            .map(|item| (&*item.id, &*item.version, &*item.root))
    }

    /// The same with those that the server has brought.
    pub(super) fn known_there(&self) -> Vec<Known> {
        let server = self.distant.extensions.server.iter();
        let items = server.flat_map(|server| &server.extensions);
        let known = |item: &Item| Known {
            id: item.id.clone(),
            version: item.version.clone(),
            copy: item.root.clone(),
            builtin: item.copied.builtin,
        };
        items.map(known).collect()
    }

    /// All that is over there, also what the server has brought.
    pub(in crate::workbench) fn server_ids(&self) -> impl Iterator<Item = String> {
        let server = self.distant.extensions.server.iter();
        let items = server.flat_map(|server| &server.extensions);
        items.map(|item| item.id.to_ascii_lowercase())
    }

    /// Whether the user can turn it off, also if the server has brought it.
    pub(in crate::workbench) fn turns_there(&self, id: &str) -> bool {
        let server = self.distant.extensions.server.iter();
        let mut items = server.flat_map(|server| &server.extensions);
        // Git belongs to the editor itself. It has a setting.
        !id.eq_ignore_ascii_case("vscode.git") && items.any(|item| item.id.eq_ignore_ascii_case(id))
    }

    /// The server has said what it has, or nobody can ask it now.
    pub(in crate::workbench) fn knows_far_extensions(&self) -> bool {
        self.authority().is_none() || self.distant.extensions.server.is_some()
    }

    /// The copies of the extensions over there.
    pub(in crate::workbench) fn far_roots(&self) -> impl Iterator<Item = &PathBuf> {
        let server = self.distant.extensions.server.iter();
        let items = server.flat_map(|server| &server.extensions);
        items.map(|item| &item.root)
    }

    /// The window installs or removes something over there from now on.
    pub(in crate::workbench) fn begin_change_there(&mut self) {
        self.distant.extensions.changes = true;
    }

    /// Something has changed over there. After that, `next` goes on here.
    pub(in crate::workbench) fn look_there_again(
        &mut self,
        next: Option<installed::plan::Plan>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.distant.extensions.next = next;
        self.distant.extensions.changes = false;
        self.distant.extensions.asked = false;
        self.ask_for_extensions(w, cx);
    }

    /// One start is enough for new extensions of both sides.
    fn start_next(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(plan) = self.distant.extensions.next.take() else {
            return self.settle_extensions(w, cx);
        };
        if let Err(error) = self.test_install(plan, w, cx) {
            self.message("error", format!("Install failed. {error:#}"), cx);
            self.settle_extensions(w, cx);
        }
        if self.gallery.pending_install.is_none() {
            self.updated_itself(vec![], true);
        }
    }

    /// Ask the server for its extensions, once for each connection.
    pub(super) fn ask_for_extensions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(link), Ok(cache)) = (&self.distant.link, cache()) else {
            return;
        };
        if std::mem::replace(&mut self.distant.extensions.asked, true) {
            return;
        }
        if self.disable_extensions {
            self.distant.extensions.server = Some(List::default());
            return;
        }
        let question = json!({"cache": cache});
        let answer = link.ask("there", &self.workspace.root, question, None);
        self.distant.extensions.question = Some(cx.spawn_in(w, async move |this, cx| {
            let Ok(answer) = answer.recv().await else {
                return;
            };
            // The next connection brings the answer.
            if matches!(&answer, Err(error) if error.kind() == ErrorKind::NotConnected) {
                return;
            }
            let _ = this.update_here(cx, |app, w, cx| {
                let answer = answer.map_err(anyhow::Error::from);
                let answer = answer.and_then(|answer| Ok(serde_json::from_value(answer.value)?));
                match answer {
                    Ok(answer) => app.far_extensions_known(answer, w, cx),
                    Err(error) => {
                        let text = format!("Could not list the extensions over there. {error:#}");
                        app.message("warn", text, cx);
                        app.distant.extensions.server = Some(List::default());
                        app.start_next(w, cx);
                    }
                }
            });
        }));
    }

    fn far_extensions_known(&mut self, answer: Answer, w: &mut Window, cx: &mut Context<Self>) {
        let list = answer.list.as_deref().and_then(List::read);
        if !answer.fits {
            let place = remote::place(self.authority().unwrap_or_default());
            let version = answer.version.unwrap_or_else(|| "another version".into());
            self.message("warn", format!("Extensions can't run on {place}. Its server is {version}, and this app needs one for {API}."), cx);
        }
        self.distant.extensions.server = Some(list.unwrap_or_default());
        self.read_channels();
        self.check_ready_updates();
        if answer.fits && !std::mem::replace(&mut self.distant.extensions.offered, true) {
            self.offer_defaults_there(cx);
        }
        self.start_next(w, cx);
    }

    /// Run what the window should have now: after the server has answered, and
    /// after the user has said whether to trust the folder.
    pub(in crate::workbench) fn settle_extensions(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.trust.prompting || self.distant.asks_for_trust || self.distant.extensions.changes {
            return;
        }
        // The answer is on its way, and one more start is enough.
        if self.distant.extensions.server.is_none() && self.host.is_some() {
            return;
        }
        let wanted = Some((self.far_list(), self.distant.trusted));
        if self.host.is_some() && self.distant.extensions.started == wanted {
            self.tell_about_server();
        } else {
            // It hears of the server as soon as it runs.
            self.start_host(w, cx);
        }
        // They depend on the trust of the user, and extensions can ask for them.
        self.ask_for_shells(w, cx);
    }

    /// The extension host may connect to the server now.
    pub(in crate::workbench) fn tell_about_server(&self) {
        if let Some(list) = &self.distant.extensions.server {
            self.send(json!({"type": "there", "version": list.version, "commit": list.commit}));
        }
    }

    /// Whether the window has cut the connection itself. Then it goes on with
    /// another one, and only the next failure is one for the user.
    pub(super) fn has_cut(&mut self) -> bool {
        std::mem::take(&mut self.distant.extensions.restarted)
    }

    /// Connected, and not about to lose the connection by a restart.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn is_settled(&self) -> bool {
        let extensions = &self.distant.extensions;
        extensions.server.is_some() && !extensions.restarted && self.distant.reach() == Reach::Here
    }

    /// The extension host over there has ended together with the connection.
    pub(super) fn lose_extensions(&mut self) {
        self.distant.extensions.started = None;
        self.distant.extensions.question = None;
    }

    /// The extension host has lost its computer, too. It starts again before
    /// the window connects, because the server can end with it.
    pub(super) fn revive_extensions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.distant.extensions.started.is_none() && self.host.is_some() {
            self.start_host(w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_keeps_what_is_still_there() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("a.b-1");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("package.json"), "{}").unwrap();
        let file = dir.path().join("list.json");
        assert_eq!(List::read(&file), None);
        let item = |root: &Path| json!({"root": root, "location": "vscode-remote://a%2Bb/x", "builtin": true});
        let text = json!({"version": "1.150.0", "commit": "c1", "extensions":
            [item(&root), item(&dir.path().join("a.gone-1"))]});
        std::fs::write(&file, text.to_string()).unwrap();
        let list = List::read(&file).unwrap();
        assert_eq!(list.version.as_deref(), Some("1.150.0"));
        assert_eq!(list.extensions.len(), 1);
        assert_eq!(list.extensions[0].root, root);
        assert!(list.extensions[0].copied.builtin);
        std::fs::write(&file, "half").unwrap();
        assert_eq!(List::read(&file), None);
    }

    #[test]
    fn both_sides_know_the_folder_of_a_computer() {
        // host/test/remote-there.test.mjs has the same name.
        let path = list_of("test+plain").unwrap();
        let folder = path.parent().unwrap().file_name().unwrap();
        assert_eq!(folder, "9714377b31724ef6");
    }
}
