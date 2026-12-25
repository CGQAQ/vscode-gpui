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
const NO_SPACE: &str =
    "Unable to watch for file changes. Please follow the instructions link to resolve this issue.";

/// The folder with what `files.watcherExclude` and `files.watcherInclude` say
/// about it.
fn folders(root: &Path, rules: serde_json::Map<String, Value>, more: &Value) -> Vec<Watched> {
    let (Some(authority), Some(there)) = (remote::authority(root), remote::there(root)) else {
        return vec![];
    };
    let on = rules
        .into_iter()
        .filter(|(rule, on)| !rule.is_empty() && *on == true);
    let excludes: Vec<_> = on.map(|(rule, _)| rule).collect();
    let more = more.as_array().into_iter().flatten();
    let more = more.filter_map(|path| {
        let path = path.as_str().filter(|path| !path.is_empty())?;
        let path = match path.starts_with('/') {
            true => remote::path(authority, path).filter(|path| path.starts_with(root)),
            false => remote::path(authority, &format!("{there}/{path}")),
        };
        remote::there(&path?)
    });
    let mut all: Vec<Watched> = vec![];
    for path in [there.clone()].into_iter().chain(more) {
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
    fn new(authority: &str, changes: &[(Change, String)]) -> Self {
        let mut touched = Self(HashSet::new(), HashSet::new());
        for (change, path) in changes {
            if let Some(path) = remote::path(authority, path) {
                match change {
                    Change::Updated => touched.0.insert(path),
                    Change::Added | Change::Deleted => touched.1.insert(path),
                };
            }
        }
        touched
    }

    fn has(&self, path: &Path) -> bool {
        self.0.contains(path) || path.ancestors().any(|path| self.1.contains(path))
    }
}

impl Workbench {
    fn watched_there(&self) -> Vec<Watched> {
        let project = &self.workspace.project;
        let folders = project.folders.iter().map(|folder| &folder.path);
        let folders = folders.filter(|root| remote::is(root));
        let mut all: Vec<_> = folders
            .flat_map(|root| {
                let rules = self.settings.merged(Some(root), "files.watcherExclude");
                let more = self.settings.at(Some(root), "files.watcherInclude", "");
                self::folders(root, rules, more)
            })
            .collect();
        let files = self.tabs.iter().filter_map(Tab::path);
        let outside = files.filter(|path| project.folder(path).is_none());
        for path in outside.filter_map(remote::there) {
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
    pub(in crate::workbench) fn watch_there(&mut self, cx: &mut Context<Self>) {
        if self.authority().is_none() {
            return;
        }
        self.look_for_debugger(cx);
        self.distant.watching = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK).await;
                let looked = this.update(cx, |app, cx| {
                    app.follow_settings(cx);
                    if app.distant.stale && !app.explorer.busy() {
                        app.distant.stale = false;
                        app.workspace.refresh();
                        cx.notify();
                    }
                    let wanted = app.watched_there();
                    if let Some(link) = &app.distant.link
                        && app.distant.watched.as_ref() != Some(&wanted)
                    {
                        link.watch(&wanted);
                        app.distant.watched = Some(wanted);
                    }
                });
                if looked.is_err() {
                    break;
                }
            }
        }));
    }

    pub(super) fn changed_there(
        &mut self,
        changes: &[(Change, String)],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(authority) = self.authority() else {
            return;
        };
        let touched = Touched::new(authority, changes);
        // An open name field keeps its place.
        self.distant.stale |= touched.1.iter().filter(|path| known::changed(path)).count() > 0;
        if self.distant.stale && !self.explorer.busy() {
            self.distant.stale = false;
            self.workspace.refresh();
        }
        if self.settings_there().is_some_and(|path| touched.has(&path)) {
            self.load_settings(cx);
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
    }

    #[test]
    fn a_change_of_a_folder_touches_what_is_inside() {
        let changes = [
            (Change::Updated, "/work/a.txt".into()),
            (Change::Updated, "/work/lib".into()),
            (Change::Deleted, "/work/old".into()),
        ];
        let touched = Touched::new("test+box", &changes);
        let has = |path| touched.has(&remote::path("test+box", path).unwrap());
        assert!(has("/work/a.txt") && has("/work/old") && has("/work/old/deep/b.txt"));
        assert!(!has("/work/b.txt") && !has("/work/lib/c.txt") && !has("/work/older"));
        assert!(!touched.has(Path::new("/work/a.txt")));
    }
}
