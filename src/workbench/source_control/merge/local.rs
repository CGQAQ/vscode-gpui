//! Standalone CLI merges never read a repository or stage a result. All
//! paths are fixed at startup and every side is checked again before publish.
mod plan;
use super::*;
use crate::{
    cli::MergePaths,
    document::{Encoding, FileContents, Stamp},
};
use anyhow::{Context as _, Result, ensure};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const LIMIT: usize = 4 * 1024 * 1024;
const STALE: &str = "A merge file or the result directory changed. Reopen the merge.";

struct Snapshot {
    file: FileContents,
    permissions: fs::Permissions,
    identity: PathBuf,
}

fn check_text(raw: &str) -> Result<()> {
    ensure!(
        raw.len() <= LIMIT
            && raw.split_inclusive('\n').take(100_001).count() <= 100_000
            && !raw.contains('\0'),
        "Merge files must be UTF-8 text up to 4 MiB and 100,000 lines."
    );
    if raw.contains('\r') {
        ensure!(
            !raw.replace("\r\n", "").contains(['\r', '\n']),
            "Mixed or unsupported line endings."
        );
    }
    Ok(())
}

fn parent_id(path: &Path) -> Result<PathBuf> {
    let parent = path.parent().context("Missing parent directory")?;
    ensure!(workspace::canonicalize(parent)? == parent, STALE);
    crate::installed::for_workspace(parent)
}

impl Snapshot {
    fn read(path: &Path) -> Result<Self> {
        let identity = parent_id(path)?;
        let file = workspace::operations::open_config(path.parent().unwrap(), path)?;
        let meta = file.metadata()?;
        let stamp = Stamp::new(&meta).context("Missing file timestamp")?;
        let mut raw = String::new();
        file.take(LIMIT as u64 + 1).read_to_string(&mut raw)?;
        check_text(&raw)?;
        ensure!(Stamp::read(path) == Some(stamp), STALE);
        Ok(Self {
            file: FileContents::from_disk(raw, Encoding::Utf8, Some(stamp)),
            permissions: meta.permissions(),
            identity,
        })
    }

    fn target(path: &Path) -> Result<Option<Self>> {
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            meta => {
                ensure!(
                    !meta?.permissions().readonly() && local_history::single_file(path),
                    "RESULT must be a writable, unlinked regular file."
                );
                Self::read(path).map(Some)
            }
        }
    }

    fn same(&self, other: &Self) -> bool {
        self.identity == other.identity
            && self.permissions == other.permissions
            && self.file.stamp == other.file.stamp
            && self.file.same_bytes(&other.file)
    }
}

pub(super) struct Local {
    paths: MergePaths,
    sources: [Snapshot; 3],
    destination: Option<Snapshot>,
    parent: PathBuf,
}

impl Local {
    pub(super) fn open(paths: MergePaths) -> Result<(Self, Vec<Pane>, FileContents)> {
        let source = |path: &Path| {
            Snapshot::read(path).with_context(|| format!("Cannot read {}", path.display()))
        };
        let sources = [
            source(&paths.current)?,
            source(&paths.incoming)?,
            source(&paths.base)?,
        ];
        let parent = parent_id(&paths.result)?;
        let destination = Snapshot::target(&paths.result)?;
        let [current, incoming, base] = sources
            .each_ref()
            .map(|snapshot| snapshot.file.text.as_ref());
        let views = panes(
            Some(base.to_owned()),
            current.to_owned(),
            incoming.to_owned(),
        );
        let merged = plan::merge(base, current, incoming, &views);
        check_text(&merged)?;
        let style = &destination.as_ref().unwrap_or(&sources[0]).file;
        let raw = document::serialized(&merged, style, style.crlf, style.format());
        let mut draft = FileContents::from_disk(raw, Encoding::Utf8, None);
        draft.crlf = style.crlf;
        Ok((
            Self {
                paths,
                sources,
                destination,
                parent,
            },
            views,
            draft,
        ))
    }
    pub(super) fn path(&self) -> &Path {
        &self.paths.result
    }
    pub(super) fn original(&self) -> Option<&str> {
        self.destination.as_ref().map(|d| d.file.original.as_ref())
    }
    pub(super) fn inputs(&self) -> [&Path; 3] {
        [&self.paths.current, &self.paths.incoming, &self.paths.base]
    }
    pub(super) fn input_matches(&self, path: &Path, doc: &Document) -> bool {
        self.inputs()
            .iter()
            .zip(&self.sources)
            .all(|(input, source)| *input != path || doc.saved.same_bytes(&source.file))
    }

