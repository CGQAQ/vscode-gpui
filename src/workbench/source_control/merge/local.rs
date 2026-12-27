//! Standalone CLI merges never read a repository or stage a result. All
//! paths are fixed at startup and every side is checked again before publish.
use super::{repository::partial::merge as review, *};
use crate::{
    cli::MergePaths,
    disk,
    document::{Encoding, FileContents, Stamp},
    remote,
};
use anyhow::{Context as _, Result, ensure};
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const STALE: &str = "A merge file or the result directory changed. Reopen the merge.";

struct Snapshot {
    file: FileContents,
    /// Missing on another computer. The server keeps them.
    permissions: Option<fs::Permissions>,
    identity: PathBuf,
}

fn check_text(raw: &str) -> Result<()> {
    review::check_text(raw)?;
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
    if remote::is(path) {
        return Ok(parent.to_owned());
    }
    ensure!(workspace::canonicalize(parent)? == parent, STALE);
    crate::installed::for_workspace(parent)
}

impl Snapshot {
    fn read(path: &Path) -> Result<Self> {
        let identity = parent_id(path)?;
        if remote::is(path) {
            let file = disk::fetch(path, review::MOST as u64)?;
            let bytes = file.bytes.context("Expected a smaller regular file")?;
            let raw = String::from_utf8(bytes)?;
            check_text(&raw)?;
            let stamp = Stamp::there(&file.meta);
            return Ok(Self {
                file: FileContents::from_disk(raw, Encoding::Utf8, stamp),
                permissions: None,
                identity,
            });
        }
        let file = workspace::operations::open_config(path.parent().unwrap(), path)?;
        let meta = file.metadata()?;
        let stamp = Stamp::new(&meta).context("Missing file timestamp")?;
        let mut raw = String::new();
        file.take(review::MOST as u64 + 1)
            .read_to_string(&mut raw)?;
        check_text(&raw)?;
        ensure!(Stamp::read(path) == Some(stamp), STALE);
        Ok(Self {
            file: FileContents::from_disk(raw, Encoding::Utf8, Some(stamp)),
            permissions: Some(meta.permissions()),
            identity,
        })
    }

