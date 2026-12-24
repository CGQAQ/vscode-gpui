//! Reading and comparing the files in sight. Files on the disk and in open
//! editors are read here, everything else comes from the extension host.
use super::{super::commands::file_uri, *};
use crate::{
    document::{Encoding, Stamp, TextEncoding, name},
    workbench::{
        comparing,
        review::LocalSource,
        source_control::versions::{Content, Version, check_file},
    },
};
use std::time::Duration;

/// Reads at the same time.
const AT_ONCE: usize = 6;
const POLL: Duration = Duration::from_secs(2);
/// Texts that stay in memory, in bytes. Files out of sight give way.
const KEPT: usize = 128 * 1024 * 1024;

type Stamps = [Option<Stamp>; 2];

enum Outcome {
    /// The texts are those that are shown.
    Same,
    Text(Box<Prepared>, TextEncoding),
    Binary,
    Failed(String),
}

fn compare(texts: [String; 2], format: TextEncoding, last: Last, rules: Rules) -> Outcome {
    let same = |(old, new): &(Arc<Source>, Arc<Source>)| [&old.text, &new.text] == texts.each_ref();
    if last.as_ref().is_some_and(same) {
        return Outcome::Same;
    }
    let [before, after] = texts;
    Outcome::Text(Box::new(Prepared::with(before, after, rules)), format)
}

type Last = Option<(Arc<Source>, Arc<Source>)>;

/// Whether a file has something that is no text.
fn is_binary(path: &Path) -> bool {
    use std::io::Read as _;
    let mut start = Vec::new();
    let file = std::fs::File::open(path);
    file.is_ok_and(|file| file.take(8192).read_to_end(&mut start).is_ok()) && start.contains(&0)
}

/// Where the text of a side is.
enum Part {
    File(LocalSource, PathBuf),
    /// A file that Git compares, which is never a link to somewhere else.
    Work(LocalSource, PathBuf),
    /// A version of a file in a folder of the workspace.
    Git(Version, PathBuf, PathBuf, Encoding),
    Known(String),
}

impl Part {
    fn read(self) -> Result<(String, TextEncoding), Outcome> {
        let failed = |error| Outcome::Failed(format!("{error:#}"));
        let (source, path) = match self {
            Self::File(source, path) => (source, path),
            Self::Work(source, path) => {
                check_file(&path).map_err(failed)?;
                (source, path)
            }
            Self::Known(text) => return Ok((text, Default::default())),
            Self::Git(version, root, path, fallback) => {
                return match version.read(&root, &path, fallback).map_err(failed)? {
                    Content::Text(text, encoding) => Ok((text, encoding)),
                    Content::Data => Err(Outcome::Binary),
                };
            }
        };
        source.read().map_err(|error| match is_binary(&path) {
            true => Outcome::Binary,
            false => failed(error),
        })
    }
}

fn read(sides: [Option<Part>; 2]) -> Result<Texts, Outcome> {
    let mut format = TextEncoding::default();
    let mut texts = [String::new(), String::new()];
    for (side, text) in sides.into_iter().zip(&mut texts) {
        if let Some(side) = side {
            (*text, format) = side.read()?;
        }
    }
    Ok((texts, format))
}

type Texts = ([String; 2], TextEncoding);

fn stamps(paths: &[Option<PathBuf>; 2]) -> Stamps {
    paths
        .each_ref()
        .map(|path| path.as_deref().and_then(Stamp::read))
}

impl Entry {
    /// The files on the disk that are compared.
    fn paths(&self) -> [Option<PathBuf>; 2] {
        [&self.original, &self.modified].map(|uri| uri.as_deref().and_then(file_uri))
    }

    /// Whether the window can read both sides.
    fn local(&self) -> bool {
        let sides = [&self.original, &self.modified];
        sides
            .iter()
            .zip(self.paths())
            .all(|(uri, path)| uri.is_some() == path.is_some())
    }
}

impl File {
    fn last(&self) -> Last {
        let state = &self.text()?.state;
        Some((state.old.clone(), state.new.clone()))
    }

    fn size(&self) -> usize {
        let size = |state: &State| state.old.text.len() + state.new.text.len();
        self.text().map_or(0, |diff| size(&diff.state))
    }