    // A generated marker line needs its own LF even when the original
    // side ends without one. Strip that delimiter only for the final block.
    pub(super) fn accept(
        &self,
        block: &markers::Conflict,
        text: &str,
        current: bool,
        incoming: bool,
    ) -> String {
        let mut result = block.apply(text, current, incoming);
        if block.full.end == text.len()
            && text.ends_with(">>>>>>> Incoming")
            && result.len() > block.full.start
        {
            let selected = if incoming && !text.ends_with("=======\n>>>>>>> Incoming") {
                1
            } else {
                0
            };
            if !self.sources[selected].file.text.ends_with('\n') && result.ends_with('\n') {
                result.pop();
            }
        }
        result
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.parent == parent_id(self.path())?, STALE);
        for (path, source) in self.inputs().into_iter().zip(&self.sources) {
            ensure!(source.same(&Snapshot::read(path)?), STALE);
        }
        let live = Snapshot::target(self.path())?;
        ensure!(
            match (&self.destination, &live) {
                (None, None) => true,
                (Some(old), Some(new)) => old.same(new),
                _ => false,
            },
            STALE
        );
        Ok(())
    }

    pub(super) fn prepare(&self, text: &str) -> Result<Pending> {
        ensure!(
            !text.contains('\r') && markers::parse(text, 7)?.is_empty(),
            "Resolve all conflict markers first."
        );
        check_text(text)?;
        self.validate()?;
        let style = &self.destination.as_ref().unwrap_or(&self.sources[0]).file;
        let raw = document::serialized(text, style, style.crlf, style.format());
        check_text(&raw)?;
        let mut temp = NamedTempFile::new_in(self.path().parent().unwrap())?;
        temp.write_all(&document::checked_bytes(&raw, style.format())?)?;
        if let Some(old) = &self.destination {
            temp.as_file().set_permissions(old.permissions.clone())?;
        }
        temp.as_file().sync_all()?;
        let meta = temp.as_file().metadata()?;
        let stamp = Stamp::new(&meta).context("Missing draft timestamp")?;
        let saved = FileContents::from_disk(raw, Encoding::Utf8, Some(stamp));
        Ok(Pending {
            temp,
            saved,
            permissions: meta.permissions(),
        })
    }

    pub(super) fn publish(&self, update: Pending) -> Result<(Option<FileContents>, FileContents)> {
        self.validate()?;
        let path = self.path();
        let Pending {
            temp,
            saved,
            permissions,
        } = update;
        // The staged file lives in the output directory during the handoff
        // to the window. Reopen by identity and check the reviewed bytes too.
        let draft = temp.reopen()?;
        let metadata = draft.metadata()?;
        ensure!(
            local_history::single_file(temp.path())
                && metadata.permissions() == permissions
                && Stamp::new(&metadata) == saved.stamp,
            STALE
        );
        let mut raw = String::new();
        draft.take(LIMIT as u64 + 1).read_to_string(&mut raw)?;
        ensure!(
            raw == saved.original.as_ref() && Stamp::read(temp.path()) == saved.stamp,
            STALE
        );
        if self.destination.is_some() {
            temp.persist(path)?;
        } else {
            temp.persist_noclobber(path)?;
        }
        Ok((self.destination.as_ref().map(|s| s.file.clone()), saved))
    }
}

pub(super) struct Pending {
    temp: NamedTempFile,
    saved: FileContents,
    permissions: fs::Permissions,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Result<(tempfile::TempDir, MergePaths)> {
        let tmp = tempfile::tempdir()?;
        let root = workspace::canonicalize(tmp.path())?;
        let paths = MergePaths {
            current: root.join("my local.txt"),
            incoming: root.join("incoming.txt"),
            base: root.join("base.txt"),
            result: root.join("reviewed result.txt"),
        };
        fs::write(&paths.current, "left\n")?;
        fs::write(&paths.incoming, "right\n")?;
        fs::write(&paths.base, "base\n")?;
        Ok((tmp, paths))
    }

