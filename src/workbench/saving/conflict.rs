//! A save that another program got ahead of, or that failed: messages with
//! the ways out, and the comparison that settles a conflict.
use super::*;
use crate::elevated;
use notices::model::{Act, Button, Level, Notice, Owner};
use notices::text::Text;
use std::io::ErrorKind;

pub(in crate::workbench) const ACCEPT: &str = "workbench.files.action.acceptLocalChanges";
pub(in crate::workbench) const DISCARD: &str = "workbench.files.action.revertLocalChanges";
pub(in crate::workbench) const HELP: &str = "Use the actions in the editor tool bar to either undo your changes or overwrite the content of the file with your changes.";
const NEWER: &str =
    "The content of the file is newer. Do you want to overwrite the file with your changes?";
const SETTING: &str = "files.saveConflictResolution";
/// The name under which "Don't Show Again" is remembered.
const HELP_ID: &str = "learnMoreDirtyWriteError";
const HELP_PAGE: &str = "https://go.microsoft.com/fwlink/?linkid=868264";
/// Who has more rights, as people call it on this system.
const BOSS: [&str; 2] = if cfg!(windows) {
    ["Admin", "administrator"]
} else {
    ["Sudo", "superuser"]
};

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, ACCEPT | DISCARD)
}

/// What a button does about a save that failed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Fix {
    Compare,
    /// Whatever the file has now is not wanted.
    Overwrite,
    /// The file is write-protected.
    Unlock,
    Elevate,
    Retry {
        raw: bool,
    },
    SaveAs,
    Revert,
    Configure,
    LearnMore,
    HideHelp,
}

/// Why a file could not be written.
#[derive(Debug, PartialEq)]
enum Cause {
    Newer,
    Locked,
    /// The system does not even let the user unlock it.
    Kept,
    Denied,
    Other(String),
}

impl Cause {
    /// Nothing if the disk has nothing to do with it.
    fn of(error: &anyhow::Error, unlocked: bool, exists: bool) -> Option<Self> {
        if error.is::<document::Conflict>() {
            return Some(Self::Newer);
        }
        if error.is::<document::Locked>() {
            return Some(Self::Locked);
        }
        if error.is::<elevated::Declined>() {
            return Some(Self::Denied);
        }
        let causes = || {
            error
                .chain()
                .filter_map(|cause| cause.downcast_ref::<std::io::Error>())
        };
        let denied = causes().any(|cause| cause.kind() == ErrorKind::PermissionDenied);
        match denied && exists {
            true if unlocked => Some(Self::Kept),
            true => Some(Self::Denied),
            false => causes().next().map(|_| Self::Other(format!("{error:#}"))),
        }
    }

    fn text(&self, name: &str) -> String {
        let [who, long] = BOSS;
        let why = match self {
            Self::Newer => "The content of the file is newer. Please compare your version with the file contents or overwrite the content of the file with your changes.".into(),
            Self::Locked => "File is read-only. Select 'Overwrite' to attempt to make it writeable.".into(),
            Self::Kept => format!("File is read-only. Select 'Overwrite as {who}' to retry as {long}."),
            Self::Denied => format!("Insufficient permissions. Select 'Retry as {who}' to retry as {long}."),
            Self::Other(why) => why.clone(),
        };
        phrase(&format!("Failed to save '{name}': {why}")).into_owned()
    }

    fn fixes(&self, raw: bool) -> Vec<(String, Fix)> {
        let who = BOSS[0];
        let first = match self {
            Self::Newer => {
                return vec![
                    ("Compare".into(), Fix::Compare),
                    ("Overwrite".into(), Fix::Overwrite),
                ];
            }
            Self::Locked => ("Overwrite".into(), Fix::Unlock),
            Self::Kept => (format!("Overwrite as {who}..."), Fix::Elevate),
            Self::Denied => (format!("Retry as {who}..."), Fix::Elevate),
            Self::Other(_) => ("Retry".into(), Fix::Retry { raw }),
        };
        vec![
            first,
            ("Save As...".into(), Fix::SaveAs),
            ("Revert".into(), Fix::Revert),
        ]
    }
}

fn buttons(fixes: Vec<(String, Fix)>) -> Vec<Button> {
    let button = |(label, fix)| Button {
        label,
        act: Act::Save(fix),
    };
    fixes.into_iter().map(button).collect()
}

fn key(editor: &Entity<EditorState>) -> u64 {
    editor.entity_id().as_u64()
}

