//! File references stay with the draft until the user sends it to a participant.
//! Never expand the references into prompt text or infer paths from the prompt.
use super::*;
use gpui::App;
use serde::Serialize;

const LIMIT: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
struct Selection {
    start: Pos,
    end: Pos,
    #[serde(skip)]
    editor: gpui::EntityId,
}

#[derive(Clone, Serialize)]
pub(in crate::workbench) struct Attachment {
    path: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    range: Option<Selection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<u64>,
}

impl Attachment {
    fn file(path: PathBuf) -> Option<Self> {
        (path.is_absolute() && path.to_str().is_some()).then_some(Self {
            path,
            range: None,
            version: None,
        })
    }

    fn selection(doc: &Document, cx: &App) -> Option<Self> {
        let mut reference = Self::file(doc.path.clone()?)?;
        let (a, b) = doc.current_selection(cx);
        let (start, end) = if a == b {
            // Like Add Selection to Chat, use the current line for a caret.
            let start = Pos {
                line: a.line,
                character: 0,
            };
            let rope = doc.editor.read(cx).text();
            let next = Pos {
                line: a.line + 1,
                character: 0,
            };
            (start, Pos::at(rope, next.byte(rope)))
        } else {
            (a.min(b), a.max(b))
        };
        if start == end {
            return None;
        }
        reference.range = Some(Selection {
            start,
            end,
            editor: doc.editor.entity_id(),
        });
        reference.version = Some(doc.version);
        Some(reference)
    }

    pub(in crate::workbench) fn label(&self) -> String {
        let file = name(&self.path);
        match self.range {
            None => file,
            Some(Selection { start, end, .. }) => {
                let first = start.line + 1;
                let last = end.line + usize::from(end.character > 0);
                if first == last {
                    format!("{file}:{first}")
                } else {
                    format!("{file}:{first}–{last}")
                }
            }
        }
    }

    pub(in crate::workbench) fn detail(&self) -> String {
        let mut text = self.path.display().to_string();
        if let Some(Selection { start, end, .. }) = self.range {
            text.push_str(&format!(
                " · {}:{} to {}:{}",
                start.line + 1,
                start.character + 1,
                end.line + 1,
                end.character + 1
            ));
        }
        text
    }

    fn same_reference(&self, other: &Self) -> bool {
        let extent = |a: &Self| a.range.map(|r| (r.start, r.end));
        self.path == other.path && extent(self) == extent(other)
    }

    fn current(&self, tabs: &[Tab], cx: &App) -> bool {
        let Some(range) = self.range else {
            return true;
        };
        tabs.iter().filter_map(Tab::doc).any(|doc| {
            doc.path.as_ref() == Some(&self.path)
                && doc.editor.entity_id() == range.editor
                && Some(doc.version) == self.version
                && doc.editor.read(cx).value() == doc.text
        })
    }
}

#[derive(Clone)]
pub(in crate::workbench) enum Choice {
    Browse,
    Tools,
    Selection(Attachment),
    File(Attachment),
}

impl Choice {
    pub(in crate::workbench) fn labels(&self) -> (String, String) {
        match self {
            Self::Tools => (
                "Tools…".into(),
                "Choose a tool by name and publisher".into(),
            ),
            Self::Browse => ("Files…".into(), "Choose one or more local files".into()),
            Self::Selection(item) => (format!("Selection · {}", item.label()), item.detail()),
            Self::File(item) => (item.label(), item.detail()),
        }
    }
}

impl Session {
    fn attach(&mut self, item: Attachment) -> bool {
        if let Some(old) = self
            .attachments
            .iter_mut()
            .find(|old| old.same_reference(&item))
        {
            // Reattaching after an edit explicitly refreshes a stale selection.
            *old = item;
        } else if self.attachments.len() < LIMIT {
            self.attachments.push(item);
        } else {
            return false;
        }
        true
    }
}

