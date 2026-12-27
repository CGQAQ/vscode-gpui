//! What other programs change on the other computer.
use super::*;
use link::{Change, Watched};
use notices::{
    model::{Act, Button, Level, Notice},
    text::Text,
};
use std::collections::HashSet;

/// How often the window looks whether something else has to be watched.
const LOOK: Duration = Duration::from_millis(950);
/// After so many of them, the other computer watches for sure.
pub(super) const SETTLES: u8 = 3;
const NO_SPACE: &str =
    "Unable to watch for file changes. Please follow the instructions link to resolve this issue.";

/// The folder with what `files.watcherExclude` and `files.watcherInclude` say
/// about it.
fn folders(root: &Path, rules: serde_json::Map<String, Value>, more: &Value) -> Vec<Watched> {
    let Some(name) = link::name(root) else {
        return vec![];
    };
    let on = rules
        .into_iter()
        .filter(|(rule, on)| !rule.is_empty() && *on == true);
    let excludes: Vec<_> = on.map(|(rule, _)| rule).collect();
    let more = more.as_array().into_iter().flatten();
    let more = more.filter_map(|path| {
        let path = path.as_str().filter(|path| !path.is_empty())?;
        let there = remote::there(root)?;
        let path = match path.starts_with('/') {
            true => remote::beside(root, path).filter(|path| path.starts_with(root)),
            false => remote::beside(root, &format!("{there}/{path}")),
        };
        link::name(&path?)
    });
    let mut all: Vec<Watched> = vec![];
    for path in [name].into_iter().chain(more) {
        if !all.iter().any(|one| one.path == path) {
            all.push(Watched {
                path,
                recursive: true,
                excludes: excludes.clone(),
            });
        }
    }
    all
}

/// Files with one of these changes, or in a folder with one.
struct Touched(HashSet<PathBuf>, HashSet<PathBuf>);

impl Touched {
    fn new(changes: &[(Change, String)], path: impl Fn(&str) -> Option<PathBuf>) -> Self {
        let mut touched = Self(HashSet::new(), HashSet::new());
        for (change, name) in changes {
            if let Some(path) = path(name) {
                match change {
                    Change::Updated => touched.0.insert(path),
                    Change::Added | Change::Deleted => touched.1.insert(path),
                };
            }
        }
        touched
    }

    /// Whether other extensions may suit this folder now.
    fn suits(&self, folder: &Path) -> bool {
        let mut names = self.1.iter().map(|path| path.parent());
        self.has(&folder.join(".vscode").join("extensions.json"))
            || names.any(|parent| parent == Some(folder))
    }

    fn has(&self, path: &Path) -> bool {
        self.0.contains(path) || path.ancestors().any(|path| self.1.contains(path))
    }
}

impl Workbench {
    /// What has to be watched of the files that go the same way.
    pub(super) fn watched_there(&self, way: impl Fn(&Path) -> bool) -> Vec<Watched> {
        let project = &self.workspace.project;
        let folders = project.folders.iter().map(|folder| &folder.path);
        let folders = folders.filter(|root| way(root));
        let mut all: Vec<_> = folders
            .flat_map(|root| {
                let rules = self.settings.merged(Some(root), "files.watcherExclude");
                let more = self.settings.at(Some(root), "files.watcherInclude", "");
                self::folders(root, rules, more)
            })
            .collect();
        for one in self.watched_for_git() {
            if !all.iter().any(|other| other.path == one.path) {
                all.push(one);
            }
        }
        let alone = [self.settings_of_computer(), self.workspace_file_there()];
        let alone = alone.into_iter().flatten().filter(|path| way(path));
        for path in alone.filter_map(|path| link::name(path.parent()?)) {
            if !all.iter().any(|one| one.path == path) {
                all.push(Watched {
                    path,
                    recursive: false,
                    excludes: vec![],
                });
            }
        }
        let files = self.tabs.iter().filter_map(Tab::file);
        let outside = files.filter(|path| way(path) && project.folder(path).is_none());
        for path in outside.filter_map(link::name) {
            if !all.iter().any(|one| one.path == path) {
                all.push(Watched {
                    path,
                    recursive: false,
                    excludes: vec![],
                });
            }
        }
        all
    }

