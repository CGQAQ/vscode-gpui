//! Files that a change created, renamed or deleted go back together with its
//! texts.
use super::*;
use base64::prelude::*;
use std::collections::BTreeSet;
use workspace::resource::{Backup, Operation, Plan, snapshot};

/// What a change did to files, and what takes that back.
pub(super) struct Steps {
    forth: Vec<Operation>,
    back: Vec<Operation>,
}

impl Steps {
    /// Backups are the deleted files, in the same order.
    pub fn new(forth: Vec<Operation>, backups: &[Backup]) -> Option<Self> {
        let contents = backups.iter().map(|backup| std::fs::read(&backup.path));
        let contents = contents.collect::<std::io::Result<Vec<_>>>().ok()?;
        let back = inverse(&forth, contents.into_iter())?;
        Some(Self { forth, back })
    }

    /// Another part of the same edit did more to files.
    pub fn join(&mut self, then: Self) {
        self.forth.extend(then.forth);
        self.back.splice(0..0, then.back);
    }

    fn ops(&self, undo: bool) -> &[Operation] {
        if undo { &self.back } else { &self.forth }
    }

    pub fn bytes(&self) -> usize {
        let size = |op: &Operation| match op {
            Operation::Create { contents, .. } => contents.len(),
            _ => 0,
        };
        self.forth.iter().chain(&self.back).map(size).sum()
    }

    /// What the files that are created or renamed are called afterwards.
    pub fn made(&self, undo: bool) -> impl Iterator<Item = &Path> {
        self.ops(undo).iter().filter_map(|op| match op {
            Operation::Create { path, .. } => Some(&**path),
            Operation::Rename { new_path, .. } => Some(&**new_path),
            Operation::Delete { .. } => None,
        })
    }

    /// What this creates again.
    pub fn creates(&self, path: &Path, undo: bool) -> bool {
        contents(self.ops(undo), path).is_some()
    }

    /// Every file, by the name that it has before this.
    pub fn touched(&self, undo: bool) -> BTreeSet<&Path> {
        let paths = self.ops(undo).iter().map(|op| match op {
            Operation::Create { path, .. }
            | Operation::Rename { path, .. }
            | Operation::Delete { path, .. } => &**path,
        });
        paths.collect()
    }
}

/// The text of a file that is created there.
fn contents<'a>(ops: &'a [Operation], at: &Path) -> Option<&'a str> {
    ops.iter().find_map(|op| match op {
        Operation::Create { path, contents } if path == at => Some(&**contents),
        _ => None,
    })
}

fn inverse(ops: &[Operation], mut lost: impl Iterator<Item = Vec<u8>>) -> Option<Vec<Operation>> {
    let mut back = vec![];
    for op in ops {
        back.push(match op {
            Operation::Rename { path, new_path } => Operation::Rename {
                path: new_path.clone(),
                new_path: path.clone(),
            },
            Operation::Create { path, .. } => Operation::Delete {
                path: path.clone(),
                replaced: false,
            },
            Operation::Delete { path, .. } => Operation::Create {
                path: path.clone(),
                contents: BASE64_STANDARD.encode(lost.next()?),
            },
        });
    }
    back.reverse();
    Some(back)
}

/// Go through the operations without doing them. Answers which files go away,
/// by the names that they have now, and what they should contain.
fn rehearse<'a>(
    ops: &[Operation],
    other: &'a [Operation],
    exists: impl Fn(&Path) -> bool,
) -> std::result::Result<Vec<(PathBuf, Option<&'a str>)>, String> {
    // Where each file is now. New ones are nowhere yet.
    let mut places: BTreeMap<PathBuf, Option<Option<PathBuf>>> = BTreeMap::new();
    let mut doomed = vec![];
    for op in ops {
        let find = |path: &Path| match places.get(path) {
            Some(place) => place.clone(),
            None => exists(path).then(|| Some(path.to_owned())),
        };
        let taken = |path: &Path| match find(path) {
            Some(_) => Err(format!("“{}” already exists.", name(path))),
            None => Ok(()),
        };
        let gone = |path: &Path| format!("“{}” no longer exists.", name(path));
        match op {
            Operation::Create { path, .. } => {
                taken(path)?;
                places.insert(path.clone(), Some(None));
            }
            Operation::Rename { path, new_path } => {
                let place = find(path).ok_or_else(|| gone(path))?;
                taken(new_path)?;
                places.insert(path.clone(), None);
                places.insert(new_path.clone(), Some(place));
            }
            Operation::Delete { path, .. } => {
                let place = find(path).ok_or_else(|| gone(path))?;
                doomed.extend(place.map(|now| (now, contents(other, path))));
                places.insert(path.clone(), None);
            }
        }
    }
    Ok(doomed)
}