impl Workbench {
    /// The tab with the text that a message is about.
    fn failed_tab(&self, editor: u64) -> Option<usize> {
        let has = |tab: &Tab| match tab {
            Tab::Virtual(doc) => key(&doc.editor) == editor,
            Tab::Notebook(book) => book.number() == editor,
            tab => tab.doc().is_some_and(|doc| key(&doc.editor) == editor),
        };
        let ix = self.tabs.iter().position(has)?;
        Some(self.model_index(ix).unwrap_or(ix))
    }

    /// Tell that a file was not saved, and offer what can help.
    pub(super) fn save_failed(
        &mut self,
        ix: usize,
        error: &anyhow::Error,
        unlocked: bool,
        raw: bool,
        cx: &mut Context<Self>,
    ) {
        let doc = self.tabs.get(ix).and_then(Tab::doc);
        let cause = doc.and_then(|doc| {
            let exists = doc.path.as_deref().is_some_and(Path::is_file);
            Cause::of(error, unlocked, exists)
        });
        let (Some(doc), Some(cause)) = (doc, cause) else {
            return self.message("error", format!("{error:#}"), cx);
        };
        let (editor, dirty) = (key(&doc.editor), doc.dirty());
        if cause == Cause::Newer && self.active_conflict() == doc.path.as_deref() {
            return self.explain_conflict(editor, Level::Error, cx);
        }
        let text = Text::plain(cause.text(&doc.title));
        let mut notice = Notice::new(Level::Error, text).with_buttons(buttons(cause.fixes(raw)));
        if cause == Cause::Newer {
            notice.more = buttons(vec![("Configure".into(), Fix::Configure)]);
        }
        self.tell_failed(notice, editor, dirty, cx);
    }