    /// Read the file again when it is in sight.
    pub fn ask(&self) {
        self.asked.set(self.asked.get() + 1);
    }
}

impl Workbench {
    fn seen(&self, page: &Page, file: &File) -> Seen {
        let version = |path: Option<PathBuf>| {
            let ix = self.index(&path?)?;
            Some(self.tabs[ix].doc()?.version)
        };
        Seen {
            docs: file.entry.paths().map(version),
            asked: file.asked.get(),
            allowed: (page.git.as_ref()).is_none_or(|git| self.reads_git(&git.root)),
        }
    }

    fn part(&self, git: Option<&Origin>, uri: &str) -> Option<Part> {
        if let Some(path) = file_uri(uri) {
            let source = self.source(&comparing::Side::File(path.clone()))?;
            return Some(match git {
                Some(_) => Part::Work(source, path),
                None => Part::File(source, path),
            });
        }
        let (version, path) = Version::parse(uri)?;
        let fallback = self.comparison_encoding(&path);
        Some(Part::Git(version, git?.root.clone(), path, fallback))
    }

    /// Read a file in sight if it was not read yet, or if it changed.
    pub(super) fn load_change(&self, page: &Page, file: &File, cx: &mut Context<Self>) {
        let mut seen = self.seen(page, file);
        if page.list.live.get() == Some(file.id) {
            // The comparison follows its editor.
            seen.docs[1] = file.seen.get().docs[1];
        }
        let done = !matches!(file.body, Body::Unknown) && file.seen.get() == seen;
        if done || file.loading.get().is_some() {
            return;
        }
        let reads = |file: &&File| file.loading.get().is_some();
        if page.list.files.iter().filter(reads).count() >= AT_ONCE {
            return;
        }
        let ticket = number();
        let entry = &file.entry;
        let refactored = self.refactored_texts(page, entry);
        let picture = super::super::commands::place(entry.uri());
        let picture = picture.is_some_and(|path| self.compares_images(&path));
        let picture = picture && refactored.is_none();
        if page.git.is_none() && !entry.local() && !picture && refactored.is_none() {
            // It comes back in `multi_diff_text`.
            let Some(host) = &self.host else { return };
            host.send(serde_json::json!({"type":"multiDiffText", "id":ticket,
                "original":entry.original, "modified":entry.modified}));
            file.loading.set(Some(ticket));
            return file.seen.set(seen);
        }
        file.loading.set(Some(ticket));
        file.seen.set(seen);
        let paths = entry.paths();
        let side = |uri: &Option<String>| self.part(page.git.as_ref(), uri.as_deref()?);
        let sides = match refactored {
            Some(texts) => texts.map(|text| Some(Part::Known(text))),
            None => [&entry.original, &entry.modified].map(side),
        };
        let rules = self.diff_options(entry.uri()).rules;
        let last = file.last();
        let page = page.id;
        let load = cx.background_spawn(async move {
            // A change while the file is read is found by the next poll.
            let stamps = stamps(&paths);
            if !seen.allowed {
                let text = "Git can't be read here. The folder has to be open and trusted.";
                return (Outcome::Failed(text.into()), stamps);
            }
            if picture {
                return (Outcome::Binary, stamps);
            }
            let outcome = match read(sides) {
                Ok((texts, format)) => compare(texts, format, last, rules),
                Err(outcome) => outcome,
            };
            (outcome, stamps)
        });
        cx.spawn(async move |this, cx| {
            let (outcome, stamps) = load.await;
            let _ = this.update(cx, |app, cx| {
                app.change_loaded(page, ticket, outcome, stamps, cx);
            });
        })
        .detach();
    }

