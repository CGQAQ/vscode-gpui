//! Changing a window's roots transfers its recovery ownership, not its UI.
//! Reserve the new profile and stage both files before modifying either one.
use super::*;
use tempfile::NamedTempFile;

pub(in crate::workbench) struct SessionMove(Option<Replacement>);

struct Replacement {
    next: Store,
    incoming: NamedTempFile,
    outgoing: Option<(Arc<Store>, NamedTempFile)>,
}

impl SessionMove {
    fn prepare(
        current: Option<&Arc<Store>>,
        dir: &Path,
        snapshot: impl Fn(bool) -> Snapshot,
    ) -> Result<Self> {
        if current.is_some_and(|store| store.path.parent() == Some(dir)) {
            return Ok(Self(None));
        }
        let (next, previous) = Store::open(dir)?;
        ensure!(
            (previous.as_ref())
                .is_none_or(|session| session.entries().all(|entry| entry.draft.is_none()))
                && next.custom_drafts()?.is_empty()
                && !next.has_notebooks(),
            "This workspace has unsaved changes. Open it separately to recover them before changing folders."
        );
        drop(previous);
        let incoming = next.stage(&snapshot(false))?;
        let outgoing = if let Some(old) = current {
            // Use the existing discard layout so linked untitled views and
            // their pane indices are removed together. Keep custom backups
            // in their owning profile; they are never transferred.
            let mut clean = snapshot(true);
            clean.webviews.clear();
            Some((old.clone(), old.stage(&clean)?))
        } else {
            None
        };
        Ok(Self(Some(Replacement {
            next,
            incoming,
            outgoing,
        })))
    }
}

impl Replacement {
    fn install(self) -> (Store, Result<()>) {
        let mut result = crate::document::replace(self.incoming, &self.next.path)
            .context("Could not install the new recovery file. The next checkpoint will retry.");
        if let Some((old, clean)) = self.outgoing {
            // Drain an in-flight write and suppress queued writes before the
            // old lock can be reacquired, including by this very window.
            let mut writer = old.writer.lock().expect("session write lock");
            writer.finished = true;
            if result.is_ok() {
                result = crate::document::replace(clean, &old.path)
                    .context("Could not clear the previous recovery file. It may still contain older drafts.");
            }
            if let Err(error) = old.move_notebooks(&self.next)
                && result.is_ok()
            {
                result = Err(error.context("Could not move the unsaved changes of notebooks."));
            }
            writer.lock.take();
        }
        (self.next, result)
    }
}

impl Workbench {
    // Call immediately before the synchronous workspace switch. Dropping
    // the plan releases only its reservation and temporary files.
    pub(in crate::workbench) fn prepare_session_move(
        &self,
        project: &workspace::Project,
        discard: bool,
    ) -> Result<SessionMove> {
        let profile = project.profile()?;
        if self.session.is_none()
            && self.workspace.project.profile().ok().as_ref() == Some(&profile)
        {
            return Ok(SessionMove(None));
        }
        SessionMove::prepare(self.session.as_ref(), &project.session()?, |clean| {
            self.snapshot_session(clean || discard)
        })
    }

