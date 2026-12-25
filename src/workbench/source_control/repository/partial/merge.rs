//! Conflict stages are not ordinary index entries. Bind completion to all
//! three object ids, the branch, worktree, file and original working bytes.
use super::*;
mod disk;
mod draft;
pub(in crate::workbench) mod rename;
pub(in crate::workbench) mod settle;
use super::super::renames::Rename;
pub(super) use disk::{DiskPlan, publish_creation, publish_delete};
pub(in crate::workbench) use draft::Draft;
#[cfg(any(test, feature = "smoke"))]
pub(in crate::workbench) mod fixture;
pub(in crate::workbench) mod markers;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub(in crate::workbench) enum Side {
    Current,
    Incoming,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::workbench) enum Resolution {
    Delete,
    Keep { executable: bool },
}

pub(in crate::workbench) struct MergeReview {
    snapshot: PartialReview,
    stages: [Option<Blob>; 3],
    disk: String,
    original: disk::Original,
    pub marker_size: usize,
    pub rename: Option<Arc<Rename>>,
}

fn stages_for(change: &Change) -> Result<[Option<Blob>; 3]> {
    let path = change.relative()?;
    let repo = &change.repo;
    let raw = output(
        git(repo)
            .args(["ls-files", "--unmerged", "-z", "--"])
            .file(path),
        65536,
    )?;
    let mut stages = [None, None, None];
    for record in raw.split(|&b| b == 0).filter(|r| !r.is_empty()) {
        let tab = record.iter().position(|&b| b == b'\t').context(STALE)?;
        ensure!(file_path(&record[tab + 1..])? == path, STALE);
        let fields = record[..tab].split(|&b| b == b' ').collect::<Vec<_>>();
        ensure!(fields.len() == 3, STALE);
        let stage = match fields[2] {
            b"1" => 0,
            b"2" => 1,
            b"3" => 2,
            _ => bail!(STALE),
        };
        ensure!(stages[stage].is_none(), STALE);
        stages[stage] = blob(fields[0], fields[1])?;
    }
    Ok(stages)
}

fn unmerged(change: &Change) -> Result<([Option<Blob>; 3], usize)> {
    let stages = stages_for(change)?;
    let path = change.relative()?;
    let repo = &change.repo;
    let shape = stages.each_ref().map(Option::is_some);
    ensure!(
        matches!(
            (change.status.as_str(), shape),
            ("UU", [true, true, true])
                | ("AA", [false, true, true])
                | ("DU", [true, false, true])
                | ("UD", [true, true, false])
        ) && stages
            .iter()
            .flatten()
            .all(|entry| matches!(entry.mode.as_str(), "100644" | "100755")),
        "This is a link or no regular file. Stage it, or delete it and stage that."
    );
    let attr = output(
        git(repo)
            .args(["check-attr", "-z", "conflict-marker-size", "--"])
            .file(path),
        65536,
    )?;
    let value = attr.split(|&b| b == 0).nth(2).context(STALE)?;
    let size = match value {
        b"unspecified" | b"unset" => 7,
        _ => std::str::from_utf8(value)?.parse::<usize>()?,
    };
    ensure!(
        (3..=1024).contains(&size),
        "Unsupported conflict marker size."
    );
    Ok((stages, size))
}

/// Every text of a merge can have this many bytes, and so many lines.
pub(in crate::workbench) const MOST: usize = LIMIT;
const LINES: usize = 300_000;

pub(in crate::workbench) fn check_text(text: &str) -> Result<()> {
    ensure!(
        text.len() <= MOST
            && !text.contains('\0')
            && text.split_inclusive('\n').nth(LINES).is_none(),
        "A merge needs UTF-8 text up to 16 MiB and 300,000 lines."
    );
    Ok(())
}

impl MergeReview {
    #[cfg(test)]
    pub(in crate::workbench) fn open(change: &Change, root: &Path) -> Result<Self> {
        Self::open_file(change, root, None)
    }

