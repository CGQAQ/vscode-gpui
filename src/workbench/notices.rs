//! The messages of a window. New ones show up for some seconds, a list keeps
//! all of them until they are cleared, and the user decides who may disturb.
use super::*;
use crate::workbench::locale::phrase;
use gpui::{ClipboardItem, Keystroke, OperatingSystem, ScrollHandle};
use std::{cell::RefCell, collections::BTreeSet, time::Instant};

pub(super) mod model;
mod stored;
pub(super) mod text;

use super::{source_control::finding::Note, terminals::notes::Over};
use model::{Act, Button, Control, Go, Level, List, Notice, Owner, Source};
use stored::Quiet;
use text::Text;

pub(super) const SHOW: &str = "notifications.showList";
pub(super) const HIDE: &str = "notifications.hideList";
pub(super) const TOGGLE: &str = "notifications.toggleList";
pub(super) const CLEAR_ALL: &str = "notifications.clearAll";
pub(super) const DISTURB: &str = "notifications.toggleDoNotDisturbMode";
pub(super) const DISTURB_BY: &str = "notifications.toggleDoNotDisturbModeBySource";
pub(super) const HIDE_TOASTS: &str = "notifications.hideToasts";
pub(super) const FOCUS_TOASTS: &str = "notifications.focusToasts";
pub(super) const NEXT: &str = "notifications.focusNextToast";
pub(super) const PREVIOUS: &str = "notifications.focusPreviousToast";
pub(super) const FIRST: &str = "notifications.focusFirstToast";
pub(super) const LAST: &str = "notifications.focusLastToast";
pub(super) const CLEAR: &str = "notification.clear";
pub(super) const EXPAND: &str = "notification.expand";
pub(super) const COLLAPSE: &str = "notification.collapse";
pub(super) const TOGGLE_ONE: &str = "notification.toggle";
pub(super) const ACCEPT: &str = "notification.acceptPrimaryAction";

const POSITION: &str = "workbench.notifications.position";
const IN_TITLE: &str = "workbench.notifications.showInTitleBar";

/// The place, its command and its name.
pub(super) const PLACES: [(&str, &str, &str); 3] = [
    (
        "bottom-right",
        "workbench.action.setNotificationsPosition.bottomRight",
        "Bottom Right",
    ),
    (
        "bottom-left",
        "workbench.action.setNotificationsPosition.bottomLeft",
        "Bottom Left",
    ),
    (
        "top-right",
        "workbench.action.setNotificationsPosition.topRight",
        "Top Right",
    ),
];

/// A list with checkboxes looks like the ones of extensions, whose numbers
/// start at the other end.
const PICK: u64 = u64::MAX - 32;

/// Operations that end at once would flash.
const LEAST: Duration = Duration::from_millis(800);
/// Operations of the window that end within this time are not worth a word.
const SOON: Duration = Duration::from_millis(150);
/// The icon of a view shows a clock after this time.
const CLOCK: Duration = Duration::from_millis(300);

/// The toolbar of the list.
pub(super) const CENTER: &str = "notification-center";

pub(super) fn handles(id: &str) -> bool {
    id.starts_with("notifications.")
        || id.starts_with("notification.")
        || PLACES.iter().any(|(_, command, _)| *command == id)
}

pub(super) fn is_pick(request: u64) -> bool {
    request == PICK
}

/// The keys while messages are visible.
pub(super) fn keys(os: OperatingSystem) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mac = os == OperatingSystem::Mac;
    let pick = move |on_mac, other| if mac { on_mac } else { other };
    [
        (HIDE, "escape"),
        (HIDE_TOASTS, "escape"),
        (NEXT, "down"),
        (PREVIOUS, "up"),
        (FIRST, "pageup"),
        (FIRST, "home"),
        (LAST, "pagedown"),
        (LAST, "end"),
        (COLLAPSE, "left"),
        (EXPAND, "right"),
        (TOGGLE_ONE, "space"),
        (TOGGLE_ONE, "enter"),
        (CLEAR, pick("cmd-backspace", "delete")),
        (ACCEPT, pick("cmd-shift-a", "ctrl-shift-a")),
    ]
    .into_iter()
}

fn go(id: &str) -> Option<Go> {
    Some(match id {
        NEXT => Go::Next,
        PREVIOUS => Go::Previous,
        FIRST => Go::First,
        LAST => Go::Last,
        _ => return None,
    })
}

/// What the menus of messages do.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) enum NoticeAction {
    /// Whether a source is quiet from now on.
    Mute(String, bool),
    Manage(String),
    Copy(u64),
    /// Something that only one message offers.
    More(u64, usize),
}

pub(super) struct Notices {
    pub list: List,
    pub focus: FocusHandle,
    pub scroll: ScrollHandle,
    /// Which texts have no room on one line.
    pub cut: RefCell<BTreeSet<u64>>,
    pub hovered: Option<u64>,
    quiet: Quiet,
    /// The sources in the open list of them.
    choosing: Vec<String>,
    timers: BTreeMap<u64, Task<()>>,
    /// When the operations of extensions began.
    began: BTreeMap<u64, Instant>,
    /// What the developer tools asked when the user closed the question.
    pub closed: Option<String>,
    #[cfg(feature = "smoke")]
    told: Option<u64>,
}

impl Notices {
    pub fn new(cx: &mut Context<Workbench>) -> Self {
        Self {
            list: Default::default(),
            focus: cx.focus_handle().tab_stop(true),
            scroll: Default::default(),
            cut: Default::default(),
            hovered: None,
            quiet: read_quiet().unwrap_or_default(),
            choosing: vec![],
            timers: Default::default(),
            began: Default::default(),
            closed: None,
            #[cfg(feature = "smoke")]
            told: None,
        }
    }

    pub fn is_muted(&self) -> bool {
        self.quiet.do_not_disturb
    }