    fn target(path: &Path) -> Result<Option<Self>> {
        if remote::is(path) {
            return match disk::now(async { Ok(disk::look(path).await) })? {
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
                _ => Self::read(path).map(Some),
            };
        }
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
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
    pub(super) fn open(paths: MergePaths, advanced: bool) -> Result<(Self, Start)> {
        let source = |path: &Path| {
            Snapshot::read(path)
                .with_context(|| format!("Cannot read {}", workspace::full_label(path)))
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
        let model = Model::with(base.into(), [current.into(), incoming.into()], advanced);
        check_text(model.result.raw())?;
        let style = &destination.as_ref().unwrap_or(&sources[0]).file;
        let draft = draft(model.result.raw(), style);
        let mut titles = [&paths.current, &paths.incoming].map(|path| name(path));
        if titles[0] == titles[1] {
            titles = ["Current".into(), "Incoming".into()];
        }
        let start = Start {
            model,
            draft,
            sides: [Side::Current, Side::Incoming],
            titles,
            details: Default::default(),
        };
        let review = Self {
            paths,
            sources,
            destination,
            parent,
        };
        Ok((review, start))
    }
    pub(super) fn path(&self) -> &Path {
        &self.paths.result
    }
    /// The base and what is on the left and on the right.
    pub(super) fn sources(&self) -> [&Path; 3] {
        let paths = &self.paths;
        [&paths.base, &paths.current, &paths.incoming].map(PathBuf::as_path)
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
            !text.contains('\r') && markers::count(text, 7)? == 0,
            "Resolve all conflict markers first."
        );
        check_text(text)?;
        self.validate()?;
        let style = &self.destination.as_ref().unwrap_or(&self.sources[0]).file;
        let raw = document::serialized(text, style, style.crlf, style.format());
        check_text(&raw)?;
        let folder = self.path().parent().unwrap();
        let bytes = document::checked_bytes(&raw, style.format())?;
        if remote::is(folder) {
            // The other computer only gets the text of a finished merge.
            let draft = Draft::There(bytes.into_owned());
            let saved = FileContents::from_disk(raw, Encoding::Utf8, None);
            return Ok(Pending { draft, saved });
        }
        let mut temp = match self.destination {
            Some(_) => NamedTempFile::new_in(folder)?,
            None => document::unnamed(folder)?,
        };
        temp.write_all(&bytes)?;
        let old = self.destination.as_ref();
        if let Some(permissions) = old.and_then(|old| old.permissions.clone()) {
            temp.as_file().set_permissions(permissions)?;
        }
        temp.as_file().sync_all()?;
        let meta = temp.as_file().metadata()?;
        let stamp = Stamp::new(&meta).context("Missing draft timestamp")?;
        let saved = FileContents::from_disk(raw, Encoding::Utf8, Some(stamp));
        let draft = Draft::Here(temp, meta.permissions());
        Ok(Pending { draft, saved })
    }

    /// The same as at the end of `publish`, over there.
    fn publish_there(&self, bytes: &[u8]) -> Result<Stamp> {
        let path = self.path();
        let meta = disk::now(async {
            let Some(old) = &self.destination else {
                disk::there::create(path, Some(bytes)).await?;
                return Ok(disk::look(path).await?);
            };
            let old = &old.file;
            let before = document::checked_bytes(&old.original, old.format())?;
            let replace = Default::default();
            disk::there::save(path, bytes, old.stamp, &before, replace).await
        })?;
        Stamp::there(&meta).context("Missing file timestamp")
    }

    pub(super) fn publish(&self, update: Pending) -> Result<(Option<FileContents>, FileContents)> {
        self.validate()?;
        let path = self.path();
        let Pending { draft, mut saved } = update;
        let before = self.destination.as_ref().map(|old| old.file.clone());
        let (temp, permissions) = match draft {
            Draft::Here(temp, permissions) => (temp, permissions),
            Draft::There(bytes) => {
                saved.stamp = Some(self.publish_there(&bytes)?);
                return Ok((before, saved));
            }
        };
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
        draft
            .take(review::MOST as u64 + 1)
            .read_to_string(&mut raw)?;
        ensure!(
            raw == saved.original.as_ref() && Stamp::read(temp.path()) == saved.stamp,
            STALE
        );
        if self.destination.is_some() {
            crate::long_path::persist(temp, path)?;
        } else {
            crate::long_path::persist_new(temp, path)?;
        }
        Ok((before, saved))
    }
}

/// Where the text waits.
enum Draft {
    Here(NamedTempFile, fs::Permissions),
    There(Vec<u8>),
}

pub(super) struct Pending {
    draft: Draft,
    saved: FileContents,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft_of(pending: &Pending) -> &Path {
        match &pending.draft {
            Draft::Here(temp, _) => temp.path(),
            Draft::There(_) => panic!("on another computer"),
        }
    }

