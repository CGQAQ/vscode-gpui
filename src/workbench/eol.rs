//! The editor always contains LF. EOL conversions only affect serialization,
//! the extension model and dirty state. Never rewrite a rope to toggle EOL.
use super::*;
use crate::workbench::locale::say;

pub(super) const COMMAND: &str = "workbench.action.editor.changeEOL";

impl settings::Settings {
    pub(super) fn default_crlf(&self, path: Option<&Path>, language: &str) -> bool {
        match self.at(path, "files.eol", language).as_str() {
            Some("\r\n") => true,
            Some("\n") => false,
            // Only files of this computer follow its system.
            _ => (self.crlf_there)
                .filter(|_| !path.is_some_and(Path::is_absolute))
                .unwrap_or(cfg!(windows)),
        }
    }
}

pub(super) struct Menu {
    editor: gpui::EntityId,
    version: u64,
    crlf: bool,
    request: Option<u64>,
}

impl Menu {
    pub fn current(&self) -> usize {
        self.crlf as usize
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        for (i, name) in ["LF", "CRLF"].iter().enumerate() {
            add(
                i,
                name,
                if i == self.current() {
                    say("Current")
                } else {
                    ""
                },
            );
        }
    }

    pub fn reply(&self, app: &Workbench, ok: bool) {
        if let Some(id) = self.request {
            app.reply(id, ok, Value::Null);
        }
    }

    pub fn submit(
        &self,
        item: Option<usize>,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let ok = if let Some(i @ 0..=1) = item
            && let Some(menu) = Menu::active(app, None, cx)
            && menu.editor == self.editor
            && menu.version == self.version
        {
            app.change_eol(app.active, i == 1, w, cx);
            true
        } else {
            false
        };
        self.reply(app, ok);
    }

    fn active(app: &Workbench, request: Option<u64>, cx: &gpui::App) -> Option<Self> {
        let (editor, text, version, crlf) = match app.tabs.get(app.active)? {
            Tab::Doc(d) => (&d.editor, &d.text, d.version, d.crlf),
            Tab::Virtual(d) if d.writable => (&d.editor, &d.text, d.version, d.crlf),
            _ => return None,
        };
        let state = editor.read(cx);
        (state.is_editable() && !state.is_composing() && state.value() == *text).then(|| Self {
            editor: editor.entity_id(),
            version,
            crlf,
            request,
        })
    }
}

/// The text behind a page, which takes the steps of the page back.
#[derive(Clone)]
pub(super) struct Behind {
    app: gpui::WeakEntity<Workbench>,
    editor: Entity<EditorState>,
}

impl Behind {
    pub fn new(editor: &Entity<EditorState>, cx: &Context<Workbench>) -> Self {
        Self {
            app: cx.weak_entity(),
            editor: editor.clone(),
        }
    }

    pub fn replay(&self, action: &dyn gpui::Action, w: &mut Window, cx: &mut gpui::App) {
        let set = |behind, cx: &mut gpui::App| {
            let _ = (self.app).update(cx, |app, _| app.linked_undo.behind = behind);
        };
        set(Some(self.editor.clone()), cx);
        let focus = self.editor.focus_handle(cx);
        focus.dispatch_action(action, w, cx);
        set(None, cx);
    }
}

impl Tab {
    pub(super) fn eol_state(&mut self) -> Option<(&mut bool, &mut document::EolHistory)> {
        match self {
            Self::Doc(d) => Some((&mut d.crlf, &mut d.eol_history)),
            Self::Custom(editor) => editor
                .document
                .as_deref_mut()
                .map(|d| (&mut d.crlf, &mut d.eol_history)),
            Self::Virtual(d) if d.writable => {
                let doc: &mut Document = d;
                Some((&mut doc.crlf, &mut doc.eol_history))
            }
            _ => None,
        }
    }
}

impl Workbench {
    pub(super) fn choose_eol(
        &mut self,
        request: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(menu) = Menu::active(self, request, cx) {
            self.pick(Picker::Eol(menu), w, cx);
        } else if let Some(id) = request {
            self.reply(id, false, Value::Null);
        }
    }

    pub(super) fn change_eol(
        &mut self,
        ix: usize,
        crlf: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((current, history)) = self.tabs[ix].eol_state()
            && *current != crlf
        {
            history.push();
            *current = crlf;
            if let Some(editor) = self.tabs[ix].editor() {
                // Separate text typed before and after this metadata edit.
                editor.update(cx, |state, cx| state.set_selections(state.selections(), cx));
            }
            self.publish_eol(ix, w, cx);
        }
    }