    pub fn is_cut(&self, id: u64) -> bool {
        self.cut.borrow().contains(&id)
    }

    /// What the keyboard can reach inside of the focused message.
    fn controls(&self) -> Vec<Control> {
        let notice = self.list.at().and_then(|id| self.list.get(id));
        notice.map_or(vec![], |notice| notice.controls(self.is_cut(notice.id)))
    }

    pub fn control(&self) -> Option<Control> {
        let slot = self.list.slot.checked_sub(1)?;
        self.controls().get(slot).copied()
    }
}

fn read_quiet() -> anyhow::Result<Quiet> {
    stored::read(&settings::profile()?)
}

impl Workbench {
    /// Tells the user something. The log has it as well.
    pub(super) fn message(&mut self, level: &str, text: impl Into<String>, cx: &mut Context<Self>) {
        let text = text.into();
        let text = phrase(&crate::remote::legible(&text)).into_owned();
        self.tell(level, Text::plain(text), None, Owner::Nobody, cx);
    }

    /// What an extension wants to tell. A request ends with the message.
    pub(super) fn extension_message(
        &mut self,
        request: Option<u64>,
        level: &str,
        text: String,
        source: Option<Source>,
        cx: &mut Context<Self>,
    ) {
        let text = match &source {
            Some(_) => Text::linked(text),
            None => Text::plain(phrase(&text).into_owned()),
        };
        let owner = request.map_or(Owner::Nobody, Owner::Question);
        self.tell(level, text, source, owner, cx);
    }

    fn tell(
        &mut self,
        level: &str,
        text: Text,
        source: Option<Source>,
        owner: Owner,
        cx: &mut Context<Self>,
    ) {
        let importance = match Level::new(level) {
            Level::Error => output::ERROR,
            Level::Warning => output::WARNING,
            Level::Info => output::INFO,
        };
        self.log_as(importance, text.raw.clone());
        let mut notice = Notice::new(Level::new(level), text);
        notice.source = source;
        notice.owner = owner;
        #[cfg(feature = "smoke")]
        if !self.keeps_quiet(&notice) {
            self.toast = Some((level.to_owned(), notice.text.raw.clone()));
            let id = self.post(notice, cx);
            // Many at once appear in the list only, but workflows see them.
            self.notices.told = self.notices.list.is_toast(id).then_some(id);
            return;
        }
        self.post(notice, cx);
    }

    /// Something for the list only, which nobody has to see at once.
    pub(super) fn list_message(&mut self, level: &str, text: String, cx: &mut Context<Self>) {
        let mut notice = Notice::new(Level::new(level), Text::plain(phrase(&text).into_owned()));
        notice.silent = true;
        self.post(notice, cx);
    }

    /// A question of an extension that does not need an answer right now.
    pub(super) fn ask_in_corner(
        &mut self,
        request: u64,
        level: &str,
        text: String,
        source: Option<Source>,
        answers: Vec<host::PickItem>,
        cx: &mut Context<Self>,
    ) {
        let buttons = answers.into_iter().map(|item| Button {
            label: item.label,
            act: Act::Answer(item.handle as u64),
        });
        let mut notice = Notice::new(Level::new(level), Text::linked(text));
        notice = notice.with_buttons(buttons.collect());
        notice.source = source;
        notice.owner = Owner::Question(request);
        self.post(notice, cx);
    }

    /// An extension does not wait for an answer any more.
    pub(super) fn withdraw_question(&mut self, request: u64, cx: &mut Context<Self>) {
        self.drop_owned(Owner::Question(request), cx);
    }

    pub(super) fn drop_owned(&mut self, owner: Owner, cx: &mut Context<Self>) {
        if let Some(id) = self.notices.list.owned(owner) {
            self.notices.list.remove(id);
            cx.notify();
        }
    }

    /// Says something else about the same thing.
    pub(super) fn replace_notice(
        &mut self,
        mut notice: Notice,
        owner: Owner,
        cx: &mut Context<Self>,
    ) {
        self.drop_owned(owner, cx);
        notice.owner = owner;
        self.post(notice, cx);
    }

    pub(super) fn is_hidden_for_good(&self, message: &str) -> bool {
        self.notices.quiet.never.contains(message)
    }

    pub(super) fn hide_for_good(&mut self, message: &str, cx: &mut Context<Self>) {
        let hide = |quiet: &mut Quiet| {
            quiet.never.insert(message.to_owned());
        };
        self.change_quiet(hide, cx);
    }

    /// Whether only the list shows a message.
    fn keeps_quiet(&self, notice: &Notice) -> bool {
        if notice.owner == Owner::Tools || notice.urgent {
            return false;
        }
        let zen = notice.level != Level::Error && self.zen_option("silentNotifications");
        zen || (self.notices.quiet).silences(notice.level, notice.source.as_ref())
    }

    pub(super) fn post(&mut self, mut notice: Notice, cx: &mut Context<Self>) -> u64 {
        if let Some(source) = &notice.source
            && self.notices.quiet.is_news(source)
        {
            let source = source.clone();
            self.change_quiet(move |quiet| quiet.meet(&source), cx);
        }
        // Extensions have words of their own.
        if notice.source.is_none() {
            for button in &mut notice.buttons {
                button.label = phrase(&button.label).into_owned();
            }
        }
        notice.silent |= self.keeps_quiet(&notice);
        if !notice.silent {
            let hint = self.notice_hint(cx);
            let text = format!("{}: {} {hint}", notice.level.spoken(), notice.text.shown);
            self.announce(text.trim_end().to_owned(), cx);
        }
        let stays = notice.level.stays();
        let added = self.notices.list.add(notice, Instant::now());
        for old in added.replaced {
            self.dismissed(old, cx);
        }
        if added.toast {
            self.time_toast(added.id, stays, cx);
        }
        cx.notify();
        added.id
    }

