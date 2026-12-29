//! The field for the message of the next commit.
use super::*;
use gpui_kit::component::input::TextareaState;

pub(in crate::workbench) struct CommitBox {
    pub input: Entity<TextareaState>,
    pub running: bool,
    /// What the field started with, such as the message of a merge.
    pub template: String,
    /// The message whose note somebody closed.
    pub hides_note: Option<SharedString>,
    placeholder: String,
}

/// VS Code names the branch, so that nobody commits to a wrong one.
fn placeholder(branch: &str) -> String {
    let key = if cfg!(target_os = "macos") {
        "⌘Enter"
    } else {
        "Ctrl+Enter"
    };
    let text = match branch.is_empty() {
        true => format!("Message ({key} to commit)"),
        false => format!("Message ({key} to commit on \"{branch}\")"),
    };
    crate::workbench::locale::phrase(&text).into_owned()
}

impl CommitBox {
    pub(in crate::workbench) fn new(w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let placeholder = placeholder("");
        let input = cx.new(|cx| {
            TextareaState::new(w, cx)
                .auto_grow(1, 10)
                .placeholder(placeholder.clone())
        });
        cx.subscribe(&input, |app, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(root) = app.field_with(|field| *field == input) {
                    let root = root.to_owned();
                    let text = input.read(cx).value();
                    app.tell_message(&root, &text);
                    app.note_message(("Git".into(), root), &text);
                }
                cx.notify();
            }
        })
        .detach();
        Self {
            input,
            running: false,
            template: String::new(),
            hides_note: None,
            placeholder,
        }
    }
}

impl Workbench {
    /// Called for each frame, so that the field fits what is checked out.
    pub(in crate::workbench) fn sync_commit_box(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.git.branch.is_empty() || self.git_commit.running {
            return;
        }
        let placeholder = placeholder(&self.git.branch);
        if self.git_commit.placeholder != placeholder {
            self.git_commit.placeholder.clone_from(&placeholder);
            let input = self.git_commit.input.clone();
            input.update(cx, |input, cx| input.set_placeholder(placeholder, w, cx));
        }
        let template = &self.git.progress.template;
        if self.git_commit.template == *template {
            return;
        }
        // Somebody could have written another message already.
        let template = template.clone();
        let old = std::mem::replace(&mut self.git_commit.template, template.clone());
        let shown = self.git_commit.input.read(cx).value();
        if shown.is_empty() || shown.as_ref() == old {
            self.fill_commit_message(template, w, cx);
        }
    }

    pub(super) fn fill_commit_message(
        &mut self,
        text: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.git_commit.input.clone();
        let before = input.read(cx).value();
        input.update(cx, |input, cx| input.set_value(text.clone(), w, cx));
        self.message_replaced(self.git_place(), &before, &text);
        self.tell_message(self.git_root(), &text);
        cx.notify();
    }
}