    #[test]
    fn files_of_another_computer_merge_and_stay_there() -> Result<()> {
        let place = "test+merge";
        let files = [
            ("/a/local.txt", "one\r\nleft\r\n"),
            ("/a/other.txt", "one\nright\n"),
            ("/a/base.txt", "one\nbase\n"),
            ("/a/result.txt", "\u{feff}before\r\n"),
        ];
        let computer = remote::fake::Fake::computer(place, &files);
        let at = |path| remote::path(place, path).unwrap();
        let paths = |result| MergePaths {
            current: at("/a/local.txt"),
            incoming: at("/a/other.txt"),
            base: at("/a/base.txt"),
            result: at(result),
        };
        let text = |path: &str| {
            let files = computer.files.lock().unwrap();
            files
                .get(path)
                .map(|bytes| String::from_utf8(bytes.clone().unwrap()).unwrap())
        };
        let (review, start) = Local::open(paths("/a/result.txt"), true)?;
        assert_eq!(start.model.open_count(), 1);
        assert_eq!(start.titles, ["local.txt", "other.txt"]);
        let (before, after) = review.publish(review.prepare("one\nboth\n")?)?;
        assert_eq!(before.unwrap().original.as_ref(), files[3].1);
        assert!(after.stamp.is_some());
        let merged = "\u{feff}one\r\nboth\r\n";
        assert_eq!(text("/a/result.txt").unwrap(), merged);

        // A new file gets the line ends of the first one.
        let (review, _) = Local::open(paths("/a/new.txt"), true)?;
        let pending = review.prepare("one\nleft\n")?;
        assert!(text("/a/new.txt").is_none());
        assert!(review.publish(pending)?.0.is_none());
        assert_eq!(text("/a/new.txt").unwrap(), files[0].1);

        // Somebody has changed a side meanwhile.
        let (review, _) = Local::open(paths("/a/result.txt"), true)?;
        let pending = review.prepare("late\n")?;
        let changed = Some(b"one\nchanged\n".to_vec());
        let mut all = computer.files.lock().unwrap();
        all.insert("/a/other.txt".into(), changed);
        drop(all);
        assert!(review.publish(pending).is_err());
        assert_eq!(text("/a/result.txt").unwrap(), merged);
        Ok(())
    }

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
        let (review, Start { model, draft, .. }) = Local::open(paths, true)?;
        assert_eq!((model.open_count(), draft.text.as_ref()), (1, "base\n"));
        assert!(draft.bom && draft.crlf);
        let markers = "<<<<<<< a\nleft\n=======\nright\n>>>>>>> b\n";
        assert!(review.prepare(markers).is_err());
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
        fs::write(&paths.current, "\u{feff}first\r\nsame\r\nlast")?;
        fs::write(&paths.incoming, "other\nsame\nend")?;
        fs::write(&paths.base, "before\nsame\nlast")?;
        let (
            review,
            Start {
                mut model, draft, ..
            },
        ) = Local::open(paths, true)?;
        assert_eq!(draft.text.as_ref(), "before\nsame\nend");
        model.set(&[(0, State::One(0))]);
        assert_eq!(model.result.raw(), "first\nsame\nend");
        let draft = super::draft(model.result.raw(), &draft);
        let patch = review.prepare(&draft.text)?;
        assert!(!review.path().exists());
        let (before, _) = review.publish(patch)?;
        assert!(before.is_none());
        assert_eq!(
            fs::read_to_string(review.path())?,
            "\u{feff}first\r\nsame\r\nend"
        );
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
            let (_, Start { mut model, .. }) = Local::open(paths, true)?;
            assert_eq!(model.blocks.len(), 1);
            for (side, text) in [(0, left), (1, right)] {
                model.set(&[(0, State::One(side))]);
                assert_eq!(model.result.raw(), text);
            }
        }
        Ok(())
    }

    #[test]
    fn changed_or_linked_drafts_never_replace_the_result() -> Result<()> {
        let (_tmp, paths) = fixture()?;
        fs::write(&paths.result, "original")?;
        let (review, _) = Local::open(paths, true)?;
        let pending = review.prepare("reviewed")?;
        fs::write(draft_of(&pending), "modified")?;
        assert!(review.publish(pending).is_err());
        let pending = review.prepare("reviewed")?;
        fs::hard_link(draft_of(&pending), review.path().with_extension("link"))?;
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
            let (review, _) = Local::open(paths, true)?;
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
            assert!(Local::open(paths, true).is_err());
        }
        assert!(check_text(&"a".repeat(review::MOST + 1)).is_err());
        assert!(check_text(&"x\n".repeat(300_000)).is_ok());
        assert!(check_text(&"x\n".repeat(300_001)).is_err());
        let (_tmp, paths) = fixture()?;
        fs::hard_link(&paths.current, &paths.result)?;
        assert!(Local::open(paths, true).is_err());
        Ok(())
    }
}