    /// Tell the other computer what to watch, as long as the window is open.
    pub(in crate::workbench) fn watch_there(&mut self, w: &Window, cx: &mut Context<Self>) {
        if !self.is_off_disk() && !self.workspace.project.has_provided() {
            return;
        }
        self.look_for_debugger(cx);
        self.distant.watching = Some(cx.spawn_in(w, async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK).await;
                let looked = this.update_here(cx, |app, w, cx| {
                    app.look_once_more(w, cx);
                    app.follow_settings(cx);
                    if app.distant.stale && !app.explorer.busy() {
                        app.distant.stale = false;
                        app.workspace.refresh();
                        cx.notify();
                    }
                    app.watch_mounts();
                    app.follow_git_there(cx);
                    let wanted = app.watched_there(|path| remote::authority(path).is_some());
                    if let Some(link) = &app.distant.link
                        && app.distant.watched.as_ref() != Some(&wanted)
                    {
                        link.watch(&wanted);
                        app.distant.git.blind = false;
                        app.distant.watched = Some(wanted);
                    }
                });
                if looked.is_err() {
                    break;
                }
            }
        }));
    }

    /// Nobody has told what changed between a new connection and the moment
    /// when the other computer began to watch.
    fn look_once_more(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.distant.settles == 0 {
            return;
        }
        self.distant.settles -= 1;
        if self.distant.settles == 0 {
            for folder in &self.workspace.project.folders {
                known::outdated_below(&folder.path);
            }
            self.distant.stale = true;
            self.settings_touched(|_| true, cx);
            self.refresh_recommendations(cx);
            self.look_at_files(|_| true, w, cx);
        }
    }

    pub(super) fn changed_there(
        &mut self,
        changes: &[(Change, String)],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let touched = match self.authority() {
            Some(authority) => Touched::new(changes, |path| remote::path(authority, path)),
            None => {
                let own = |uri: &str| self.workspace.schemes.own(Path::new(uri));
                Touched::new(changes, |uri| {
                    Some(own(uri)).filter(|path| remote::is(path))
                })
            }
        };
        self.hear_changes_there(changes);
        // An open name field keeps its place.
        self.distant.stale |= touched.1.iter().filter(|path| known::changed(path)).count() > 0;
        if self.distant.stale && !self.explorer.busy() {
            self.distant.stale = false;
            self.workspace.refresh();
            self.search_names_again(cx);
        }
        self.settings_touched(|path| touched.has(path), cx);
        let folders = self.workspace.project.folders.iter();
        let mut folders = folders.map(|folder| &folder.path);
        let file = self.workspace_file_there();
        if folders.any(|folder| touched.suits(folder)) || file.is_some_and(|it| touched.has(it)) {
            self.refresh_recommendations(cx);
        }
        self.look_at_files(|path| touched.has(path), w, cx);
    }

    /// Compare open files with those over there.
    pub(super) fn look_at_files(
        &mut self,
        which: impl Fn(&Path) -> bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.look_at_pictures(&which, cx);
        self.look_at_notebooks(&which);
        self.debug.known.get_mut().forget(&which);
        let paths = self.tabs.iter().filter_map(Tab::path);
        let paths = paths.filter(|path| remote::is(path) && which(path));
        let paths: std::collections::BTreeSet<_> = paths.map(Path::to_owned).collect();
        for path in paths {
            if self.is_missing(&path) {
                let (limit, file) = (self.most_bytes(&path), path.clone());
                self.loads_then(&path, limit, w, cx, move |app, w, cx| {
                    app.appeared(&file, w, cx);
                });
            } else {
                self.look_again_there(&path, w, cx);
            }
        }
    }

    pub(super) fn unwatched_there(&mut self, text: &str, cx: &mut Context<Self>) {
        self.log(format!("The other computer can't watch files. {text}"));
        self.distant.git.blind = true;
        if text.contains("ENOSPC") {
            let mut notice = Notice::new(Level::Warning, Text::plain(say(NO_SPACE)));
            notice.sticky = true;
            let label = say("Instructions").into();
            let act = Act::Page("https://go.microsoft.com/fwlink/?linkid=867693");
            self.post(notice.with_buttons(vec![Button { label, act }]), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_watched_without_what_the_settings_leave_out() {
        let root = remote::path("test+box", "/work").unwrap();
        let rules = json!({"**/.git/objects/**": true, "out": false, "": true});
        let rules = rules.as_object().unwrap().clone();
        let more = json!(["linked", "/work/other", "/elsewhere", "", 7, "."]);
        let found = folders(&root, rules, &more);
        let paths: Vec<_> = found.iter().map(|one| &*one.path).collect();
        assert_eq!(paths, ["/work", "/work/linked", "/work/other"]);
        assert!(
            found
                .iter()
                .all(|one| one.recursive && one.excludes == ["**/.git/objects/**"])
        );
        assert!(folders(Path::new("/work"), Default::default(), &json!([])).is_empty());
        let root = remote::provided::folder("memfs:/a%20b").unwrap();
        let found = folders(&root, Default::default(), &json!(["c", "/a b/d", "/e"]));
        let paths: Vec<_> = found.iter().map(|one| &*one.path).collect();
        assert_eq!(paths, ["memfs:/a%20b", "memfs:/a%20b/c", "memfs:/a%20b/d"]);
    }

    #[test]
    fn a_change_of_a_folder_touches_what_is_inside() {
        let changes = [
            (Change::Updated, "/work/a.txt".into()),
            (Change::Updated, "/work/lib".into()),
            (Change::Deleted, "/work/old".into()),
        ];
        let touched = Touched::new(&changes, |path| remote::path("test+box", path));
        let has = |path| touched.has(&remote::path("test+box", path).unwrap());
        assert!(has("/work/a.txt") && has("/work/old") && has("/work/old/deep/b.txt"));
        assert!(!has("/work/b.txt") && !has("/work/lib/c.txt") && !has("/work/older"));
        assert!(!touched.has(Path::new("/work/a.txt")));
    }
}
