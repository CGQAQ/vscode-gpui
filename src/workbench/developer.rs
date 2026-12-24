//! Tools for people who write extensions or look for a problem.
use super::*;
use gpui::{App, KeystrokeEvent, Subscription};

mod areas;
mod bisect;
mod context_keys;
mod grammar_log;
pub(super) mod hunt;
mod key_log;
mod overlay;
pub(super) mod processes;
mod records;
pub(super) mod report;
pub(super) mod running;
pub(super) mod screencast;
pub(crate) mod startup;
pub(super) mod status;
mod tokens;
pub(super) mod tool;

pub(super) const TOKENS: &str = "editor.action.inspectTMScopes";
pub(super) const KEYS: &str = "workbench.action.inspectContextKeys";
pub(super) const KEY_LOG: &str = "workbench.action.toggleKeybindingsLog";
pub(super) const SCREENCAST: &str = "workbench.action.toggleScreencastMode";
pub(super) const STORAGE: &str = "workbench.action.logStorage";
pub(super) const COPIES: &str = "workbench.action.logWorkingCopies";
pub(super) const STARTUP: &str = "perfview.show";
pub(super) use grammar_log::START as GRAMMARS;

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        TOKENS | GRAMMARS | KEYS | KEY_LOG | SCREENCAST | STORAGE | COPIES | STARTUP
    ) || id == processes::OPEN
        || report::handles(id)
        || id == report::TAKE
        || running::handles(id)
        || hunt::handles(id)
}

#[derive(Default)]
pub(super) struct Developer {
    pub marks: startup::Marks,
    tokens: Option<tokens::Inspector>,
    session: u64,
    keys: key_log::Log,
    cast: screencast::Cast,
    /// What the key does that is on its way.
    press: Option<menus::pressed::Pressed>,
    after: Option<Subscription>,
    /// The next click chooses a part of the window. The mouse is there.
    picking: Option<Option<[f32; 2]>>,
    context: BTreeMap<String, String>,
    place: String,
    pub running: running::State,
    pub processes: processes::State,
    pub report: Option<Box<report::Form>>,
    hunt: Option<hunt::Hunt>,
    /// The file with what the grammars do.
    grammar_log: Option<PathBuf>,
}

impl Developer {
    pub fn new() -> Self {
        let mut this = Self::default();
        this.marks.set(startup::NEW);
        this
    }
}

impl Workbench {
    pub(super) fn developer_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match id {
            TOKENS => self.toggle_token_inspector(cx),
            GRAMMARS => self.start_grammar_log(w, cx),
            KEYS => self.pick_context(cx),
            KEY_LOG => self.toggle_key_log(w, cx),
            SCREENCAST => self.toggle_screencast(cx),
            STORAGE => self.log_storage(w, cx),
            COPIES => self.log_working_copies(w, cx),
            processes::OPEN => self.show_processes(w, cx),
            _ if report::handles(id) => self.open_report(id, &Value::Null, w, cx),
            report::TAKE => self.take_report_picture(Duration::ZERO, w, cx),
            _ if running::handles(id) => self.running_command(id, w, cx),
            _ if hunt::handles(id) => self.hunt_command(id, w, cx),
            _ => self.show_startup(w, cx),
        }
    }

    /// A new extension host knows nothing about the one before it.
    pub(super) fn tools_lose_host(&mut self) {
        self.running_host_gone();
        self.developer.grammar_log = None;
    }

    pub(super) fn tools_get_host(&mut self) {
        if self.tool_page(tool::Kind::Running).is_some() {
            self.send(json!({"type":"runtimeInfo"}));
        }
        self.report_gets_host();
    }

    pub(super) fn sync_developer(&mut self, cx: &mut Context<Self>) {
        self.developer.marks.set(startup::DRAWN);
        self.sync_token_inspector(cx);
    }

    /// A key before anything else sees it. Tells whether it is used up.
    pub(super) fn developer_key(
        &mut self,
        event: &KeystrokeEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = &event.keystroke;
        if key.key == "escape" && !key.modifiers.modified() {
            if self.developer.picking.take().is_some() {
                cx.notify();
                return true;
            }
            if let Some(card) = &self.developer.tokens
                && self.picker.is_none()
                && card.editor.focus_handle(cx).is_focused(w)
            {
                self.developer.tokens = None;
                cx.notify();
                return true;
            }
        }
        let on = self.developer.keys.on || self.developer.cast.on;
        // A tap of a modifier alone means nothing here.
        let alone = ["shift", "control", "alt", "platform", "function"].contains(&key.key.as_str());
        self.developer.press = (on && !alone).then(|| self.pressed(key, w, cx));
        false
    }

    /// Follows the keys only while a tool needs them. This runs after the
    /// rules of the app, which take what they use.
    fn watch_keys(&mut self, cx: &mut Context<Self>) {
        self.developer.press = None;
        if !self.developer.keys.on && !self.developer.cast.on {
            self.developer.after = None;
            return;
        }
        if self.developer.after.is_some() {
            return;
        }
        let owner = cx.weak_entity();
        self.developer.after = Some(cx.intercept_keystrokes(move |event, w, cx| {
            if view::popup_menu::workbench_of(w, cx).as_ref() != Some(&owner) {
                return;
            }
            let taken = w.default_prevented();
            let _ = owner.update(cx, |app, cx| {
                let Some(pressed) = app.developer.press.take() else {
                    return;
                };
                if app.developer.cast.on {
                    app.cast_key(&event.keystroke, &pressed, cx);
                }
                if app.developer.keys.on {
                    app.log_key(&event.keystroke, &pressed, taken, w, cx);
                }
            });
        }));
    }
}

#[cfg(feature = "smoke")]
impl Workbench {
    pub(super) fn token_text(&self, cx: &App) -> Option<String> {
        let card = self.developer.tokens.as_ref()?;
        let (token, count, parts) = card.content(cx)?;
        let rows = parts.iter().flatten();
        let rows = rows.map(|(name, value)| format!("{name}: {}", value.replace('\n', "|")));
        Some(format!(
            "{token} {count}\n{}",
            rows.collect::<Vec<_>>().join("\n")
        ))
    }

    pub(super) fn cast_text(&self) -> String {
        let chips = self.developer.cast.chips.iter().map(|chip| match chip {
            screencast::Chip::Title(text) => text.clone(),
            screencast::Chip::Key(text) => format!("[{text}]"),
        });
        chips.collect::<Vec<_>>().join(" ")
    }

    pub(super) fn cast_mouse(&self) -> Option<([f32; 2], bool)> {
        self.developer.cast.mouse
    }
}