    pub(in crate::workbench) fn open_file(
        change: &Change,
        root: &Path,
        rename: Option<Arc<Rename>>,
    ) -> Result<Self> {
        if let Some(group) = &rename {
            ensure!(!group.both() && group.primary() == change.path, STALE);
            group.validate(root)?;
        }
        ensure!(change.conflict, "Open a conflicted file first.");
        ensure!(
            change.path.to_str().is_some(),
            "Review requires a UTF-8 path."
        );
        let snapshot = change.checked_review(root)?;
        let (stages, marker_size) = unmerged(change)?;
        if let Some(group) = &rename {
            let [current, incoming] = group.sides.each_ref().map(|d| d.as_ref().map(|d| &d.blob));
            ensure!(
                stages.each_ref().map(Option::as_ref) == [Some(&group.base), current, incoming],
                STALE
            );
        }
        let original = disk::Original::read(&snapshot)?;
        let disk = if snapshot.disk.is_some() {
            snapshot.read_disk()?
        } else {
            // A user may have already removed the surviving copy in a
            // modify/delete conflict. Keep the editable fallback distinct
            // from a zero-byte file and never recreate it without consent.
            ensure!(matches!(change.status.as_str(), "DU" | "UD"), STALE);
            snapshot.read_blob(stages[1].as_ref().or(stages[2].as_ref()).context(STALE)?)?
        };
        check_text(&disk)?;
        if disk.contains('\r') {
            ensure!(
                !disk.replace("\r\n", "").contains(['\r', '\n']),
                "The file mixes line endings. Edit the file itself and stage it."
            );
        }
        Ok(Self {
            snapshot,
            stages,
            disk,
            original,
            marker_size,
            rename,
        })
    }

    pub fn root(&self) -> &Path {
        &self.snapshot.root
    }
    pub fn path(&self) -> &Path {
        &self.snapshot.change.path
    }
    pub fn original(&self) -> &str {
        &self.disk
    }

    pub fn stamp(&self) -> Option<Stamp> {
        self.snapshot.disk
    }

    /// While commits are moved, "current" is the branch they move to.
    pub fn rebasing(&self) -> bool {
        let running = |name| files::is_dir(self.snapshot.git_dir.join(name));
        running("rebase-merge") || running("rebase-apply")
    }

    /// The commit of a side and its branches, if Git knows them.
    pub fn commit(&self, side: Side) -> Option<String> {
        let name = match side {
            Side::Current => "HEAD",
            Side::Incoming if self.rebasing() => "REBASE_HEAD",
            Side::Incoming => "MERGE_HEAD",
        };
        let mut log = git(&self.snapshot.change.repo);
        log.args(["log", "-1", "--abbrev=7", "--format=%h%x00%D", name, "--"]);
        let text = String::from_utf8(output(&mut log, 65536).ok()?).ok()?;
        let (hash, names) = text.trim_end().split_once('\0')?;
        let names = names.strip_prefix("HEAD -> ").unwrap_or(names);
        let names = names.strip_prefix("HEAD").unwrap_or(names);
        let names = names.trim_start_matches(", ");
        Some(match names {
            "" => hash.to_owned(),
            names => format!("{hash} • {names}"),
        })
    }

    /// Whether the other side was put away with `git stash`.
    pub fn is_stash(&self) -> bool {
        let marker = ">".repeat(self.marker_size);
        let labels = |line: &str| Some(line.strip_prefix(&marker)?.trim() == "Stashed changes");
        self.disk.lines().find_map(labels) == Some(true)
    }

    pub fn deleted(&self) -> Option<Side> {
        if self.stages[1].is_none() {
            Some(Side::Current)
        } else if self.stages[2].is_none() {
            Some(Side::Incoming)
        } else {
            None
        }
    }

    fn entry(&self, side: Side) -> Option<&Blob> {
        self.stages[if side == Side::Current { 1 } else { 2 }].as_ref()
    }

