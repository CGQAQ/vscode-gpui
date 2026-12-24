//! Status has no rename identity for unmerged files. Join Git's two raw
//! rename reports at their unique merge base, never by a similar file name
//! or by pairing up adjacent DD, AU and UA entries.
use super::*;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Destination {
    pub path: PathBuf,
    pub blob: Blob,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Rename {
    pub source: PathBuf,
    pub(super) base: Blob,
    pub(super) sides: [Option<Destination>; 2],
    heads: [String; 3],
}

impl Rename {
    pub fn both(&self) -> bool {
        self.sides.iter().all(Option::is_some)
    }

    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        std::iter::once(self.source.as_path())
            .chain(self.sides.iter().flatten().map(|d| d.path.as_path()))
    }

    pub fn primary(&self) -> &Path {
        &self.sides.iter().flatten().next().unwrap().path
    }

    pub fn label(&self, root: &Path) -> String {
        let rel = |p: &Path| {
            p.strip_prefix(root)
                .unwrap_or(p)
                .to_string_lossy()
                .escape_debug()
                .to_string()
        };
        let [left, right] = self.sides.each_ref().map(|s| {
            s.as_ref()
                .map_or_else(|| "Deleted".to_owned(), |d| rel(&d.path))
        });
        format!("{} → {} · {}", rel(&self.source), left, right)
    }

    pub fn detail(&self) -> String {
        let [left, right] = self.sides.each_ref().map(|s| {
            s.as_ref().map_or_else(
                || "Deleted".to_owned(),
                |d| {
                    format!(
                        "{} ({})",
                        d.path.to_string_lossy().escape_debug(),
                        d.blob.mode
                    )
                },
            )
        });
        format!(
            "Original    {}\nCurrent    {left}\nIncoming    {right}",
            self.source.to_string_lossy().escape_debug()
        )
    }

    /// Whether Git still tells the same about these files.
    pub(super) fn check_known(&self, root: &Path) -> Result<()> {
        let repo = Repository::discover(root, Reading::default())?;
        ensure!(
            repo.renames.get(self.primary()).map(Arc::as_ref) == Some(self),
            "Git rename information changed. Review the conflict again."
        );
        Ok(())
    }

    pub(super) fn validate(&self, root: &Path) -> Result<()> {
        self.check_known(root)?;
        self.check_absent(root)?;
        let from = self.source.strip_prefix(root)?;
        if !self.both() {
            ensure!(
                Repository::index_entry(root, from)?.is_none(),
                "The original path is already staged."
            );
        }
        Ok(())
    }

    pub(super) fn check_disk(&self, root: &Path, git_dir: &Path) -> Result<()> {
        self.check_absent(root)?;
        ensure!(
            incoming_head(git_dir)? == self.heads[2],
            "The pending merge changed."
        );
        Ok(())
    }

    fn check_absent(&self, root: &Path) -> Result<()> {
        let from = self.source.strip_prefix(root)?;
        let mut at = root.to_owned();
        for part in from.components() {
            at.push(part);
            match fs::symlink_metadata(&at) {
                Ok(meta) => ensure!(
                    meta.is_dir() && at != self.source,
                    "The original path is no longer absent."
                ),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
}

impl Repository {
    pub(in crate::workbench) fn rename_for(&self, c: &Change) -> Option<&Arc<Rename>> {
        self.renames.get(&c.path).filter(|_| c.conflict)
    }

    pub(in crate::workbench) fn visible_change(&self, c: &Change) -> bool {
        self.rename_for(c).is_none_or(|r| r.primary() == c.path)
    }

    #[cfg(any(test, feature = "smoke"))]
    pub(in crate::workbench) fn grouped_changes(&self) -> bool {
        !self.renames.is_empty()
    }
}

fn oid(bytes: &[u8]) -> Result<String> {
    let id = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    ensure!(
        matches!(id.len(), 40 | 64) && id.iter().all(u8::is_ascii_hexdigit),
        "Expected one commit."
    );
    Ok(std::str::from_utf8(id)?.to_owned())
}

fn incoming_head(dir: &Path) -> Result<String> {
    let file = dir.join("MERGE_HEAD");
    ensure!(
        fs::symlink_metadata(&file)?.is_file(),
        "Expected an active merge."
    );
    let mut bytes = Vec::new();
    File::open(file)?.take(130).read_to_end(&mut bytes)?;
    oid(&bytes)
}

fn heads(root: &Path, head: &str) -> Result<[String; 3]> {
    let dir = output(git(root).args(["rev-parse", "--absolute-git-dir"]), 65536)?;
    let dir = Path::new(std::str::from_utf8(
        dir.strip_suffix(b"\n").context("Invalid Git directory")?,
    )?);
    let incoming = incoming_head(dir)?;
    let current = oid(head.as_bytes())?;
    let base = oid(&output(
        git(root).args(["merge-base", "--all", &current, &incoming]),
        130,
    )?)?;
    Ok([base, current, incoming])
}

type Edges = BTreeMap<PathBuf, (Blob, Option<Destination>)>;

fn edges(root: &Path, base: &str, tip: &str) -> Result<Edges> {
    let raw = output(
        git(root).args([
            "diff-tree",
            "--raw",
            "--no-abbrev",
            "--no-ext-diff",
            "--no-textconv",
            "--no-commit-id",
            "-r",
            "-M",
            "-l256",
            "-z",
            base,
            tip,
            "--",
        ]),
        LIMIT,
    )?;
    let mut edges = Edges::new();
    let mut sources = BTreeMap::<String, usize>::new();
    let mut targets = BTreeMap::<String, usize>::new();
    let mut fields = raw.split(|b| *b == 0).filter(|v| !v.is_empty());
    let path = |bytes: &[u8]| -> Result<PathBuf> {
        let relative = file_path(bytes)?;
        ensure!(relative.to_str().is_some(), "Expected UTF-8 rename paths");
        Ok(root.join(relative))
    };
    while let Some(header) = fields.next() {
        let values = header
            .strip_prefix(b":")
            .context("Bad raw diff")?
            .split(|b| *b == b' ')
            .collect::<Vec<_>>();
        let [old_mode, new_mode, old_id, new_id, status] = values.as_slice() else {
            bail!("Bad raw diff")
        };
        let from = path(fields.next().context("Missing old path")?)?;
        let renaming = status.starts_with(b"R");
        if renaming || *status == b"A" {
            *targets
                .entry(std::str::from_utf8(new_id)?.into())
                .or_default() += 1;
        }
        if !renaming && *status != b"D" {
            continue;
        }
        let old = blob(old_mode, old_id)?.context("Missing old entry")?;
        *sources.entry(old.oid.clone()).or_default() += 1;
        let to = if renaming {
            Some(Destination {
                path: path(fields.next().context("Missing new path")?)?,
                blob: blob(new_mode, new_id)?.context("Missing new entry")?,
            })
        } else {
            None
        };
        ensure!(edges.insert(from, (old, to)).is_none(), "Repeated path");
    }
    // Git can break ties arbitrarily for duplicate sources or copies. Do
    // not treat one such assignment as evidence of a specific move.
    edges.retain(|_, (old, to)| {
        sources.get(&old.oid) == Some(&1)
            && to
                .as_ref()
                .is_none_or(|d| targets.get(&d.blob.oid) == Some(&1))
    });
    Ok(edges)
}

pub(super) fn detect(root: &Path, repo: &Repository) -> Result<BTreeMap<PathBuf, Arc<Rename>>> {
    let heads = heads(root, &repo.head)?;
    let current = edges(root, &heads[0], &heads[1])?;
    let mut incoming = edges(root, &heads[0], &heads[2])?;
    let entries = repo
        .changes
        .iter()
        .filter(|c| c.conflict)
        .map(|c| (&c.path, c.status.as_str()))
        .collect::<BTreeMap<_, _>>();
    let status = |p: &PathBuf| entries.get(p).copied();
    let mut found = BTreeMap::new();
    for (source, (base, left)) in current {
        let Some((other, right)) = incoming.remove(&source) else {
            continue;
        };
        let compatible = match (&left, &right) {
            (Some(l), Some(r)) => {
                status(&source) == Some("DD")
                    && status(&l.path) == Some("AU")
                    && status(&r.path) == Some("UA")
            }
            (Some(l), None) => status(&source).is_none() && status(&l.path) == Some("UD"),
            (None, Some(r)) => status(&source).is_none() && status(&r.path) == Some("DU"),
            _ => false,
        };
        if !compatible || base != other {
            continue;
        }
        let rename = Arc::new(Rename {
            source,
            base,
            sides: [left, right],
            heads: heads.clone(),
        });
        for p in rename.paths() {
            ensure!(
                found.insert(p.to_owned(), rename.clone()).is_none(),
                "Overlapping renames"
            );
        }
    }
    Ok(found)
}