    #[test]
    fn cancellation_conflicts_and_explicit_commit_preserve_the_target_style_and_inputs()
    -> Result<()> {
        let (_tmp, paths) = fixture()?;
        let initial = "\u{feff}previous\r\n";
        fs::write(&paths.result, initial)?;
        let (review, views, draft) = Local::open(paths)?;
        assert_eq!(views.len(), 3);
        assert!(draft.bom && draft.crlf);
        assert!(review.prepare(&draft.text).is_err());
        drop(review.prepare("manual edit\n")?);
        assert_eq!(fs::read_to_string(review.path())?, initial);
        let patch = review.prepare("resolved\nresult\n")?;
        let (before, after) = review.publish(patch)?;
        assert_eq!(before.unwrap().original.as_ref(), initial);
        assert_eq!(after.original.as_ref(), "\u{feff}resolved\r\nresult\r\n");
        assert_eq!(fs::read_to_string(review.path())?, after.original.as_ref());
        for (path, text) in review
            .inputs()
            .into_iter()
            .zip(["left\n", "right\n", "base\n"])
        {
            assert_eq!(fs::read_to_string(path)?, text);
        }
        Ok(())
    }

    #[test]
    fn auto_merge_can_create_a_new_result_without_git_or_a_final_newline() -> Result<()> {
        let (_tmp, paths) = fixture()?;
        fs::write(&paths.current, "\u{feff}first\r\nlast")?;
        fs::write(&paths.incoming, "before\nend")?;
        fs::write(&paths.base, "before\nlast")?;
        let (review, _, draft) = Local::open(paths)?;
        assert_eq!(draft.text.as_ref(), "first\nend");
        let patch = review.prepare(&draft.text)?;
        assert!(!review.path().exists());
        let (before, _) = review.publish(patch)?;
        assert!(before.is_none());
        assert_eq!(fs::read_to_string(review.path())?, "\u{feff}first\r\nend");
        Ok(())
    }

    #[test]
    fn conflict_choices_keep_present_and_missing_final_newlines() -> Result<()> {
        for (left, right) in [
            ("one", "two\n"),
            ("one\n", "two"),
            ("one", "two"),
            ("", "two"),
            ("one", ""),
        ] {
            let (_tmp, paths) = fixture()?;
            fs::write(&paths.current, left)?;
            fs::write(&paths.incoming, right)?;
            let (review, _, draft) = Local::open(paths)?;
            let blocks = markers::parse(&draft.text, 7)?;
            assert_eq!(blocks.len(), 1);
            assert_eq!(review.accept(&blocks[0], &draft.text, true, false), left);
            assert_eq!(review.accept(&blocks[0], &draft.text, false, true), right);
        }
        Ok(())
    }

    #[test]
    fn changed_or_linked_drafts_never_replace_the_result() -> Result<()> {
        let (_tmp, paths) = fixture()?;
        fs::write(&paths.result, "original")?;
        let (review, _, _) = Local::open(paths)?;
        let pending = review.prepare("reviewed")?;
        fs::write(pending.temp.path(), "modified")?;
        assert!(review.publish(pending).is_err());
        let pending = review.prepare("reviewed")?;
        fs::hard_link(pending.temp.path(), review.path().with_extension("link"))?;
        assert!(review.publish(pending).is_err());
        assert_eq!(fs::read_to_string(review.path())?, "original");
        Ok(())
    }

    #[test]
    fn stale_inputs_or_results_never_publish_even_after_preparation() -> Result<()> {
        for side in 0..5 {
            let (_tmp, paths) = fixture()?;
            if side != 4 {
                fs::write(&paths.result, "before")?;
            }
            let (review, _, _) = Local::open(paths)?;
            let prepared = review.prepare("draft\n")?;
            let changed = review.inputs().get(side).copied().unwrap_or(review.path());
            fs::write(changed, "external edit")?;
            assert!(review.publish(prepared).is_err());
            assert!(review.prepare("draft\n").is_err());
            assert_eq!(
                fs::read_to_string(review.path())?,
                if side < 3 { "before" } else { "external edit" }
            );
        }
        Ok(())
    }

    #[test]
    fn binary_invalid_encoded_oversized_and_aliased_files_are_rejected() -> Result<()> {
        for invalid in [&b"a\0b"[..], b"\xff", b"\r\n\n"] {
            let (_tmp, paths) = fixture()?;
            fs::write(&paths.current, invalid)?;
            assert!(Local::open(paths).is_err());
        }
        assert!(check_text(&"a".repeat(LIMIT + 1)).is_err());
        assert!(check_text(&"x\n".repeat(100_001)).is_err());
        let (_tmp, paths) = fixture()?;
        fs::hard_link(&paths.current, &paths.result)?;
        assert!(Local::open(paths).is_err());
        Ok(())
    }
}