    pub fn side(&self, side: Side) -> Resolution {
        match self.entry(side) {
            Some(blob) => Resolution::Keep {
                executable: blob.mode == "100755",
            },
            None => Resolution::Delete,
        }
    }

    pub fn needs_choice(&self) -> bool {
        self.side(Side::Current) != self.side(Side::Incoming)
    }

    pub fn resolve(&self, side: Option<Side>) -> Option<Resolution> {
        match side {
            None if self.needs_choice() => None,
            _ => Some(self.side(side.unwrap_or(Side::Current))),
        }
    }

    pub fn inputs(&self) -> Result<[Option<String>; 3]> {
        let mut inputs = [None, None, None];
        for (out, stage) in inputs.iter_mut().zip(&self.stages) {
            if let Some(blob) = stage {
                let raw = self.snapshot.read_blob(blob)?;
                check_text(&raw)?;
                *out = Some(raw);
            }
        }
        Ok(inputs)
    }

    fn validate(&self) -> Result<()> {
        let snap = &self.snapshot;
        if let Some(group) = &self.rename {
            group.validate(self.root())?;
        }
        let (live, size) = unmerged(&snap.change)?;
        ensure!(
            self.stages == live
                && self.marker_size == size
                && snap == &snap.change.checked_review(self.root())?
                && self.original == disk::Original::read(snap)?
                && (snap.disk.is_none() || self.disk == snap.read_disk()?),
            STALE
        );
        Ok(())
    }

    #[cfg(test)]
    fn prepare(&self, text: &str) -> Result<Update> {
        self.prepare_choice(text, None)
    }

    /// The text with the line ends of the file.
    fn styled(&self, text: &str) -> Result<String> {
        ensure!(
            !text.contains('\r'),
            "Use normalized text in the editable result."
        );
        check_text(text)?;
        let mut result = if self.disk.contains("\r\n") {
            text.replace('\n', "\r\n")
        } else {
            text.to_owned()
        };
        if self.disk.starts_with('\u{feff}') && !result.starts_with('\u{feff}') {
            result.insert(0, '\u{feff}');
        }
        check_text(&result)?;
        Ok(result)
    }

    pub fn prepare_choice(&self, text: &str, side: Option<Side>) -> Result<Update> {
        let choice = self
            .resolve(side)
            .context("Choose how to resolve this file first.")?;
        let result = self.styled(text)?;
        if choice == Resolution::Delete {
            ensure!(
                result == self.disk,
                "Undo or save the edited draft before deleting this file."
            );
        } else {
            ensure!(
                markers::count(text, self.marker_size)? == 0,
                "Resolve all remaining conflict markers before completing the merge."
            );
        }
        self.validate()?;
        let mut update = self.snapshot.lock()?;
        self.validate()?;
        let mode = match choice {
            Resolution::Delete => {
                update.edit_index(None)?;
                None
            }
            Resolution::Keep { .. } => {
                let entry = self.entry(side.unwrap_or(Side::Current)).context(STALE)?;
                update.write_index(entry, &result, IndexInput::MergeResult)?;
                Some(entry.mode.as_bytes())
            }
        };
        let change = &self.snapshot.change;
        let check = output(
            git(&change.repo)
                .env("GIT_INDEX_FILE", update.lock.path())
                .args(["ls-files", "--stage", "-z", "--"])
                .file(change.relative()?),
            65536,
        )?;
        if let Some(mode) = mode {
            let record = check.strip_suffix(b"\0").context(STALE)?;
            let tab = record.iter().position(|&b| b == b'\t').context(STALE)?;
            ensure!(
                record[..tab].starts_with(mode)
                    && record[..tab].ends_with(b" 0")
                    && file_path(&record[tab + 1..])? == change.relative()?,
                "Could not resolve this index entry."
            );
        } else {
            ensure!(check.is_empty(), "Could not stage the deletion.");
        }
        self.plan_disk(&mut update, result, choice)?;
        self.validate()?;
        Ok(update)
    }
}