impl Workbench {
    pub(super) fn context_choices(&self, cx: &App) -> Vec<Choice> {
        let mut items = vec![Choice::Browse];
        if let Some(doc) = self.tabs.get(self.active).and_then(Tab::doc)
            && let Some(item) = Attachment::selection(doc, cx)
        {
            items.push(Choice::Selection(item));
        }
        let mut seen = std::collections::HashSet::new();
        for tab in self
            .tabs
            .get(self.active)
            .into_iter()
            .chain(self.tabs.iter())
        {
            let Some(doc) = tab.doc().filter(|d| !d.preloaded) else {
                continue;
            };
            if let Some(path) = &doc.path
                && seen.insert(path)
                && let Some(item) = Attachment::file(path.clone())
            {
                items.push(Choice::File(item));
            }
        }
        if !self.chat.tools.is_empty() {
            items.push(Choice::Tools);
        }
        items
    }

    pub(in crate::workbench) fn attach_to_chat(
        &mut self,
        command: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust(cx) {
            return;
        }
        self.open_chat(w, cx);
        if self.disable_extensions {
            return;
        }
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        match command {
            "workbench.action.chat.attachContext" => self.chat_menu(Menu::Context, w, cx),
            "workbench.action.chat.attachSelection" => {
                if let Some(item) = doc.and_then(|d| Attachment::selection(d, cx)) {
                    self.add_context([item], w, cx);
                } else {
                    self.message("warn", "Select text in a local file to attach it.", cx);
                }
            }
            _ => {
                if let Some(item) = doc.and_then(|d| d.path.clone()).and_then(Attachment::file) {
                    self.add_context([item], w, cx);
                } else {
                    self.browse_context(w, cx);
                }
            }
        }
    }

    pub(super) fn choose_context(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        match self.chat.context_choices.get(index).cloned() {
            Some(Choice::Browse) => self.browse_context(w, cx),
            Some(Choice::Tools) => self.chat_menu(Menu::Tools, w, cx),
            Some(Choice::File(item) | Choice::Selection(item)) => self.add_context([item], w, cx),
            None => {}
        }
    }

    fn browse_context(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach".into()),
        });
        let session = self.chat.current.id;
        let input = self.chat.input.entity_id();
        cx.spawn_in(w, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picker.await else {
                return;
            };
            let _ = this.update_in(cx, |app, w, cx| {
                // Do not attach into a different draft or across a workspace restart.
                if app.chat.current.id == session
                    && app.chat.input.entity_id() == input
                    && app.trust.trusted
                {
                    app.add_context(paths.into_iter().filter_map(Attachment::file), w, cx);
                }
            });
        })
        .detach();
    }

    fn add_context(
        &mut self,
        items: impl IntoIterator<Item = Attachment>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for item in items {
            if !self.chat.current.attach(item) {
                self.message(
                    "warn",
                    "Attach up to 16 files or selections per message.",
                    cx,
                );
                break;
            }
        }
        if self.secondary.visible && self.secondary.chat {
            w.focus(&self.chat.input.focus_handle(cx), cx);
        }
        cx.notify();
    }

    pub(in crate::workbench) fn remove_context(
        &mut self,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = &mut self.chat.current;
        let files = draft.attachments.len();
        if index < files {
            draft.attachments.remove(index);
        } else if index - files < draft.tools.len() {
            draft.tools.remove(index - files);
        }
        w.focus(&self.chat.input.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn take_context(
        &mut self,
        participant: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<Vec<Attachment>> {
        let items = &self.chat.current.attachments;
        if (!items.is_empty() || !self.chat.current.tools.is_empty()) && participant.is_none() {
            self.message(
                "warn",
                "Choose a chat participant with @ or remove the attachments.",
                cx,
            );
            return None;
        }
        if let Some(stale) = items.iter().find(|item| !item.current(&self.tabs, cx)) {
            self.message(
                "warn",
                format!(
                    "{} changed or closed. Remove the selection and attach it again.",
                    stale.label()
                ),
                cx,
            );
            return None;
        }
        Some(std::mem::take(&mut self.chat.current.attachments))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_references_are_bounded_unique_and_contain_no_file_contents() {
        let mut session = Session::default();
        let root = std::env::current_dir().unwrap();
        assert!(Attachment::file("relative".into()).is_none());
        for n in 0..LIMIT {
            let path = root.join(format!("{n}.txt"));
            let item = Attachment::file(path.clone()).unwrap();
            assert_eq!(json!(item), json!({"path":path}));
            assert!(session.attach(item.clone()));
            assert!(session.attach(item));
        }
        assert!(!session.attach(Attachment::file(root.join("extra")).unwrap()));
        assert_eq!(session.attachments.len(), LIMIT);
    }
}