    /// The texts of a file that the extension host has read.
    pub(in crate::workbench) fn multi_diff_text(
        &mut self,
        texts: host::MultiDiffText,
        cx: &mut Context<Self>,
    ) {
        let host::MultiDiffText {
            id: ticket,
            texts,
            encoding,
            binary,
            error,
        } = texts;
        let found = self.tabs.iter().find_map(|tab| {
            let Tab::Changes(page) = tab else { return None };
            let mut files = page.list.files.iter();
            let file = files.find(|file| file.loading.get() == Some(ticket))?;
            Some((page.id, file))
        });
        let Some((page, file)) = found else { return };
        let encoding = encoding.as_deref().and_then(TextEncoding::parse);
        let rules = self.diff_options(file.entry.uri()).rules;
        let (last, paths) = (file.last(), file.entry.paths());
        let load = cx.background_spawn(async move {
            let outcome = match texts {
                Some(texts) => compare(texts, encoding.unwrap_or_default(), last, rules),
                None if binary => Outcome::Binary,
                None => Outcome::Failed(error.unwrap_or_default()),
            };
            (outcome, stamps(&paths))
        });
        cx.spawn(async move |this, cx| {
            let (outcome, stamps) = load.await;
            let _ = this.update(cx, |app, cx| {
                app.change_loaded(page, ticket, outcome, stamps, cx);
            });
        })
        .detach();
    }

    fn change_loaded(
        &mut self,
        page: u64,
        ticket: u64,
        outcome: Outcome,
        stamps: Stamps,
        cx: &mut Context<Self>,
    ) {
        self.version += 1;
        let version = self.version;
        let Some(page) = self.multi_diff_mut(page) else {
            return;
        };
        let mut files = page.list.files.iter_mut();
        let Some(file) = files.find(|file| file.loading.get() == Some(ticket)) else {
            return;
        };
        file.loading.set(None);
        file.stamps = stamps;
        file.body = match outcome {
            Outcome::Same => return,
            Outcome::Binary => Body::Binary,
            Outcome::Failed(error) => Body::Failed(error),
            Outcome::Text(prepared, encoding) => {
                let mut diff = match file.text() {
                    Some(diff) => {
                        let last = diff.state.model();
                        let next = diff.renewed(*prepared);
                        let row = file.row.get().map(|(row, layout)| {
                            let row = row.min(last.rows(layout).saturating_sub(1));
                            (last.carry(row, layout, &next.state.model(), layout), layout)
                        });
                        file.row.set(row);
                        next
                    }
                    None => {
                        let side = |uri: &Option<String>| uri.clone().unwrap_or_default();
                        let entry = &file.entry;
                        let sides = [&entry.original, &entry.modified].map(side);
                        let [original, modified] = sides;
                        let title = page.title.clone();
                        DiffEditor::new(title, original, modified, *prepared)
                    }
                };
                if let Some(last) = file.text_mut() {
                    last.pass_right(&mut diff);
                }
                diff.encoding = encoding;
                diff.version = version;
                Body::Text(Box::new(diff))
            }
        };
        page.list.forget();
        cx.notify();
    }

