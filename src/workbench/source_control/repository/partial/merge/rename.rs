//! One Git lock for the three unmerged paths. Keep the chosen destination(s)
//! byte-for-byte. A single discarded file uses the usual rollback path.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Keep {
    Both,
    Current,
    Incoming,
}

struct Candidate {
    snapshot: PartialReview,
    original: disk::Original,
    text: String,
}

pub(in crate::workbench) struct Pair {
    pub group: Arc<Rename>,
    base: PartialReview,
    current: Candidate,
    incoming: Candidate,
    index: Stamp,
}

fn snapshot(root: &Path, path: &Path, expected: &str) -> Result<PartialReview> {
    let relative = path.strip_prefix(root)?;
    let repo = Repository::status(root, &[relative], Reading::default())?;
    let change = repo
        .changes
        .iter()
        .find(|c| c.path == path && c.conflict && c.status == expected)
        .context(STALE)?;
    change.checked_review(root)
}

impl Candidate {
    fn open(snapshot: PartialReview, entry: &Blob) -> Result<Self> {
        let original = disk::Original::read(&snapshot)?;
        let text = snapshot.read_disk()?;
        check_text(&text)?;
        ensure!(
            text == snapshot.read_blob(entry)?,
            "This destination includes changes or converted content. Review and resolve these paths with Git."
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            ensure!(
                (fs::metadata(&snapshot.change.path)?.permissions().mode() & 0o100 != 0)
                    == (entry.mode == "100755"),
                "A destination's executable bit changed."
            );
        }
        Ok(Self {
            snapshot,
            original,
            text,
        })
    }

    fn validate_disk(&self) -> Result<()> {
        ensure!(
            disk::Original::read(&self.snapshot)? == self.original
                && self.snapshot.read_disk()? == self.text,
            STALE
        );
        Ok(())
    }
}

impl Pair {
    pub fn open(root: &Path, group: Arc<Rename>) -> Result<Self> {
        let base = snapshot(root, &group.source, "DD")?;
        let [Some(left), Some(right)] = &group.sides else {
            bail!(STALE)
        };
        let index = stamp(&base.git_dir.join("index"))?;
        let current = Candidate::open(snapshot(root, &left.path, "AU")?, &left.blob)?;
        let incoming = Candidate::open(snapshot(root, &right.path, "UA")?, &right.blob)?;
        let result = Self {
            group,
            base,
            current,
            incoming,
            index,
        };
        result.validate()?;
        Ok(result)
    }

    pub fn root(&self) -> &Path {
        &self.base.root
    }

    pub fn matches(&self, path: &Path, saved: &FileContents) -> bool {
        [&self.current, &self.incoming].iter().any(|c| {
            c.snapshot.change.path == path
                && saved.stamp == c.snapshot.disk
                && saved.original.as_ref() == c.text
        })
    }

    fn target(&self, keep: Keep) -> &Candidate {
        match keep {
            Keep::Current => &self.incoming,
            Keep::Both | Keep::Incoming => &self.current,
        }
    }

    pub fn removed(&self, keep: Keep) -> Option<(&Path, Stamp)> {
        let target = &self.target(keep).snapshot;
        (keep != Keep::Both).then_some((target.change.path.as_path(), target.disk?))
    }

    fn validate_disk(&self) -> Result<()> {
        self.group.check_disk(self.root(), &self.base.git_dir)?;
        self.current.validate_disk()?;
        self.incoming.validate_disk()?;
        // Case folding and Unicode normalization may alias different paths
        // in the index to one working file. Never remove that shared name.
        let left = &self.current.snapshot.change.path;
        let right = &self.incoming.snapshot.change.path;
        ensure!(
            crate::workspace::canonicalize(left)? == *left
                && crate::workspace::canonicalize(right)? == *right,
            "Expected distinct destinations with exact names."
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let (a, b) = (fs::metadata(left)?, fs::metadata(right)?);
            ensure!(
                (a.dev(), a.ino()) != (b.dev(), b.ino()),
                "The destinations share one working file."
            );
        }
        ensure!(
            crate::installed::for_workspace(self.root())? == self.base.identities[0]
                && crate::installed::for_workspace(&self.base.git_dir)? == self.base.identities[1]
                && stamp(&self.base.git_dir.join("index"))? == self.index,
            STALE
        );
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        self.group.validate(self.root())?;
        let [Some(left), Some(right)] = &self.group.sides else {
            bail!(STALE)
        };
        for (i, (snapshot, entry)) in [
            (&self.base, &self.group.base),
            (&self.current.snapshot, &left.blob),
            (&self.incoming.snapshot, &right.blob),
        ]
        .into_iter()
        .enumerate()
        {
            ensure!(
                snapshot == &snapshot.change.checked_review(self.root())?
                    && self.base.identities == snapshot.identities
                    && self.base.git_dir == snapshot.git_dir,
                STALE
            );
            let stages = stages_for(&snapshot.change)?;
            ensure!(
                stages[i].as_ref() == Some(entry) && stages.iter().flatten().count() == 1,
                "Git combined or changed destination content. Resolve these paths manually."
            );
        }
        self.validate_disk()
    }

    pub fn prepare(&self, keep: Keep) -> Result<Update> {
        let target = self.target(keep);
        let mut update = target.snapshot.lock()?;
        self.validate()?;
        let [Some(left), Some(right)] = &self.group.sides else {
            bail!(STALE)
        };
        let edits = [
            (self.base.change.relative()?, None),
            (
                self.current.snapshot.change.relative()?,
                (keep != Keep::Incoming).then_some(&left.blob),
            ),
            (
                self.incoming.snapshot.change.relative()?,
                (keep != Keep::Current).then_some(&right.blob),
            ),
        ];
        let mut input = tempfile::tempfile()?;
        let zero = "0".repeat(self.group.base.oid.len());
        for (p, entry) in edits {
            let path = p.to_str().context(STALE)?;
            #[cfg(windows)]
            let path = path.replace('\\', "/");
            // --index-info requires removing the higher stages first.
            write!(input, "0 {zero}\t{path}\0")?;
            if let Some(entry) = entry {
                write!(input, "{} {}\t{path}\0", entry.mode, entry.oid)?;
            }
        }
        input.rewind()?;
        let mut cmd = local_git(self.root())?;
        cmd.args(["update-index", "-z", "--index-info"])
            .stdin(input);
        update.edit_index_copy(cmd)?;
        for (path, entry) in edits {
            let staged = Repository::read_index_entry(
                git(self.root()).env("GIT_INDEX_FILE", update.lock.as_os_str()),
                path,
            )?;
            ensure!(
                staged.as_ref() == entry,
                "Could not prepare the grouped rename."
            );
        }
        if keep != Keep::Both {
            update.merge = Some(DiskPlan::deletion(target.original.clone()));
            update.disk_before = Some(target.text.clone());
        }
        self.validate()?;
        Ok(update)
    }

    pub fn publish(&self, update: Update) -> Result<()> {
        self.validate_disk()?;
        update.publish()?;
        Ok(())
    }
}