/// Why files can't go back.
pub(super) enum Obstacle {
    Reason(String),
    /// Something else is in this file now.
    Changed(PathBuf),
}

impl Workbench {
    /// Whether the files can go back or forth. The next step of these texts
    /// belongs to the same change.
    pub(super) fn check_files(
        &self,
        steps: &Steps,
        undo: bool,
        texts: &HashSet<PathBuf>,
        cx: &App,
    ) -> std::result::Result<(), Obstacle> {
        let reason = |error: anyhow::Error| Obstacle::Reason(format!("{error:#}"));
        if !self.edits_files() {
            return Err(Obstacle::Reason("Restricted workspace".into()));
        }
        let ops = steps.ops(undo);
        let exists = |path: &Path| path.symlink_metadata().is_ok();
        let doomed = rehearse(ops, steps.ops(!undo), exists).map_err(Obstacle::Reason)?;
        for (path, contents) in doomed {
            let doc = self.index(&path).and_then(|ix| self.tabs[ix].doc());
            let same = if texts.contains(&path) {
                // Undo in its editor brings back what it was created with.
                doc.is_none_or(|doc| doc.saved.stamp == document::Stamp::read(&path))
            } else {
                let bytes = contents.and_then(|text| BASE64_STANDARD.decode(text).ok());
                bytes.is_some()
                    && std::fs::read(&path).ok() == bytes
                    && doc.is_none_or(|doc| !doc.dirty())
            };
            if !same {
                return Err(Obstacle::Changed(path));
            }
        }
        for op in ops {
            match op {
                Operation::Rename { path, new_path } if exists(path) => {
                    self.check_entry(path, false).map_err(reason)?;
                    self.check_move_destination(new_path).map_err(reason)?;
                    self.check_settled(path, cx)?;
                }
                Operation::Delete { path, .. } if exists(path) => {
                    self.check_entry(path, true).map_err(reason)?;
                    self.check_settled(path, cx)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Nobody is typing in the file, or in one of the folder.
    fn check_settled(&self, path: &Path, cx: &App) -> std::result::Result<(), Obstacle> {
        for (ix, tab) in self.tabs.iter().enumerate() {
            let Tab::Doc(doc) = tab else { continue };
            let Some(own) = doc.path.as_ref().filter(|own| own.starts_with(path)) else {
                continue;
            };
            let state = doc.editor.read(cx);
            if self.detached_unsynced(ix, cx) || state.is_composing() || state.value() != doc.text {
                return Err(Obstacle::Changed(own.clone()));
            }
        }
        Ok(())
    }

    /// Do to the files what this change did, or the opposite.
    pub(super) fn run_files(
        &mut self,
        id: u64,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let change = self.linked_undo.changes.iter().find(|c| c.id == id);
        let Some(steps) = change.and_then(|change| change.files.as_ref()) else {
            return Ok(());
        };
        anyhow::ensure!(self.edits_files(), "Restricted workspace");
        let (ops, other) = (steps.ops(undo).to_vec(), steps.ops(!undo).to_vec());
        let paths: BTreeSet<_> = steps
            .touched(undo)
            .into_iter()
            .chain(steps.made(undo))
            .collect();
        let snapshots: Vec<_> = paths.into_iter().map(snapshot).collect();
        let plan = Plan::prepare(&self.workspace.project, &snapshots, &ops)?;
        let history = self.plan_resource_history(&plan);
        let discarded = plan.commit()?;
        self.finish_resource_history(history);
        let mut events = vec![];
        let refilled = self.refilled_notebooks(&ops);
        for op in &ops {
            if let Operation::Delete { path, .. } = op
                && let Some(contents) = contents(&other, path)
            {
                self.settle_created(path, contents);
            }
            events.extend(self.follow_operation(op, &refilled, w, cx));
        }
        self.refill_notebooks(&refilled, w, cx);
        self.finish_files(events, discarded, cx);
        Ok(())
    }

    /// Undo in its editor brought back what the file was created with. It can
    /// close without a question, and Redo finds its steps again.
    fn settle_created(&mut self, path: &Path, contents: &str) {
        let fallback = self.settings.default_encoding(Some(path)).encoding;
        let Ok(bytes) = BASE64_STANDARD.decode(contents) else {
            return;
        };
        let Ok((text, format)) = document::decode_as(bytes, None, fallback) else {
            return;
        };
        let mut created = document::FileContents::from_disk(text, format, None);
        let Some(ix) = self.index(path) else { return };
        if let Some(doc) = self.tabs[ix].doc_mut()
            && doc.text == created.text
        {
            if !created.text.contains('\n') {
                created.crlf = doc.crlf;
            }
            doc.saved = created;
        }
    }

    /// The files that a change just created or renamed. Undo in one without
    /// another step takes back the change.
    pub(super) fn mark_files(&mut self, id: u64, undo: bool, cx: &mut Context<Self>) -> bool {
        let change = self.linked_undo.changes.iter().find(|c| c.id == id);
        let Some(steps) = change.and_then(|change| change.files.as_ref()) else {
            return false;
        };
        let made: Vec<_> = steps.made(undo).map(Path::to_owned).collect();
        let mut found = false;
        for path in made {
            let Some(ix) = self.index(&path) else {
                continue;
            };
            let doc = match &mut self.tabs[ix] {
                Tab::Doc(doc) => doc,
                Tab::Notebook(book) => {
                    found = true;
                    book.mark_file(id);
                    continue;
                }
                _ => continue,
            };
            found = true;
            if !doc.eol_history.has_link(id) {
                doc.eol_history.mark_file(id);
                // What was typed before and what comes next are steps of their own.
                doc.editor
                    .update(cx, |state, cx| state.set_selections(state.selections(), cx));
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create(path: &str, text: &str) -> Operation {
        Operation::Create {
            path: path.into(),
            contents: BASE64_STANDARD.encode(text),
        }
    }

    fn rename(path: &str, new: &str) -> Operation {
        Operation::Rename {
            path: path.into(),
            new_path: new.into(),
        }
    }

    fn delete(path: &str, replaced: bool) -> Operation {
        Operation::Delete {
            path: path.into(),
            replaced,
        }
    }

    fn steps(forth: Vec<Operation>, lost: &[&str]) -> Steps {
        let lost = lost.iter().map(|text| text.as_bytes().to_vec());
        let back = inverse(&forth, lost).unwrap();
        Steps { forth, back }
    }

    #[test]
    fn what_was_done_last_goes_back_first() {
        // A file takes the place of another one, and a third is new.
        let steps = steps(
            vec![delete("b", true), rename("a", "b"), create("c", "new")],
            &["old"],
        );
        let expected = [delete("c", false), rename("b", "a"), create("b", "old")];
        assert_eq!(steps.back, expected);
        assert!(steps.creates(Path::new("b"), true) && !steps.creates(Path::new("a"), true));
        assert!(steps.creates(Path::new("c"), false));
        let names = |paths: BTreeSet<&Path>| paths.into_iter().map(name).collect::<Vec<_>>();
        assert_eq!(names(steps.touched(true)), ["b", "c"]);
        assert_eq!(names(steps.made(true).collect()), ["a", "b"]);
        assert_eq!(names(steps.made(false).collect()), ["b", "c"]);
        assert!(steps.bytes() > 0);
        assert!(inverse(&[delete("a", false)], [].into_iter()).is_none());
    }

    #[test]
    fn names_that_are_taken_or_gone_are_in_the_way() {
        let steps = steps(
            vec![rename("a", "b"), delete("d", false), create("c", "")],
            &["last"],
        );
        let now = |there: &'static [&'static str]| {
            move |path: &Path| there.iter().any(|name| path == Path::new(name))
        };
        let run = |undo: bool, there| rehearse(steps.ops(undo), steps.ops(!undo), now(there));
        let new = BASE64_STANDARD.encode("");
        assert_eq!(run(true, &["b", "c"]), Ok(vec![("c".into(), Some(&*new))]));
        assert_eq!(run(true, &["b"]).unwrap_err(), "“c” no longer exists.");
        assert_eq!(
            run(true, &["a", "b", "c"]).unwrap_err(),
            "“a” already exists."
        );
        assert_eq!(
            run(true, &["b", "c", "d"]).unwrap_err(),
            "“d” already exists."
        );
        let last = BASE64_STANDARD.encode("last");
        assert_eq!(
            run(false, &["a", "d"]),
            Ok(vec![("d".into(), Some(&*last))])
        );
    }

    #[test]
    fn a_new_file_is_found_under_its_later_name() {
        let steps = steps(vec![create("a", "x"), rename("a", "b")], &[]);
        let exists = |path: &Path| path == Path::new("b");
        let x = BASE64_STANDARD.encode("x");
        let doomed = rehearse(steps.ops(true), steps.ops(false), exists);
        assert_eq!(doomed, Ok(vec![("b".into(), Some(&*x))]));
    }
}