    /// Hides a toast after a while, but not while the user reads it or is
    /// somewhere else.
    fn time_toast(&mut self, id: u64, stays: Duration, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(stays).await;
                while !this
                    .update_here(cx, |app, w, _| {
                        // The windows of workflows are never in front.
                        cfg!(feature = "smoke") || app.is_in_use(w)
                    })
                    .unwrap_or(true)
                {
                    let pause = Duration::from_secs(1);
                    cx.background_executor().timer(pause).await;
                }
                let over = this.update_here(cx, |app, w, cx| app.toast_is_over(id, w, cx));
                if over.unwrap_or(true) {
                    return;
                }
            }
        });
        self.notices.timers.insert(id, task);
        let list = &self.notices.list;
        self.notices.timers.retain(|id, _| list.is_toast(*id));
    }

    fn toast_is_over(&mut self, id: u64, w: &Window, cx: &mut Context<Self>) -> bool {
        let notices = &mut self.notices;
        if !notices.list.is_toast(id) {
            return true;
        }
        let read = notices.hovered == Some(id)
            || (notices.list.at() == Some(id) && notices.focus.is_focused(w));
        if read || notices.list.get(id).is_some_and(Notice::stays) {
            return false;
        }
        notices.list.hide_toast(id);
        #[cfg(feature = "smoke")]
        self.sync_told();
        cx.notify();
        true
    }

    /// Lets the one who asked know that there will be no answer.
    fn dismissed(&mut self, notice: Notice, cx: &mut Context<Self>) {
        match notice.owner {
            Owner::Question(request) => self.reply(request, false, Value::Null),
            Owner::Recommendations => self.close_recommendations(cx),
            Owner::Tools => {
                self.developer.forget_slow();
                self.notices.closed = self.developer.card().map(|(text, _)| text);
            }
            Owner::Repositories => self.repositories.finding.note = None,
            Owner::Limits => self.close_limit(),
            Owner::Updates => self.gallery.auto.closed = true,
            Owner::Save(editor) => self.forget_failed_save(editor),
            Owner::Program(key) => self.end_note(key, Over::Chosen(None), cx),
            Owner::Progress(_)
            | Owner::Profile
            | Owner::Version
            | Owner::Report
            | Owner::Reader
            | Owner::Connection
            | Owner::Workspaces
            | Owner::Nobody => {}
        }
    }

    fn close_notice(&mut self, id: u64, cx: &mut Context<Self>) {
        let list = &mut self.notices.list;
        if list.get(id).is_some_and(|notice| !notice.is_busy())
            && let Some(notice) = list.remove(id)
        {
            self.dismissed(notice, cx);
            self.signal(signals::Signal::Clear, cx);
            cx.notify();
        }
    }

    /// Takes away messages of the editor that are not true any more.
    pub(super) fn retract(&mut self, start: &str) {
        let list = &mut self.notices.list;
        let old = (list.items().iter())
            .filter(|item| item.source.is_none() && item.text.raw.starts_with(start))
            .map(|item| item.id)
            .collect::<Vec<_>>();
        for id in old {
            list.remove(id);
        }
        #[cfg(feature = "smoke")]
        self.sync_told();
    }

    /// Presses a button. The message has done its duty then.
    pub(super) fn press_notice(
        &mut self,
        id: u64,
        button: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = &mut self.notices.list;
        let has = |notice: &Notice| button < notice.buttons.len();
        if !list.get(id).is_some_and(has) {
            return;
        }
        let Some(mut notice) = list.remove(id) else {
            return;
        };
        let act = notice.buttons.swap_remove(button).act;
        self.act(act, notice.owner, w, cx);
    }

    fn act(&mut self, act: Act, owner: Owner, w: &mut Window, cx: &mut Context<Self>) {
        match (act, owner) {
            (Act::Answer(handle), Owner::Question(request)) => {
                self.reply(request, true, json!(handle));
            }
            (Act::Stop(progress), _) => self.stop_progress(progress, w, cx),
            (Act::Tool(answer), _) => {
                self.notices.closed = None;
                self.answer_tool_card(answer, w, cx);
            }
            (Act::Repository(answer), _) => self.answer_repository_note(answer, w, cx),
            (Act::Limit(answer), _) => self.answer_limit(answer, w, cx),
            (Act::LargeFile(answer), _) => self.answer_large_file(answer, cx),
            (Act::Update(id), _) => self.update_command(id, &Value::Null, w, cx),
            (Act::Updates("restart"), _) => {
                self.manage_extensions(gallery::manage::RESTART, w, cx);
            }
            (Act::Updates(_), _) => {
                self.gallery.auto.closed = true;
                self.search_for_extensions("@restartRequired ", w, cx);
            }
            (Act::Recommend(answer), _) => self.answer_recommendations(answer, w, cx),
            (Act::OpenWorkspace(files), _) => self.open_found_workspace(files, w, cx),
            (Act::HideWorkspaces, _) => self.hide_found_workspaces(cx),
            (Act::Page(url), _) => self.open_page(url, sites::From::Elsewhere, false, w, cx),
            (Act::Rerun(command), _) => {
                if let Some((id, command)) = command {
                    self.rerun(id, command, w, cx);
                }
            }
            (Act::Speak(locale), _) => self.switch_language(Some(locale), w, cx),
            (Act::Find(id), _) => self.show_extension(&id, w, cx),
            (Act::Need(help), _) => self.help_extension(help, w, cx),
            (Act::SendThere(ids), _) => {
                self.copy_extensions(installs::there::Aim::There, ids, w, cx);
            }
            (Act::Reader(answer), _) => self.answer_about_reader(answer, cx),
            (Act::Connection(step), _) => self.answer_connection(step, w, cx),
            #[cfg(keyring)]
            (Act::KeepSecrets, _) => self.keep_secrets(cx),
            (Act::Save(fix), Owner::Save(editor)) => self.fix_save(editor, fix, w, cx),
            (Act::Program(reply), Owner::Program(key)) => self.answer_note(key, reply, cx),
            (Act::Answer(_) | Act::Save(_) | Act::Program(_), _) => {}
        }
        cx.notify();
    }

    pub(super) fn expand_notice(&mut self, id: u64, open: Option<bool>, cx: &mut Context<Self>) {
        let cut = self.notices.is_cut(id);
        let Some(notice) = self.notices.list.get_mut(id) else {
            return;
        };
        let open = open.unwrap_or(!notice.expanded);
        if open != notice.expanded
            && if open {
                notice.can_expand(cut)
            } else {
                notice.can_collapse()
            }
        {
            notice.expanded = open;
            cx.notify();
        }
    }

    pub(super) fn use_control(
        &mut self,
        id: u64,
        control: Control,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match control {
            Control::Link(at) => {
                let notice = self.notices.list.get(id);
                let link = notice.and_then(|notice| notice.text.links.get(at));
                if let Some((_, link)) = link.cloned() {
                    self.follow_hover(&link, &host::Commands::All(true), w, cx);
                }
            }
            Control::Button(button) => self.press_notice(id, button, w, cx),
            Control::More => self.open_menu("notice-more", self.more_menu(id), w, cx),
            Control::Toggle => self.expand_notice(id, None, cx),
            Control::Close => self.close_notice(id, cx),
        }
    }

    /// Shows the list, with the keyboard in it.
    fn show_notices(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.refresh_quiet();
        self.notices.list.set_center(true);
        self.notices.list.go(Go::First);
        self.notices.scroll.scroll_to_item(0);
        w.focus(&self.notices.focus, cx);
        cx.notify();
    }

    /// Tab came to the messages, and none of them was chosen before.
    pub(super) fn enter_notices(&mut self, w: &Window) {
        let list = &mut self.notices.list;
        if self.notices.focus.is_focused(w) && list.at().is_none() {
            list.go(Go::First);
        }
    }

    /// Whether the list or a button above it has the keyboard.
    fn center_has_keys(&self, w: &Window) -> bool {
        let links = &self.parts.links;
        let bar = links.focused(w).and_then(|id| links.bars.bar_of(&id));
        self.notices.focus.is_focused(w) || bar.is_some_and(|bar| bar == CENTER)
    }

    pub(super) fn notice_menu_key(&self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let at = self.notices.list.at();
        let at = at.filter(|_| self.notices.focus.is_focused(w));
        if let Some(id) = at {
            self.copy_menu(id, w, cx);
        }
        at.is_some()
    }

    fn hide_notices(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let focused = self.center_has_keys(w);
        self.notices.list.set_center(false);
        if focused {
            self.focus_editor(w, cx);
        }
        cx.notify();
    }

    /// Only errors may disturb now.
    pub(super) fn hide_minor_toasts(&mut self) {
        (self.notices.list).hide_toasts(|item| item.level != Level::Error);
    }

    fn hide_toasts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let focused = self.notices.focus.is_focused(w);
        self.notices.list.hide_toasts(|_| true);
        if focused && !self.notices.list.center() {
            self.focus_editor(w, cx);
        }
        cx.notify();
    }

    pub(super) fn notice_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let at = self.notices.list.at();
        let at = at.filter(|_| self.notices.focus.is_focused(w));
        match id {
            SHOW => self.show_notices(w, cx),
            HIDE => self.hide_notices(w, cx),
            TOGGLE if self.notices.list.center() => self.hide_notices(w, cx),
            TOGGLE => self.show_notices(w, cx),
            HIDE_TOASTS => self.hide_toasts(w, cx),
            CLEAR_ALL => {
                for notice in self.notices.list.clear() {
                    self.dismissed(notice, cx);
                }
                self.signal(signals::Signal::Clear, cx);
            }
            DISTURB => self.disturb(w, cx),
            DISTURB_BY => self.choose_sources(w, cx),
            FOCUS_TOASTS if self.notices.list.has_toasts() => {
                self.notices.list.go(Go::First);
                w.focus(&self.notices.focus, cx);
            }
            ACCEPT => {
                let newest = || self.notices.list.items().first().map(|item| item.id);
                if let Some(id) = at.or_else(newest) {
                    self.press_notice(id, 0, w, cx);
                }
            }
            CLEAR | EXPAND | COLLAPSE | TOGGLE_ONE => {
                let Some(at) = at else { return };
                match id {
                    CLEAR => self.close_notice(at, cx),
                    EXPAND => self.expand_notice(at, Some(true), cx),
                    COLLAPSE => self.expand_notice(at, Some(false), cx),
                    _ => self.expand_notice(at, None, cx),
                }
            }
            id => {
                if let Some(go) = go(id).filter(|_| at.is_some()) {
                    self.go_to_notice(go);
                } else if let Some((place, ..)) = PLACES.iter().find(|(_, own, _)| *own == id) {
                    self.place_notices(place, cx);
                }
            }
        }
        cx.notify();
    }

    fn go_to_notice(&mut self, go: Go) {
        let list = &mut self.notices.list;
        list.go(go);
        let at = list
            .items()
            .iter()
            .position(|item| Some(item.id) == list.at());
        if let Some(ix) = at.filter(|_| list.center()) {
            self.notices.scroll.scroll_to_item(ix);
        }
    }

    fn place_notices(&mut self, place: &str, cx: &mut Context<Self>) {
        let here = self.settings.workspace.get(POSITION).is_some();
        if let Err(error) = self.write_preference(here, POSITION, json!(place), cx) {
            let text = format!("Could not change the setting. {error:#}");
            self.message("error", text, cx);
        }
    }

    /// Whether the bell is in the title bar, and not in the status bar.
    pub(super) fn bell_in_title(&self) -> Option<bool> {
        match self.notice_corner() {
            [true, _] => Some(self.settings.get(IN_TITLE, "") != false),
            _ => None,
        }
    }

    /// Conditions of key bindings.
    pub(super) fn notice_context(
        &self,
        w: &Window,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let list = &self.notices.list;
        [
            ("notificationFocus", self.notices.focus.is_focused(w)),
            ("notificationCenterVisible", list.center()),
            ("notificationToastsVisible", list.has_toasts()),
        ]
        .into_iter()
    }

    /// Whether the palette leaves a command out.
    pub(super) fn hides_notice_command(&self, id: &str) -> bool {
        let list = &self.notices.list;
        match id {
            HIDE => !list.center(),
            FOCUS_TOASTS => !list.has_toasts(),
            SHOW | CLEAR_ALL | ACCEPT | DISTURB | DISTURB_BY => false,
            _ => handles(id),
        }
    }

    /// Escape and the keys of a message. Everything else goes on to the part
    /// of the window that has the keyboard.
    pub(super) fn notice_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let list = &self.notices.list;
        let (center, focused) = (list.center(), self.notices.focus.is_focused(w));
        if !(center || list.has_toasts()) || w.has_pending_keystrokes() {
            return false;
        }
        let held = key.modifiers;
        if focused {
            let count = self.notices.controls().len() + 1;
            let slot = &mut self.notices.list.slot;
            match key.key.as_str() {
                // After the last one Tab goes on in the window, and before the
                // message are the buttons of the list.
                "tab" if !(held.control || held.alt || held.platform) => {
                    let next = match held.shift {
                        true => slot.checked_sub(1),
                        false => Some(*slot + 1).filter(|next| *next < count),
                    };
                    *slot = next.unwrap_or_default();
                    cx.notify();
                    let link = matches!(self.notices.control(), Some(Control::Link(_)));
                    if let Some(id) = self.notices.list.at().filter(|_| link) {
                        self.expand_notice(id, Some(true), cx);
                    }
                    return next.is_some();
                }
                "enter" | "space" if !held.modified() => {
                    let at = self.notices.list.at();
                    if let (Some(id), Some(control)) = (at, self.notices.control()) {
                        self.use_control(id, control, w, cx);
                        return true;
                    }
                }
                _ => {}
            }
        }
        let os = cx.platform_info().os;
        let pressed = |keys: &str| {
            Keystroke::parse_with_os(keys, os)
                .is_ok_and(|other| other.key == key.key && other.modifiers == held)
        };
        let fits = |id: &str| match id {
            HIDE => center,
            // Without the keyboard they are last in line.
            HIDE_TOASTS => focused && !center,
            ACCEPT => self.reader_optimized() && (focused || !center),
            _ => focused,
        };
        let id = keys(os).find(|(id, keys)| fits(id) && pressed(keys));
        let Some((id, _)) = id else {
            return false;
        };
        // In the list these are the keys of any list.
        let owner = match go(id).filter(|_| center) {
            Some(Go::Next) => "list.focusDown",
            Some(Go::Previous) => "list.focusUp",
            Some(Go::First) => "list.focusFirst",
            Some(Go::Last) => "list.focusLast",
            None => id,
        };
        if self.takes_key(owner, key, w, cx) {
            return false;
        }
        self.notice_command(id, w, cx);
        true
    }

    /// Toasts go last when Escape has nothing else to close.
    pub(super) fn escape_toasts(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let shown = self.notices.list.has_toasts();
        if shown {
            self.hide_toasts(w, cx);
        }
        shown
    }

    /// Another window may have changed it.
    fn refresh_quiet(&mut self) {
        if let Ok(quiet) = read_quiet() {
            self.notices.quiet = quiet;
        }
    }

    fn change_quiet(&mut self, change: impl FnOnce(&mut Quiet), cx: &mut Context<Self>) {
        match settings::profile().and_then(|dir| stored::change(&dir, change)) {
            Ok(quiet) => self.notices.quiet = quiet,
            Err(error) => self.log_as(
                output::WARNING,
                format!("Could not save who may send notifications. {error:#}"),
            ),
        }
        cx.notify();
    }

    /// Turns Do Not Disturb on or off for all messages.
    fn disturb(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.refresh_quiet();
        let on = !self.notices.quiet.do_not_disturb;
        self.change_quiet(|quiet| quiet.do_not_disturb = on, cx);
        if self.notices.quiet.do_not_disturb {
            self.hide_toasts(w, cx);
            self.hide_notices(w, cx);
        }
    }

    fn mute(&mut self, id: &str, quiet: bool, cx: &mut Context<Self>) {
        let change = |state: &mut Quiet| {
            if let Some(source) = state.sources.get_mut(id) {
                source.quiet = quiet;
            }
        };
        self.change_quiet(change, cx);
        if quiet {
            self.notices.list.hide_toasts(|item| {
                item.level != Level::Error
                    && item.source.as_ref().and_then(|s| s.id.as_deref()) == Some(id)
            });
        }
    }

    /// An extension is gone, and what the user chose for it.
    pub(super) fn forget_source(&mut self, id: &str, cx: &mut Context<Self>) {
        let same = |other: &String| other.eq_ignore_ascii_case(id);
        if let Some(id) = self.notices.quiet.sources.keys().find(|other| same(other)) {
            let id = id.clone();
            self.change_quiet(|quiet| drop(quiet.sources.remove(&id)), cx);
        }
    }

    fn choose_sources(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.refresh_quiet();
        let sources = self.notices.quiet.listed();
        self.notices.choosing = sources.iter().map(|(id, ..)| id.to_string()).collect();
        let sources = sources.into_iter().enumerate();
        let items: Vec<_> = sources
            .map(|(handle, (_, label, quiet))| host::PickItem {
                handle,
                label: label.to_owned(),
                picked: !quiet,
                ..Default::default()
            })
            .collect();
        let picker = Picker::Extension {
            request_id: PICK,
            title: None,
            placeholder: Some("Select sources to enable all notifications from".into()),
            checked: picker::checked_handles(true, Some(&items)),
            items: Some(items),
            input: Default::default(),
        };
        self.open_extension_input(picker, None, w, cx);
    }

    /// Saves which sources the user has left on.
    pub(super) fn picked_sources(
        &mut self,
        request: u64,
        checked: &BTreeSet<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !is_pick(request) {
            return false;
        }
        let sources = std::mem::take(&mut self.notices.choosing);
        for (ix, id) in sources.into_iter().enumerate() {
            let quiet = !checked.contains(&ix);
            let old = self.notices.quiet.sources.get(&id);
            if old.is_some_and(|source| source.quiet != quiet) {
                self.mute(&id, quiet, cx);
            }
        }
        true
    }

    pub(super) fn notice_action(
        &mut self,
        action: &NoticeAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            NoticeAction::Mute(id, quiet) => self.mute(id, *quiet, cx),
            NoticeAction::Manage(id) => self.preview_local(id, w, cx),
            NoticeAction::Copy(id) => {
                if let Some(notice) = self.notices.list.get(*id) {
                    let text = notice.text.raw.clone();
                    clipboard::put(ClipboardItem::new_string(text), cx);
                }
            }
            NoticeAction::More(id, ix) => {
                let notice = self.notices.list.get(*id);
                let found =
                    notice.and_then(|own| Some((own.more.get(*ix)?.act.clone(), own.owner)));
                if let Some((act, owner)) = found {
                    self.act(act, owner, w, cx);
                }
            }
        }
        cx.notify();
    }

    /// What the gear of a message offers.
    pub(super) fn more_entries(&self, id: u64) -> Vec<(String, NoticeAction)> {
        let Some(notice) = self.notices.list.get(id) else {
            return vec![];
        };
        let own = notice.more.iter().enumerate();
        let own: Vec<_> = own
            .map(|(ix, own)| (own.label.clone(), NoticeAction::More(id, ix)))
            .collect();
        let Some(source) = notice.extension() else {
            return own;
        };
        let (id, label) = (source.id.clone().unwrap(), &source.label);
        let quiet = self.notices.quiet.mutes(source);
        let title = match quiet {
            true => format!("Turn On All Notifications from '{label}'"),
            false => format!("Turn Off Info and Warning Notifications from '{label}'"),
        };
        let mut entries = vec![(title, NoticeAction::Mute(id.clone(), !quiet))];
        if own.is_empty() {
            entries.push(("Manage Extension".into(), NoticeAction::Manage(id)));
        }
        entries.extend(own);
        entries
    }

    fn more_menu(&self, id: u64) -> NativeMenu {
        let entries = self.more_entries(id).into_iter().enumerate();
        entries.fold(NativeMenu::new(), |menu, (ix, (title, action))| {
            let menu = if ix == 1 { menu.separator() } else { menu };
            menu.menu(title, Box::new(action))
        })
    }

    /// The sources that have a place in the menu of the list, by name.
    pub(super) fn listed_sources(&self) -> Vec<(&str, &str, bool)> {
        let mut sources = self.notices.quiet.listed();
        sources.truncate(10);
        sources
    }

    pub(super) fn quiet_menu(&self, w: &mut Window, cx: &mut Context<Self>) {
        let title = match self.notices.is_muted() {
            true => "Disable Do Not Disturb Mode",
            false => "Enable Do Not Disturb Mode",
        };
        let mut menu = NativeMenu::new().menu(title, Box::new(Cmd(DISTURB)));
        let sources = self.listed_sources();
        if !sources.is_empty() {
            menu = menu.separator();
            for (id, label, quiet) in sources {
                let action = NoticeAction::Mute(id.to_owned(), !quiet);
                menu = menu.menu_with_check(label.to_owned(), !quiet, Box::new(action));
            }
            menu = menu.separator().menu("More…", Box::new(Cmd(DISTURB_BY)));
        }
        self.open_menu("notices-quiet", menu, w, cx);
    }

    pub(super) fn notice_place_menu(&self, w: &mut Window, cx: &mut Context<Self>) {
        let [top, left] = self.notice_corner();
        let now = PLACES[if top { 2 } else { left as usize }].0;
        let places = PLACES.into_iter();
        let menu = places.fold(NativeMenu::new(), |menu, (place, command, name)| {
            menu.menu_with_check(name, place == now, Box::new(Cmd(command)))
        });
        self.open_menu("notices-place", menu, w, cx);
    }

    pub(super) fn copy_menu(&self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        let menu = NativeMenu::new().menu("Copy Text", Box::new(NoticeAction::Copy(id)));
        self.open_menu("notice-copy", menu, w, cx);
    }

    /// An operation of an extension, or of the editor, goes on or ends.
    pub(super) fn show_progress(&mut self, mut progress: host::Progress, cx: &mut Context<Self>) {
        let (id, owner) = (progress.id, Owner::Progress(progress.id));
        if progress.done {
            self.progress.remove(&id);
            self.end_progress(id, cx);
        } else if let Some(old) = self.progress.get(&id) {
            progress.late = old.late;
            if let Some(own) = self.notices.list.owned(owner)
                && let Some(notice) = self.notices.list.get_mut(own)
            {
                notice.text = progress_text(&progress);
                notice.progress = Some(progress.percent);
                if !progress.cancellable {
                    notice.buttons.clear();
                }
            }
            self.progress.insert(id, progress);
        } else {
            let place = progress.place;
            self.progress.insert(id, progress);
            match place {
                host::ProgressPlace::Notification => self.post_progress(id, false, cx),
                host::ProgressPlace::Window => {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(SOON).await;
                        let _ = this.update(cx, |app, cx| app.post_progress(id, true, cx));
                    })
                    .detach();
                }
                host::ProgressPlace::View => {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(CLOCK).await;
                        let _ = this.update(cx, |app, cx| {
                            if let Some(progress) = app.progress.get_mut(&id) {
                                progress.late = true;
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }
            }
        }
        self.watch_progress(cx);
    }

    fn post_progress(&mut self, id: u64, silent: bool, cx: &mut Context<Self>) {
        let Some(progress) = self.progress.get(&id) else {
            return;
        };
        let mut notice = Notice::new(Level::Info, progress_text(progress));
        if progress.cancellable {
            notice = notice.with_buttons(vec![Button {
                label: if progress.skips { "Skip" } else { "Cancel" }.into(),
                act: Act::Stop(id),
            }]);
        }
        notice.urgent = progress.skips;
        notice.source = progress.source.clone().map(Source::from);
        notice.progress = Some(progress.percent);
        notice.owner = Owner::Progress(id);
        notice.silent = silent;
        if !silent {
            self.notices.began.insert(id, Instant::now());
        }
        self.post(notice, cx);
    }

    /// How far an operation of the editor itself is.
    pub(super) fn set_percent(&mut self, id: u64, percent: f64, cx: &mut Context<Self>) {
        let Some(progress) = self.progress.get_mut(&id) else {
            return;
        };
        progress.percent = Some(percent);
        let list = &mut self.notices.list;
        let own = list.owned(Owner::Progress(id));
        if let Some(notice) = own.and_then(|own| list.get_mut(own)) {
            notice.progress = Some(Some(percent));
        }
        cx.notify();
    }

    pub(super) fn end_progress(&mut self, id: u64, cx: &mut Context<Self>) {
        let owner = Owner::Progress(id);
        let began = self.notices.began.remove(&id);
        let left = began.map_or(Duration::ZERO, |at| LEAST.saturating_sub(at.elapsed()));
        if left.is_zero() {
            return self.drop_owned(owner, cx);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(left).await;
            let _ = this.update(cx, |app, cx| app.drop_owned(owner, cx));
        })
        .detach();
    }

    /// Nothing tells about this operation any more.
    pub(super) fn forget_progress(&mut self, id: u64) {
        self.progress.remove(&id);
        self.notices.began.remove(&id);
        let list = &mut self.notices.list;
        if let Some(own) = list.owned(Owner::Progress(id)) {
            list.remove(own);
        }
    }

    /// Whether a message tells about this operation, so that the status bar
    /// need not.
    pub(super) fn progress_is_seen(&self, id: u64) -> bool {
        let list = &self.notices.list;
        let own = list.owned(Owner::Progress(id));
        own.is_some_and(|own| list.is_seen(own))
    }

    /// Nobody waits for answers when the extension host is gone.
    pub(super) fn forget_host_notices(&mut self) {
        let kept = self.forget_host_progress();
        let list = &mut self.notices.list;
        // What it told stays, but nobody waits any more.
        list.release_plain();
        let gone = |item: &&Notice| match item.owner {
            Owner::Question(_) => true,
            Owner::Progress(id) => !kept.contains(&id),
            _ => false,
        };
        let gone: Vec<_> = list.items().iter().filter(gone).map(|n| n.id).collect();
        for id in gone {
            list.remove(id);
        }
        self.notices.began.clear();
    }

    /// Asks about the extensions that this workspace recommends, as long as
    /// the question makes sense.
    fn sync_recommendations(&mut self, cx: &mut Context<Self>) {
        let owner = Owner::Recommendations;
        let old = self.notices.list.owned(owner);
        let Some(text) = self.recommendation_notice() else {
            if old.is_some() {
                self.drop_owned(owner, cx);
            }
            return;
        };
        let text = Text::plain(text);
        if let Some(notice) = old.and_then(|id| self.notices.list.get_mut(id)) {
            notice.text = text;
            return;
        }
        let button = |label: &str, answer| Button {
            label: label.into(),
            act: Act::Recommend(answer),
        };
        let mut notice = Notice::new(Level::Info, text).with_buttons(vec![
            button("Install", "install"),
            button("Show Recommendations", "show"),
        ]);
        notice.more = vec![button("Don't Show Again for this Repository", "never")];
        notice.sticky = true;
        notice.owner = owner;
        self.post(notice, cx);
    }

    /// What the developer tools ask or report. It stays until it is answered.
    fn sync_tools(&mut self, cx: &mut Context<Self>) {
        let old = self.notices.list.owned(Owner::Tools);
        let Some((text, answers)) = self.developer.card() else {
            self.notices.closed = None;
            if old.is_some() {
                self.drop_owned(Owner::Tools, cx);
            }
            return;
        };
        if self.notices.closed.as_ref() == Some(&text) {
            return;
        }
        let button = |(answer, label): (_, &str)| Button {
            label: label.into(),
            act: Act::Tool(answer),
        };
        let buttons = answers.into_iter().map(button).collect();
        let text = Text::plain(text);
        if let Some(notice) = old.and_then(|id| self.notices.list.get_mut(id)) {
            notice.text = text;
            notice.buttons = buttons;
            return;
        }
        let level = match self.developer.is_hunting() || self.developer.logs_grammars() {
            true => Level::Info,
            false => Level::Warning,
        };
        let mut notice = Notice::new(level, text).with_buttons(buttons);
        notice.sticky = true;
        notice.owner = Owner::Tools;
        self.post(notice, cx);
    }

    /// Repositories that do not open by themselves.
    fn sync_repository_note(&mut self, cx: &mut Context<Self>) {
        let old = self.notices.list.owned(Owner::Repositories);
        let Some((note, text)) = self.repository_note() else {
            if old.is_some() {
                self.drop_owned(Owner::Repositories, cx);
            }
            return;
        };
        let old = old.and_then(|id| self.notices.list.get(id));
        if old.is_some_and(|notice| notice.text.raw == text) {
            return;
        }
        let button = |answer: &&'static str| Button {
            label: (*answer).into(),
            act: Act::Repository(answer),
        };
        let level = match note {
            Note::Around => Level::Info,
            Note::Foreign => Level::Error,
        };
        let mut notice = Notice::new(level, Text::plain(text))
            .with_buttons(note.answers().iter().map(button).collect());
        notice.sticky = true;
        self.replace_notice(notice, Owner::Repositories, cx);
    }

    /// A repository with too many changes.
    fn sync_limit(&mut self, cx: &mut Context<Self>) {
        let old = self.notices.list.owned(Owner::Limits);
        let Some(warning) = &self.git_limits.warning else {
            if old.is_some() {
                self.drop_owned(Owner::Limits, cx);
            }
            return;
        };
        let text = warning.text();
        let old = old.and_then(|id| self.notices.list.get(id));
        if old.is_some_and(|notice| notice.text.raw == text) {
            return;
        }
        let button = |answer: &&'static str| Button {
            label: (*answer).into(),
            act: Act::Limit(answer),
        };
        let buttons = warning.answers().iter().map(button).collect();
        let mut notice = Notice::new(Level::Warning, Text::plain(text)).with_buttons(buttons);
        notice.sticky = true;
        self.replace_notice(notice, Owner::Limits, cx);
    }

    /// Updates of extensions that wait for a restart.
    fn sync_ready_updates(&mut self, cx: &mut Context<Self>) {
        let old = self.notices.list.owned(Owner::Updates);
        let Some(text) = self.ready_notice() else {
            if old.is_some() {
                self.drop_owned(Owner::Updates, cx);
            }
            return;
        };
        let old = old.and_then(|id| self.notices.list.get(id));
        if old.is_some_and(|notice| notice.text.raw == text) {
            return;
        }
        let button = |label: &str, answer| Button {
            label: label.into(),
            act: Act::Updates(answer),
        };
        let mut notice = Notice::new(Level::Info, Text::plain(text)).with_buttons(vec![
            button("Restart Extensions", "restart"),
            button("Show", "show"),
        ]);
        notice.sticky = true;
        self.replace_notice(notice, Owner::Updates, cx);
    }

    /// The extensions that run aren't those that the window has now.
    pub(super) fn offer_restart(&mut self, text: String, cx: &mut Context<Self>) {
        let mut notice = Notice::new(Level::Info, Text::plain(text)).with_buttons(vec![Button {
            label: "Restart Extensions".into(),
            act: Act::Updates("restart"),
        }]);
        notice.sticky = true;
        self.replace_notice(notice, Owner::Profile, cx);
    }

    /// Call this before the window draws its messages.
    pub(super) fn sync_notices(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.sync_recommendations(cx);
        self.sync_tools(cx);
        self.sync_repository_note(cx);
        self.sync_limit(cx);
        self.sync_ready_updates(cx);
        self.sync_failed_saves(cx);
        #[cfg(feature = "smoke")]
        self.sync_told();
        let notices = &mut self.notices;
        let list = &notices.list;
        notices.cut.get_mut().retain(|id| list.get(*id).is_some());
        notices.timers.retain(|id, _| list.is_toast(*id));
        let gone = notices.hovered.is_some_and(|id| !list.is_seen(id));
        if gone {
            notices.hovered = None;
        }
        // The last message has gone while it had the keyboard.
        if notices.focus.is_focused(w) && list.at().is_none() {
            cx.defer_here(w, |app, w, cx| {
                let idle = app.notices.list.at().is_none();
                if idle && app.notices.focus.is_focused(w) {
                    app.focus_editor(w, cx);
                }
            });
        }
    }

    /// Workflows look at the newest message in `toast`, and empty it to go on.
    #[cfg(feature = "smoke")]
    fn sync_told(&mut self) {
        let list = &mut self.notices.list;
        let Some(told) = self.notices.told else {
            return;
        };
        if self.toast.is_none() {
            list.hide_toasts(|item| item.owner == Owner::Nobody);
        } else if list.is_toast(told) {
            return;
        }
        self.toast = None;
        self.notices.told = None;
    }
}

