//! Save a file of another computer. The editor stays usable meanwhile, and
//! whoever waits for the save waits until the other computer has the text.
use super::*;
use crate::disk::there::Replace;
use anyhow::Context as _;
use document::FileContents;

impl Workbench {
    /// Whether this save goes over the connection. `job` is what others wait
    /// for already.
    pub(super) fn save_there(
        &mut self,
        ix: usize,
        reason: Reason,
        replace: Replace,
        job: Option<Pending>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(doc) = self.tabs[ix].doc() else {
            return false;
        };
        let Some(path) = doc.path.clone().filter(|path| crate::remote::is(path)) else {
            return false;
        };
        let editor = doc.editor.clone();
        let replace = Replace {
            newer: replace.newer || self.replaces_conflicts(doc),
            ..replace
        };
        // Typing ends a pending save, but not what is on its way already.
        self.saves.next += 1;
        let session = self.saves.next;
        let (done, finished) = async_channel::bounded(1);
        let version = doc.version;
        let pending = Pending {
            session,
            version,
            reason,
            slow: None,
            _done: done,
            finished,
        };
        self.saves.pending.insert(path.clone(), pending);
        let (tell, before) = self.queue_save(&path);
        cx.spawn_in(w, async move |this, cx| {
            if let Some(before) = before {
                let _ = before.recv().await;
            }
            let prepared = this.update(cx, |app, _| {
                let ix = app.editor_index(&editor)?;
                let doc = app.tabs[ix].doc()?;
                let prepared = document::prepared(&doc.text, &doc.saved, doc.crlf, doc.format());
                Some((prepared, doc.saved.clone()))
            });
            let target = path.clone();
            let written = cx.background_spawn(async move {
                let (prepared, saved) = prepared?.context("The editor was closed")?;
                let (bytes, contents) = prepared?;
                let old = match replace.newer {
                    true => replaced(&target, &saved).await,
                    false => None,
                };
                let written = write(&target, &bytes, &saved, contents, replace).await?;
                Ok((written, old))
            });
            let written = written.await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.saved_there(&editor, &path, (session, reason), written, w, cx);
            });
            drop((tell, job));
        })
        .detach();
        true
    }

    /// Give the text of an editor a new file over there. The dialog has asked
    /// already whether it may replace one. The receiver gets something when
    /// all is written, and only closes if that fails.
    pub(in crate::workbench) fn save_as_there(
        &mut self,
        ix: usize,
        path: PathBuf,
        reason: Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> async_channel::Receiver<()> {
        let (tell, done) = async_channel::bounded(1);
        let Some(doc) = self.tabs[ix].doc() else {
            return done;
        };
        let editor = doc.editor.clone();
        let prepared = document::prepared(&doc.text, &doc.saved, doc.crlf, doc.format());
        let saved = doc.saved.clone();
        let target = path.clone();
        let replace = Replace {
            newer: true,
            locked: false,
        };
        let written = cx.background_spawn(async move {
            let (bytes, contents) = prepared?;
            let old = replaced(&target, &saved).await;
            let written = write(&target, &bytes, &saved, contents, replace).await?;
            anyhow::Ok((written, old))
        });
        cx.spawn_in(w, async move |this, cx| {
            let written = written.await;
            let after = this.update_here(cx, |app, w, cx| {
                let ix = app.editor_index(&editor)?;
                let saved = written.and_then(|saved| app.saved_as_there(ix, path, saved, w, cx));
                match saved {
                    Err(error) => {
                        app.message("error", format!("{error:#}"), cx);
                        None
                    }
                    Ok(()) if reason != Reason::Raw => {
                        Some(Some(app.finish_save_as(ix, reason == Reason::Close, w, cx)))
                    }
                    Ok(()) => Some(None),
                }
            });
            if let Ok(Some(after)) = after {
                if let Some(after) = after {
                    let _ = after.recv().await;
                }
                let _ = tell.try_send(());
            }
        })
        .detach();
        done
    }

    /// Two saves of one file must not overtake each other. The new one ends
    /// when the sender goes, and has to wait for the receiver.
    pub(in crate::workbench) fn queue_save(
        &mut self,
        path: &Path,
    ) -> (
        async_channel::Sender<()>,
        Option<async_channel::Receiver<()>>,
    ) {
        let (tell, over) = async_channel::bounded(1);
        self.saves.there.retain(|_, over| !over.is_closed());
        let before = self.saves.there.insert(path.to_owned(), over);
        (tell, before)
    }

    /// These close as soon as the saves that are on their way have ended.
    pub(in crate::workbench) fn saves_there(&self) -> Vec<async_channel::Receiver<()>> {
        self.saves.there.values().cloned().collect()
    }

    /// Whether a save of this file is on its way, and when it is over.
    pub(in crate::workbench) fn save_of(&self, path: &Path) -> Option<async_channel::Receiver<()>> {
        let over = self.saves.there.get(path)?;
        (!over.is_closed()).then(|| over.clone())
    }

    fn saved_there(
        &mut self,
        editor: &Entity<EditorState>,
        path: &Path,
        (session, reason): (u64, Reason),
        written: anyhow::Result<(FileContents, Option<FileContents>)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ours = |job: &Pending| job.session == session;
        // The user went on typing. Nobody waits for this save any more.
        let waits = self.saves.pending.get(path).is_some_and(ours);
        let job = waits.then(|| self.saves.pending.remove(path)).flatten();
        let reason = if waits { reason } else { Reason::Delay };
        if let Some(ix) = self.editor_index(editor)
            && self.tabs[ix].path() == Some(path)
        {
            self.saves.replaced = reason == Reason::Replaced;
            let result =
                written.and_then(|(saved, old)| self.saved_elsewhere(ix, saved, old, w, cx));
            self.saves.replaced = false;
            self.wrote(ix, reason, result, w, cx);
            self.saved_settings(path, cx);
        } else if let Reason::Extension(id) = reason {
            self.reply(id, written.is_ok(), Value::Null);
        }
        drop(job);
    }
}

/// The file that a save replaces whatever is in it. Local history keeps that.
async fn replaced(path: &Path, saved: &FileContents) -> Option<FileContents> {
    let file = crate::disk::load(path.to_owned(), document::MOST as u64).await;
    crate::disk::with(file, || saved.read_again(path)).ok()
}

pub(in crate::workbench) async fn write(
    path: &Path,
    bytes: &[u8],
    saved: &FileContents,
    mut contents: FileContents,
    replace: Replace,
) -> anyhow::Result<FileContents> {
    let before = match &saved.raw {
        Some(bytes) => bytes.as_ref().into(),
        None => saved.encoding.encode(&saved.original)?,
    };
    let meta = crate::disk::there::save(path, bytes, saved.stamp, &before, replace).await?;
    contents.stamp = document::Stamp::there(&meta);
    Ok(contents)
}