    /// An extension could not store a file of its own.
    pub(in crate::workbench) fn provider_save_failed(
        &mut self,
        ix: usize,
        error: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Virtual(doc)) = self.tabs.get(ix) else {
            return;
        };
        let mut fixes = vec![("Retry".into(), Fix::Retry { raw: false })];
        if doc.draft.is_none() {
            fixes.push(("Revert".into(), Fix::Revert));
        }
        let text = format!("Failed to save '{}': {error}", doc.title);
        let text = Text::plain(phrase(&text));
        let notice = Notice::new(Level::Error, text).with_buttons(buttons(fixes));
        let (editor, dirty) = (key(&doc.editor), doc.dirty());
        self.tell_failed(notice, editor, dirty, cx);
    }

    /// The file of a notebook could not be written. Notebooks can't be compared
    /// here, so there is one question less.
    pub(in crate::workbench) fn notebook_save_failed(
        &mut self,
        ix: usize,
        error: &str,
        newer: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get(ix) else {
            return;
        };
        let (why, mut fixes) = match newer {
            true => (NEWER, vec![("Overwrite".into(), Fix::Overwrite)]),
            false => (
                error,
                vec![
                    ("Retry".into(), Fix::Retry { raw: false }),
                    ("Save As...".into(), Fix::SaveAs),
                ],
            ),
        };
        fixes.push(("Revert".into(), Fix::Revert));
        let text = format!("Failed to save '{}': {why}", book.title);
        let text = Text::plain(phrase(&text));
        let notice = Notice::new(Level::Error, text).with_buttons(buttons(fixes));
        let (number, dirty) = (book.number(), book.dirty);
        self.tell_failed(notice, number, dirty, cx);
    }

    /// Another program changed a file that has edits here. The message about a
    /// failed save says more, so it takes the place of this one.
    pub(in crate::workbench) fn warn_newer(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(doc) = self.tabs.get(ix).and_then(Tab::doc) else {
            return;
        };
        let editor = key(&doc.editor);
        let told = self.notices.list.owned(Owner::Save(editor)).is_some();
        if told
            || self
                .active_conflict()
                .is_some_and(|path| doc.path.as_deref() == Some(path))
        {
            return;
        }
        let text = format!(
            "{} changed on disk. Use Save As to keep your edits or Revert File to reload.",
            doc.title
        );
        let notice = Notice::new(Level::Warning, Text::plain(text));
        self.tell_failed(notice, editor, true, cx);
    }

    fn tell_failed(&mut self, notice: Notice, editor: u64, dirty: bool, cx: &mut Context<Self>) {
        let importance = match notice.level {
            Level::Error => output::ERROR,
            _ => output::WARNING,
        };
        self.log_as(importance, notice.text.raw.clone());
        self.saves.failed.insert(editor, dirty);
        self.replace_notice(notice, Owner::Save(editor), cx);
    }

    /// How to use the comparison that is open.
    fn explain_conflict(&mut self, editor: u64, level: Level, cx: &mut Context<Self>) {
        self.drop_owned(Owner::Save(editor), cx);
        if self.is_hidden_for_good(HELP_ID) {
            return;
        }
        let mut notice = Notice::new(level, Text::plain(say(HELP)))
            .with_buttons(buttons(vec![("Learn More".into(), Fix::LearnMore)]));
        notice.more = buttons(vec![("Don't Show Again".into(), Fix::HideHelp)]);
        self.saves.failed.insert(editor, true);
        self.replace_notice(notice, Owner::Save(editor), cx);
    }

    /// The user tried to save the comparison itself.
    pub(in crate::workbench) fn explain_active_conflict(&mut self, cx: &mut Context<Self>) {
        let path = self.active_conflict().map(Path::to_owned);
        let ix = path.and_then(|path| self.index(&path));
        let doc = ix.and_then(|ix| self.tabs[self.model_index(ix).unwrap_or(ix)].doc());
        if let Some(editor) = doc.map(|doc| key(&doc.editor)) {
            self.explain_conflict(editor, Level::Error, cx);
        }
    }

    /// A message about a save makes no sense once the text is saved, reverted
    /// or closed.
    pub(in crate::workbench) fn sync_failed_saves(&mut self, cx: &mut Context<Self>) {
        let over = |(&editor, &was_dirty): (&u64, &bool)| {
            let dirty = self.failed_tab(editor).map(|ix| self.tabs[ix].dirty());
            (dirty.is_none() || (was_dirty && dirty == Some(false))).then_some(editor)
        };
        let over: Vec<_> = self.saves.failed.iter().filter_map(over).collect();
        for editor in over {
            self.save_succeeded(editor, cx);
        }
    }

    pub(in crate::workbench) fn save_succeeded(&mut self, editor: u64, cx: &mut Context<Self>) {
        if self.saves.failed.remove(&editor).is_some() {
            self.drop_owned(Owner::Save(editor), cx);
        }
    }

    /// The user closed the message.
    pub(in crate::workbench) fn forget_failed_save(&mut self, editor: u64) {
        self.saves.failed.remove(&editor);
    }

    pub(in crate::workbench) fn fix_save(
        &mut self,
        editor: u64,
        fix: Fix,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match fix {
            Fix::Configure => return self.show_settings(Some(SETTING), w, cx),
            Fix::LearnMore => return crate::external::open(HELP_PAGE, cx),
            Fix::HideHelp => {
                self.drop_owned(Owner::Save(editor), cx);
                return self.hide_for_good(HELP_ID, cx);
            }
            _ => {}
        }
        let Some(ix) = self.failed_tab(editor) else {
            return;
        };
        match fix {
            Fix::Compare => {
                self.activate(ix, w, cx);
                self.compare_conflict(w, cx);
                self.explain_conflict(editor, Level::Info, cx);
            }
            Fix::Overwrite if matches!(self.tabs[ix], Tab::Notebook(_)) => {
                if let Err(error) = self.write_notebook(ix, Reason::Manual, true) {
                    self.message("error", format!("{error:#}"), cx);
                }
            }
            Fix::Overwrite | Fix::Unlock if self.overwrite_there(ix, fix, w, cx) => {}
            Fix::Overwrite => {
                let result = self.save_over(ix, None, document::Existing::Anything, w, cx);
                self.wrote(ix, Reason::Manual, result, w, cx);
            }
            Fix::Unlock => {
                let path = self.tabs[ix].doc().and_then(|doc| doc.path.clone());
                let unlocked = path.as_deref().map_or(Ok(()), document::unlock);
                if let Err(error) = unlocked {
                    return self.save_failed(ix, &error, true, false, cx);
                }
                let result = self.save(ix, None, w, cx);
                self.wrote(ix, Reason::Manual, result, w, cx);
            }
            Fix::Elevate => self.save_elevated(ix, w, cx),
            Fix::Retry { raw } => {
                let reason = if raw { Reason::Raw } else { Reason::Manual };
                self.request_save(ix, reason, w, cx);
            }
            Fix::SaveAs => {
                self.activate(ix, w, cx);
                self.prompt_save(ix, Reason::Manual, w, cx);
            }
            Fix::Revert => match self.tabs.get(ix) {
                Some(Tab::Virtual(doc)) => self.send(doc.revert_event()),
                _ => self.revert_now(vec![ix], w, cx),
            },
            Fix::Configure | Fix::LearnMore | Fix::HideHelp => {}
        }
    }

    /// The same for a file of another computer.
    fn overwrite_there(
        &mut self,
        ix: usize,
        fix: Fix,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let replace = crate::disk::there::Replace {
            newer: fix == Fix::Overwrite,
            locked: fix == Fix::Unlock,
        };
        self.save_there(ix, Reason::Manual, replace, None, w, cx)
    }

    /// Ask the system for the permission to write a file.
    fn save_elevated(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.tabs[ix].doc() else {
            return;
        };
        let Some(path) = doc.path.clone() else {
            return;
        };
        let (editor, before) = (key(&doc.editor), doc.saved.clone());
        let prepared = document::prepared(&doc.text, &doc.saved, doc.crlf, doc.format());
        let (bytes, mut saved) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return self.save_failed(ix, &error, false, false, cx),
        };
        let written = cx.background_spawn(async move {
            // Another program can have changed it since the first try.
            document::unchanged(&path, &before)?;
            elevated::write(&path, &bytes)?;
            saved.stamp = document::Stamp::read(&path);
            anyhow::Ok(saved)
        });
        cx.spawn_in(w, async move |this, cx| {
            let written = written.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let Some(ix) = app.failed_tab(editor) else {
                    return;
                };
                let result = written.and_then(|saved| app.saved_elsewhere(ix, saved, None, w, cx));
                app.wrote(ix, Reason::Manual, result, w, cx);
            });
        })
        .detach();
    }

    /// The file whose conflict the active comparison settles.
    pub(in crate::workbench) fn active_conflict(&self) -> Option<&Path> {
        match self.front_tab()? {
            Tab::Diff(diff, _) => diff.conflict.as_deref(),
            _ => None,
        }
    }

    /// Keep one of the two versions, close the comparison and go back to the
    /// file. `version` names a comparison that isn't the active one.
    pub(in crate::workbench) fn settle_conflict(
        &mut self,
        id: &str,
        version: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let named = |tab: &Tab| matches!(tab, Tab::Diff(diff, _) if Some(diff.version) == version);
        let ix = (self.tabs.iter().position(named)).unwrap_or_else(|| self.front_index());
        let Some(Tab::Diff(diff, _)) = self.tabs.get(ix) else {
            return;
        };
        let Some(path) = diff.conflict.clone() else {
            return;
        };
        let comparison = self.tabs[ix].tab_id();
        if let Some(ix) = self.index(&path) {
            if id == ACCEPT {
                if self.overwrite_there(ix, Fix::Overwrite, w, cx) {
                    // A message follows if it fails.
                } else if let Err(error) =
                    self.save_over(ix, None, document::Existing::Anything, w, cx)
                {
                    return self.save_failed(ix, &error, false, false, cx);
                }
            } else {
                self.revert_now(vec![ix], w, cx);
            }
        }
        self.close_tabs(&[comparison], true, w, cx);
        if let Some(ix) = self.index(&path) {
            self.activate(ix, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context as _;

    fn io(kind: ErrorKind) -> anyhow::Error {
        let failed = Err::<(), _>(std::io::Error::from(kind));
        failed.context("Cannot write").unwrap_err()
    }

    #[test]
    fn a_failed_save_has_a_cause() {
        let denied = io(ErrorKind::PermissionDenied);
        let cause = |error: &anyhow::Error| Cause::of(error, false, true);
        assert_eq!(cause(&document::Conflict.into()), Some(Cause::Newer));
        assert_eq!(cause(&document::Locked.into()), Some(Cause::Locked));
        assert_eq!(cause(&elevated::Declined.into()), Some(Cause::Denied));
        assert_eq!(cause(&denied), Some(Cause::Denied));
        assert_eq!(Cause::of(&denied, true, true), Some(Cause::Kept));
        // More rights do not help a file that is not there.
        assert!(matches!(
            Cause::of(&denied, false, false),
            Some(Cause::Other(_))
        ));
        let full = cause(&io(ErrorKind::StorageFull)).unwrap();
        assert!(matches!(&full, Cause::Other(why) if why.starts_with("Cannot write: ")));
        // Another try would not change this.
        assert_eq!(cause(&anyhow::anyhow!("Open in another tab")), None);
    }

    #[test]
    fn every_cause_has_ways_out() {
        let labels = |cause: Cause| {
            let fixes = cause.fixes(false).into_iter();
            fixes.map(|(label, _)| label).collect::<Vec<_>>()
        };
        let who = BOSS[0];
        assert_eq!(labels(Cause::Newer), ["Compare", "Overwrite"]);
        assert_eq!(labels(Cause::Locked), ["Overwrite", "Save As...", "Revert"]);
        assert_eq!(labels(Cause::Kept)[0], format!("Overwrite as {who}..."));
        assert_eq!(labels(Cause::Denied)[0], format!("Retry as {who}..."));
        let other = Cause::Other("The disk is full".into());
        assert_eq!(
            other.text("a.txt"),
            "Failed to save 'a.txt': The disk is full"
        );
        assert_eq!(
            other.fixes(true)[0],
            ("Retry".into(), Fix::Retry { raw: true })
        );
    }
}