    /// Look for other programs that write the files in sight.
    pub(super) fn watch_multi_diff(&self, page: &Page, cx: &mut Context<Self>) {
        if page.watching.replace(true) {
            return;
        }
        let id = page.id;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let Ok(Some(files)) = this.update(cx, |app, _| app.watched_files(id)) else {
                    break;
                };
                let changed = cx.background_spawn(async move {
                    let mut files = files;
                    files.retain(|(_, paths, last)| stamps(paths) != *last);
                    files
                });
                let changed = changed.await;
                if changed.is_empty() {
                    continue;
                }
                let _ = this.update(cx, |app, cx| {
                    let Some(page) = app.multi_diff(id) else {
                        return;
                    };
                    for (id, ..) in changed {
                        if let Some(ix) = page.list.position(id) {
                            page.list.files[ix].ask();
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The files of a tab that is shown, or nothing to end the poll.
    #[allow(clippy::type_complexity)]
    fn watched_files(&self, id: u64) -> Option<Vec<(u64, [Option<PathBuf>; 2], Stamps)>> {
        let is = |tab: &Tab| matches!(tab, Tab::Changes(page) if page.id == id);
        let ix = self.tabs.iter().position(is)?;
        let page = self.multi_diff(id)?;
        if !self.groups.visible(ix) {
            page.watching.set(false);
            return None;
        }
        let shown = page.list.track.shown();
        let files = shown.iter().filter_map(|(ix, _)| page.list.files.get(*ix));
        let read = files
            .filter(|file| file.loading.get().is_none() && !matches!(file.body, Body::Unknown));
        Some(
            read.map(|file| (file.id, file.entry.paths(), file.stamps))
                .collect(),
        )
    }

    /// Read what an extension has changed again, when it is in sight.
    pub(in crate::workbench) fn multi_diff_changed(&self, uri: &str, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            let Tab::Changes(page) = tab else { continue };
            for file in &page.list.files {
                let sides = [&file.entry.original, &file.entry.modified];
                if sides.into_iter().any(|side| side.as_deref() == Some(uri)) {
                    file.ask();
                }
            }
        }
        cx.notify();
    }

    /// The host is gone and with it the texts that it was asked for.
    pub(in crate::workbench) fn reset_multi_diffs(&mut self) {
        for tab in &self.tabs {
            let Tab::Changes(page) = tab else { continue };
            if page.git.is_some() {
                continue;
            }
            for file in page.list.files.iter().filter(|file| !file.entry.local()) {
                file.loading.set(None);
            }
        }
    }

    pub(super) fn open_change_pair(
        &mut self,
        entry: &Entry,
        git: Option<Origin>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(git) = git {
            return self.open_listed_pictures(git.root, entry, w, cx);
        }
        if let [Some(left), Some(right)] = entry.paths() {
            return self.compare_files(left, right, w, cx);
        }
        let title = name(Path::new(path_of(entry.uri())));
        self.send(
            serde_json::json!({"type":"openMultiDiffPair", "title":title,
            "original":entry.original, "modified":entry.modified}),
        );
    }
}

impl List {
    /// Drop the texts farthest from the place in sight when there are many.
    /// They are read again when somebody comes back.
    fn forget(&mut self) {
        let mut size = self.files.iter().map(File::size).sum::<usize>();
        if size <= KEPT {
            return;
        }
        let shown = self.track.shown();
        let first = shown.first().map_or(0, |(ix, _)| *ix);
        let last = shown.last().map_or(0, |(ix, _)| *ix);
        let live = self.live.get();
        let mut order = (0..self.files.len())
            .filter(|ix| !(first..=last).contains(ix))
            .filter(|&ix| Some(self.files[ix].id) != live)
            .collect::<Vec<_>>();
        order.sort_by_key(|&ix| std::cmp::Reverse(if ix < first { first - ix } else { ix - last }));
        for ix in order {
            if size <= KEPT {
                break;
            }
            size -= self.files[ix].size();
            self.files[ix].body = Body::Unknown;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_are_read_from_the_disk_and_data_is_found() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let file = |name: &str, bytes: &[u8]| {
            let path = temp.path().join(name);
            std::fs::write(&path, bytes).map(|()| path)
        };
        let [text, data] = [file("a.txt", b"one\r\n")?, file("b.bin", b"a\0b")?];
        let part = |path: &Path| {
            let source = LocalSource::saved(path.to_owned(), Default::default());
            Part::File(source, path.to_owned())
        };
        let go = |old: Option<&Path>, new: Option<&Path>| read([old, new].map(|p| p.map(part)));
        let Ok((texts, _)) = go(None, Some(&text)) else {
            panic!()
        };
        assert_eq!(texts[0], "");
        assert!(texts[1].starts_with("one"));
        assert!(matches!(go(Some(&text), Some(&data)), Err(Outcome::Binary)));
        let gone = temp.path().join("gone.txt");
        assert!(matches!(go(Some(&gone), None), Err(Outcome::Failed(why)) if why.contains("gone")));

        let last = || {
            let source = |text: &str| Arc::new(Source::new(text.into()));
            Some((source("a"), source("b")))
        };
        let texts = |new: &str| ["a".to_owned(), new.to_owned()];
        let format = TextEncoding::default();
        let same = compare(texts("b"), format, last(), Rules::EXACT);
        assert!(matches!(same, Outcome::Same));
        let other = compare(texts("c"), format, last(), Rules::EXACT);
        assert!(matches!(other, Outcome::Text(..)));
        Ok(())
    }

    #[test]
    fn only_files_can_be_read_without_the_host() {
        let uri = |name: &str| {
            let path = std::env::temp_dir().join(name);
            Some(String::from(url::Url::from_file_path(path).unwrap()))
        };
        let entry = |original: Option<String>, modified: Option<String>| Entry {
            original,
            modified,
            open: None,
        };
        assert!(entry(None, uri("a")).local());
        assert!(entry(uri("a"), uri("b")).local());
        assert!(!entry(Some("git:/a".into()), uri("b")).local());
        assert!(!entry(None, Some("mem:/a".into())).local());
    }
}