    pub(super) fn replay_eol(&mut self, undo: bool, w: &mut Window, cx: &mut Context<Self>) {
        cx.propagate();
        if self.is_replaying_linked() {
            return;
        }
        let resume = move |w: &mut Window, cx: &mut Context<Self>| {
            use gpui_kit::component::input::{Redo, Undo};
            if undo {
                w.dispatch_action(Box::new(Undo), cx);
            } else {
                w.dispatch_action(Box::new(Redo), cx);
            }
        };
        if self.undo_in_result(w, cx) {
            cx.stop_propagation();
            return resume(w, cx);
        }
        let behind = self.linked_undo.behind.clone();
        let is_behind = behind.is_some();
        let found = match behind {
            Some(editor) => self.text_editor_index(&editor).zip(Some(editor)),
            None => {
                // Another window can come to the front in this moment.
                let window = self.number_of(w).unwrap_or(groups::MAIN);
                let ix = match window == self.groups.front_window() {
                    true => Some(self.active),
                    false => self.groups.showing(self.groups.chosen_in(window)),
                };
                ix.and_then(|ix| Some((ix, self.tabs.get(ix)?.editor()?.clone())))
            }
        };
        let Some((ix, editor)) = found else {
            return;
        };
        if !(is_behind || editor.focus_handle(cx).is_focused(w))
            || !editor.read(cx).is_editable()
            || editor.read(cx).is_composing()
        {
            return;
        }
        if self.replays_linked(ix, undo, w, cx) {
            cx.stop_propagation();
            return;
        }
        if !is_behind && self.replay_ignored(undo, cx) {
            cx.stop_propagation();
            return;
        }
        self.before_replay(&editor, undo, w, cx);
        let Some((current, history)) = self.tabs[ix].eol_state() else {
            return;
        };
        history.drop_file_steps(undo);
        // Each GPUI replace_all is atomic. Continue through the linked
        // entries only after GPUI reaches the expected intermediate model.
        let more = history.continuation(undo);
        if history.replay(undo) {
            cx.stop_propagation();
            *current = !*current;
            self.publish_eol(ix, w, cx);
            if more.is_some() {
                resume(w, cx);
            }
        } else if history.pending() {
            // When the native undo stack is exhausted there won't be a
            // Change event. Avoid treating the next normal edit as replay.
            cx.defer_here(w, move |app, w, cx| {
                if let Some(tab) = app.tabs.get_mut(ix)
                    && tab.editor() == Some(&editor)
                {
                    let Some(text) = tab.text().map(|doc| &doc.text) else {
                        return;
                    };
                    let value = editor.read(cx).value();
                    if *text == value
                        && let Some((_, history)) = tab.eol_state()
                        && history.pending()
                    {
                        history.cancel();
                        return;
                    }
                    let goes_on =
                        is_behind || app.active == ix && editor.focus_handle(cx).is_focused(w);
                    if let Some(Some(destination)) = more
                        && goes_on
                        && document::EolHistory::reached(&value, destination)
                    {
                        resume(w, cx);
                    }
                }
            });
        }
    }

    fn publish_eol(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.publish_change(ix, &[], w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn explicit_eol_keeps_encoding_and_bom_and_guards_the_original_bytes() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        for encoding in [
            document::Encoding::Utf8,
            document::Encoding::Utf16Le,
            document::Encoding::Utf16Be,
        ] {
            let source = dir.path().join("source");
            let copy = dir.path().join(format!("copy-{encoding:?}"));
            let before = "\u{feff}😀\r\nline\r\n";
            let after = "\u{feff}😀\nline\n";
            fs::write(&source, encoding.encode(before)?)?;
            let disk = document::read(&source)?;
            let saved = document::save_eol(&source, &disk.text, &disk, false, false)?;
            assert!(!saved.crlf && saved.bom && saved.encoding == encoding);
            assert_eq!(
                fs::read(&source)?.as_slice(),
                encoding.encode(after)?.as_ref()
            );
            fs::write(&source, encoding.encode(before)?)?;
            assert!(document::save_eol(&source, &saved.text, &saved, false, true).is_err());
            assert!(document::save_eol(&copy, &saved.text, &saved, true, true)?.crlf);
            assert_eq!(
                fs::read(&copy)?.as_slice(),
                encoding.encode(before)?.as_ref()
            );
        }
        Ok(())
    }

    #[test]
    fn single_line_save_retains_the_explicit_mode_until_a_line_is_inserted() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("notes");
        let saved = document::save_eol(&file, "abc", &Default::default(), true, true)?;
        assert!(saved.crlf);
        assert_eq!(fs::read_to_string(&file)?, "abc");
        document::save(&file, "abc\nxyz", &saved, false)?;
        assert_eq!(fs::read_to_string(&file)?, "abc\r\nxyz");
        Ok(())
    }

    #[test]
    fn eol_defaults_respect_language_scope_and_auto() {
        let mut settings = settings::Settings::default();
        assert_eq!(settings.default_crlf(None, "rust"), cfg!(windows));
        settings.user = json!({"files.eol":"\n","[rust]":{"files.eol":"\r\n"}});
        assert!(settings.default_crlf(None, "rust"));
        assert!(!settings.default_crlf(None, "javascript"));
    }

    #[test]
    fn new_files_follow_the_system_that_they_are_for() {
        let here = std::env::temp_dir().join("a.txt");
        let there = crate::remote::path("ssh+box", "/work/a.txt").unwrap();
        for crlf in [true, false] {
            let mut settings = settings::Settings {
                crlf_there: Some(crlf),
                ..Default::default()
            };
            assert_eq!(settings.default_crlf(Some(&there), "plaintext"), crlf);
            assert_eq!(settings.default_crlf(None, "plaintext"), crlf);
            assert_eq!(
                settings.default_crlf(Some(&here), "plaintext"),
                cfg!(windows)
            );
            settings.user = json!({"files.eol":"\n"});
            assert!(!settings.default_crlf(Some(&there), "plaintext"));
        }
    }

    #[test]
    fn eol_metadata_undo_redo_and_new_edits() {
        let mut history = document::EolHistory::default();
        assert!(!history.replay(true));
        history.push();
        history.push();
        assert!(history.replay(true) && history.replay(true));
        assert!(!history.replay(true));
        assert!(history.replay(false));
        history.push();
        assert!(!history.replay(false));
    }
}
