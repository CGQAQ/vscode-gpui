//! Signature help has its own request lifetime. A completion list can be
//! dismissed or replaced while the user is still entering arguments.
use super::*;

pub(super) const CLOSE: &str = "closeParameterHints";
pub(super) const NEXT: &str = "showNextParameterHint";
pub(super) const PREVIOUS: &str = "showPrevParameterHint";

/// Commands for the shown signature.
pub(super) fn handles(id: &str) -> bool {
    matches!(id, CLOSE | NEXT | PREVIOUS)
}
use gpui::App;
use lsp_types::SignatureHelp;

#[derive(Default)]
pub(super) struct Signatures {
    pub open: String,
    pub retrigger: String,
    pub visible: Option<Hint>,
    next: u64,
    pending: Option<Query>,
    timer: Option<Task<()>>,
    trigger: Option<char>,
}

struct Query {
    id: u64,
    path: PathBuf,
    version: u64,
    position: Pos,
    selected: Option<usize>,
}

pub(super) struct Hint {
    pub session: u64,
    pub help: SignatureHelp,
    pub index: usize,
}

impl Workbench {
    fn signature_editor(&self, window: &Window, cx: &App) -> Option<&Document> {
        let doc = self.tabs.get(self.active)?.open_text()?;
        let state = doc.editor.read(cx);
        (self.picker.is_none()
            && doc.editor.focus_handle(cx).is_focused(window)
            && !state.is_composing()
            && state.selected_range().is_empty()
            && state.selections().len() == 1)
            .then_some(doc)
    }

    pub(super) fn dismiss_signature(&mut self, cx: &mut Context<Self>) -> bool {
        let mut dismissed = self.signatures.timer.take().is_some();
        self.signatures.trigger = None;
        if let Some(request) = self.signatures.pending.take() {
            self.send(json!({"type":"dismissSignature","session":request.id}));
            dismissed = true;
        }
        if let Some(hint) = self.signatures.visible.take() {
            self.send(json!({"type":"dismissSignature","session":hint.session}));
            cx.notify();
            dismissed = true;
        }
        dismissed
    }

    pub(super) fn refresh_signature(
        &mut self,
        typed: Option<char>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Without this setting only a command opens the hints.
        let typed = typed.filter(|_| {
            self.signature_editor(window, cx)
                .is_some_and(|doc| self.suggest_flag(doc, "editor.parameterHints.enabled", true))
        });
        // Keep the opening character across a burst of typing. The next
        // argument may already be present before the first provider runs.
        let hints = &mut self.signatures;
        if let Some(ch) = typed
            && (hints.open.contains(ch)
                || (hints.visible.is_some() && hints.retrigger.contains(ch)))
        {
            hints.trigger = Some(ch);
        }
        if hints.visible.is_none() && hints.trigger.is_none() {
            if hints.pending.is_some() {
                self.dismiss_signature(cx);
            }
            return;
        }
        if self.signature_editor(window, cx).is_none() {
            self.dismiss_signature(cx);
            return;
        }
        self.signatures.timer = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            let _ = this.update_here(cx, |app, window, cx| {
                app.request_signature(true, window, cx)
            });
        }));
    }

    pub(super) fn request_signature(
        &mut self,
        automatic: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.signatures.timer = None;
        if !automatic {
            self.signatures.trigger = None;
        }
        let Some(doc) = self.signature_editor(window, cx) else {
            self.dismiss_signature(cx);
            return;
        };
        let Some(path) = doc
            .key()
            .map(Path::to_owned)
            .filter(|_| self.host.is_some())
        else {
            return;
        };
        let position = doc.current_selection(cx).1;
        let version = doc.version;
        self.signatures.next += 1;
        let id = self.signatures.next;
        let previous = self.signatures.visible.as_ref();
        self.send(json!({
            "type":"signature", "session":id, "path":path, "version":version,
            "position":position, "automatic":automatic, "triggerCharacter":self.signatures.trigger,
            "previous":previous.map(|hint| hint.session),
            "activeSignature":previous.map(|hint| hint.index),
        }));
        self.signatures.pending = Some(Query {
            id,
            path,
            version,
            position,
            selected: previous.map(|hint| hint.index),
        });
    }

    pub(super) fn accept_signature(
        &mut self,
        session: u64,
        path: &Path,
        version: u64,
        help: SignatureHelp,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(query) = self.signatures.pending.take_if(|query| query.id == session) else {
            // A provider can be disposed while its last result is visible.
            if help.signatures.is_empty()
                && self
                    .signatures
                    .visible
                    .as_ref()
                    .is_some_and(|hint| hint.session == session)
            {
                self.signatures.visible = None;
                cx.notify();
            }
            return;
        };
        if query.path != path
            || query.version != version
            || !self.signature_editor(window, cx).is_some_and(|doc| {
                doc.key() == Some(path)
                    && doc.version == version
                    && doc.current_selection(cx).1 == query.position
            })
        {
            self.send(json!({"type":"dismissSignature","session":session}));
            return;
        }
        self.signatures.trigger = None;
        // The user can cycle overloads while a slow provider is running.
        let index = self
            .signatures
            .visible
            .as_ref()
            .map(|hint| hint.index)
            .filter(|&index| Some(index) != query.selected && index < help.signatures.len())
            .unwrap_or(help.active_signature.unwrap_or_default() as usize);
        self.signatures.visible = (index < help.signatures.len()).then_some(Hint {
            session,
            help,
            index,
        });
        cx.notify();
    }

    pub(super) fn cycle_signature(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        let around = match self.tabs.get(self.active).and_then(Tab::open_text) {
            Some(doc) => self.suggest_flag(doc, "editor.parameterHints.cycle", true),
            _ => true,
        };
        let Some(hint) = &mut self.signatures.visible else {
            return false;
        };
        let count = hint.help.signatures.len();
        if count < 2 {
            return false;
        }
        let last = if forward { count - 1 } else { 0 };
        if hint.index == last && !around {
            return self.dismiss_signature(cx);
        }
        hint.index = (hint.index + if forward { 1 } else { count - 1 }) % count;
        cx.notify();
        true
    }

    pub(super) fn signature_key(
        &mut self,
        key: &gpui::Keystroke,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut mods = key.modifiers;
        // The keys of text fields on macOS.
        let emacs = cfg!(target_os = "macos") && mods.control && matches!(&*key.key, "n" | "p");
        mods.control &= !emacs;
        if mods.control
            || mods.platform
            || mods.function
            || (self.signatures.visible.is_none()
                && self.signatures.pending.is_none()
                && self.signatures.timer.is_none())
            || self.signature_editor(window, cx).is_none()
        {
            return false;
        }
        match key.key.as_str() {
            "escape" => self.dismiss_signature(cx),
            "up" | "down" if !mods.shift => self.cycle_signature(key.key == "down", cx),
            "n" | "p" if emacs && !mods.modified() => self.cycle_signature(key.key == "n", cx),
            _ => false,
        }
    }

    pub(super) fn signature_command(&mut self, id: &str, cx: &mut Context<Self>) {
        match id {
            CLOSE => self.dismiss_signature(cx),
            _ => self.cycle_signature(id == NEXT, cx),
        };
    }
}