/// The name of an operation and how far it is.
fn progress_text(progress: &host::Progress) -> Text {
    Text::linked(match progress.message.as_str() {
        "" => progress.title.clone(),
        message => format!("{}: {message}", progress.title),
    })
}

impl From<host::MessageSource> for Source {
    fn from(source: host::MessageSource) -> Self {
        Self {
            id: Some(source.id),
            label: source.label,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_of_the_keys_is_known() {
        for os in [OperatingSystem::Mac, OperatingSystem::Windows] {
            for (id, key) in keys(os) {
                assert!(
                    handles(id) && COMMANDS.iter().any(|row| row.0 == id),
                    "{id}"
                );
                assert!(Keystroke::parse_with_os(key, os).is_ok());
            }
        }
        for (_, id, _) in PLACES {
            assert!(handles(id) && COMMANDS.iter().any(|row| row.0 == id));
        }
        assert!(!handles("workbench.notifications.position"));
    }

    #[test]
    fn progress_tells_its_name_first() {
        let mut progress: host::Progress = serde_json::from_value(json!({
            "id": 1, "title": "Build", "message": "", "cancellable": true, "done": false
        }))
        .unwrap();
        assert_eq!(progress.place, host::ProgressPlace::Window);
        assert_eq!(progress_text(&progress).shown, "Build");
        progress.message = "step [2](command:a.b)".into();
        let text = progress_text(&progress);
        assert_eq!(text.shown, "Build: step 2");
        assert_eq!(text.links.len(), 1);
    }
}