    pub(in crate::workbench) fn apply_session_move(
        &mut self,
        next: SessionMove,
        cx: &mut Context<Self>,
    ) {
        let Some(replacement) = next.0 else { return };
        let (store, result) = replacement.install();
        self.attach_session(store, cx);
        self.follow_notebook_drafts();
        if let Err(error) = result {
            self.message("error", format!("Workspace folders changed. {error:#}"), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::dirty_snapshot;
    use super::*;

    fn snapshot(discard: bool) -> Snapshot {
        let mut state = dirty_snapshot();
        if discard {
            state.panes[0].clear();
            state.webviews.clear();
        }
        state
    }

    #[test]
    fn cancelled_or_occupied_moves_keep_both_profiles_unchanged() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (old, dest) = (dir.path().join("old"), dir.path().join("new"));
        let source = Arc::new(Store::open(&old)?.0);
        source.write(&snapshot(false), false)?;
        let initial = fs::read(&source.path)?;
        let unchanged = SessionMove::prepare(Some(&source), &old, |_| panic!("same profile"))?;
        assert!(unchanged.0.is_none());

        let held = Store::open(&dest)?.0;
        let mut other = snapshot(true);
        other.sidebar = false;
        held.write(&other, false)?;
        assert!(SessionMove::prepare(Some(&source), &dest, snapshot).is_err());
        drop(held);

        let plan = SessionMove::prepare(Some(&source), &dest, snapshot)?;
        assert!(Store::open(&dest).is_err());
        drop(plan);
        assert!(Store::open(&dest)?.1 == Some(other));
        assert!(Store::open(&old).is_err());
        assert_eq!(fs::read(&source.path)?, initial);
        source.write(&snapshot(true), false)?;
        assert_ne!(fs::read(&source.path)?, initial);
        Ok(())
    }

    #[test]
    fn destination_drafts_and_invalid_recovery_block_preflight() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dest = dir.path();
        let store = Store::open(dest)?.0;
        store.write(&snapshot(false), false)?;
        drop(store);
        assert!(SessionMove::prepare(None, dest, snapshot).is_err());
        let (store, state) = Store::open(dest)?;
        assert!(state == Some(snapshot(false)));
        store.write(&snapshot(true), false)?;
        let draft = host::CustomDraft {
            path: dest.join("image.bin"),
            view_type: "test.image".into(),
            extension: "test.owner".into(),
            backup_id: "private".into(),
            stamp: "unchanged".into(),
            local: false,
        };
        store.update_custom(&[], Some(draft.clone()))?;
        drop(store);
        assert!(SessionMove::prepare(None, dest, snapshot).is_err());
        let store = Store::open(dest)?.0;
        assert!(store.custom_drafts()? == [draft]);
        fs::write(&store.path, "damaged")?;
        drop(store);
        assert!(SessionMove::prepare(None, dest, snapshot).is_err());
        assert_eq!(fs::read_to_string(dest.join("session.json"))?, "damaged");
        Ok(())
    }

    #[test]
    fn drafts_go_along_with_files_that_get_another_name() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?.0;
        let draft = |name: &str, backup: &str| host::CustomDraft {
            path: dir.path().join(name),
            view_type: "test.image".into(),
            extension: "test.owner".into(),
            backup_id: backup.into(),
            stamp: "unchanged".into(),
            local: false,
        };
        for (name, backup) in [("a.bin", "one"), ("b.bin", "two"), ("c.bin", "three")] {
            store.update_custom(&[], Some(draft(name, backup)))?;
        }
        let [a, c] = ["a.bin", "c.bin"].map(|name| dir.path().join(name));
        store.move_custom(|path| (*path == a).then(|| c.clone()))?;
        // The draft of a file that has gone doesn't belong to the new one.
        assert!(store.custom_drafts()? == [draft("b.bin", "two"), draft("c.bin", "one")]);
        store.move_custom(|_| None)?;
        assert_eq!(store.custom_drafts()?.len(), 2);
        Ok(())
    }

    #[test]
    fn transferred_drafts_survive_and_old_writer_cannot_overwrite_reopened_profile() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (old, dest) = (dir.path().join("old"), dir.path().join("new"));
        let source = Arc::new(Store::open(&old)?.0);
        source.write(&snapshot(false), false)?;
        let plan = SessionMove::prepare(Some(&source), &dest, snapshot)?;
        let (next, result) = plan.0.unwrap().install();
        result?;
        assert!(Store::open(&dest).is_err());
        let (reopened, previous) = Store::open(&old)?;
        assert!(previous == Some(snapshot(true)));
        let mut other = snapshot(true);
        other.wrap = false;
        reopened.write(&other, false)?;
        // A queued write may still retain the Arc even after the move.
        source.write(&snapshot(false), false)?;
        assert!(source.update_custom(&[], None).is_err());
        drop(reopened);
        assert!(Store::open(&old)?.1 == Some(other));
        drop(next);
        assert!(Store::open(&dest)?.1 == Some(snapshot(false)));
        Ok(())
    }

    #[test]
    fn failed_install_leaves_previous_recovery_and_allows_new_checkpoint() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (old, dest) = (dir.path().join("old"), dir.path().join("new"));
        let source = Arc::new(Store::open(&old)?.0);
        source.write(&snapshot(false), false)?;
        let plan = SessionMove::prepare(Some(&source), &dest, snapshot)?;
        // Make only the final rename fail, after staging succeeded.
        let blocker = dest.join("session.json");
        fs::create_dir(&blocker)?;
        let (next, result) = plan.0.unwrap().install();
        assert!(result.is_err());
        assert!(Store::open(&old)?.1 == Some(snapshot(false)));
        fs::remove_dir(&blocker)?;
        next.write(&snapshot(false), false)?;
        drop(next);
        assert!(Store::open(&dest)?.1 == Some(snapshot(false)));
        Ok(())
    }
}
