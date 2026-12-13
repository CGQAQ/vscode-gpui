//! Conflict stages are not ordinary index entries. Bind completion to all
//! three object ids, the branch, worktree, file and original working bytes.
use super::*;
#[cfg(any(test, feature = "smoke"))]
pub(in crate::workbench) mod fixture;
pub(in crate::workbench) mod markers;
#[cfg(test)]
mod tests;

pub(in crate::workbench) struct MergeReview {
    snapshot: PartialReview,
    stages: [Option<Blob>; 3],
    disk: String,
    pub marker_size: usize,
}

fn unmerged(change: &Change) -> Result<([Option<Blob>; 3], usize)> {
    let path = change.relative()?;
    let repo = &change.repo;
    let raw = output(
        git(repo)
            .args(["ls-files", "--unmerged", "-z", "--"])
            .arg(path),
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
    ensure!(
        stages[1].is_some()
            && stages[2].is_some()
            && stages[1].as_ref().map(|b| &b.mode) == stages[2].as_ref().map(|b| &b.mode),
        "Use Git directly for delete, rename or file mode conflicts."
    );
    let attr = output(
        git(repo)
            .args(["check-attr", "-z", "conflict-marker-size", "--"])
            .arg(path),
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

fn check_text(text: &str) -> Result<()> {
    ensure!(
        text.len() <= 4 * 1024 * 1024
            && !text.contains('\0')
            && text.split_inclusive('\n').take(100_001).count() <= 100_000,
        "Merge review requires UTF-8 text up to 4 MiB and 100,000 lines."
    );
    Ok(())
}

impl MergeReview {
    pub(in crate::workbench) fn open(change: &Change, root: &Path) -> Result<Self> {
        ensure!(change.conflict, "Open a conflicted file first.");
        let snapshot = change.checked_review(root)?;
        let (stages, marker_size) = unmerged(change)?;
        let disk = snapshot.read_disk()?;
        check_text(&disk)?;
        if disk.contains('\r') {
            ensure!(
                !disk.replace("\r\n", "").contains(['\r', '\n']),
                "Use Git directly for conflicts with mixed line endings."
            );
        }
        Ok(Self {
            snapshot,
            stages,
            disk,
            marker_size,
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
        let (live, size) = unmerged(&snap.change)?;
        ensure!(
            self.stages == live
                && self.marker_size == size
                && snap == &snap.change.checked_review(self.root())?
                && self.disk == snap.read_disk()?,
            STALE
        );
        Ok(())
    }

    pub fn prepare(&self, text: &str) -> Result<Update> {
        ensure!(
            !text.contains('\r'),
            "Use normalized text in the editable result."
        );
        check_text(text)?;
        ensure!(
            markers::parse(text, self.marker_size)?.is_empty(),
            "Resolve all remaining conflict markers before completing the merge."
        );
        let mut result = if self.disk.contains("\r\n") {
            text.replace('\n', "\r\n")
        } else {
            text.to_owned()
        };
        if self.disk.starts_with('\u{feff}') && !result.starts_with('\u{feff}') {
            result.insert(0, '\u{feff}');
        }
        check_text(&result)?;
        self.validate()?;
        let mut update = self.snapshot.lock()?;
        self.validate()?;
        let current = self.stages[1].as_ref().context(STALE)?;
        update.write_index(current, &result, IndexInput::MergeResult)?;
        let change = &self.snapshot.change;
        let check = output(
            git(&change.repo)
                .env("GIT_INDEX_FILE", update.lock.as_os_str())
                .args(["ls-files", "--stage", "-z", "--"])
                .arg(change.relative()?),
            65536,
        )?;
        let record = check.strip_suffix(b"\0").context(STALE)?;
        let tab = record.iter().position(|&b| b == b'\t').context(STALE)?;
        ensure!(
            record[..tab].ends_with(b" 0")
                && file_path(&record[tab + 1..])? == change.relative()?,
            "Could not resolve this index entry."
        );
        if self.disk != result {
            update.rollback = Some(self.snapshot.temp_file(&self.disk)?);
            update.replacement = Some((self.snapshot.temp_file(&result)?, result));
        }
        update.disk_before = Some(self.disk.clone());
        self.validate()?;
        Ok(update)
    }
}
