//! The messages of a window: what its list keeps, which of them show up on
//! their own, and what the bell tells.
use super::text::Text;
use crate::workbench::{
    PathBuf, distant::way::Step, gallery::needs, saving::conflict::Fix, terminals,
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// Toasts at the same time.
const TOASTS: usize = 3;
/// So many toasts may come within this time. The list has the rest.
const BURST: (usize, Duration) = (3, Duration::from_millis(800));
/// What several toasts together can take of the window.
const SHARE: f32 = 0.618;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warning,
    Error,
}

impl Level {
    pub fn new(name: &str) -> Self {
        match name {
            "error" => Self::Error,
            "warn" | "warning" => Self::Warning,
            _ => Self::Info,
        }
    }

    /// How long a toast stays.
    pub fn stays(self) -> Duration {
        Duration::from_secs(match self {
            Self::Info => 10,
            Self::Warning => 12,
            Self::Error => 15,
        })
    }

    /// What a screen reader says first.
    pub fn spoken(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Warning => "Warning",
            Self::Error => "Error",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub id: Option<String>,
    pub label: String,
}

/// What a button does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// The answer to the question of an extension.
    Answer(u64),
    /// Cancels an operation.
    Stop(u64),
    Recommend(&'static str),
    /// An answer for the developer tools.
    Tool(&'static str),
    /// What to do with a repository that does not open by itself.
    Repository(&'static str),
    /// What to do with a repository that has too many changes.
    Limit(&'static str),
    /// What to do with a file that is too long for some features.
    LargeFile(&'static str),
    /// What to do with updates that wait for a restart.
    Updates(&'static str),
    /// A command for a new version of the app.
    Update(&'static str),
    /// Helps with a save that failed.
    Save(Fix),
    /// Installs these extensions of this computer on the other one, too.
    SendThere(Vec<String>),
    /// Shows the extension with this ID in the Extensions view.
    Find(String),
    /// Helps an extension that needs another one.
    Need(needs::Help),
    /// Shows the app in this language.
    Speak(String),
    /// An answer for a program in a terminal.
    Program(Reply),
    /// Runs a command line in a terminal, or does not.
    Rerun(Option<(terminals::Id, String)>),
    /// Opens a workspace file, or asks which one.
    OpenWorkspace(Vec<PathBuf>),
    /// Never asks about them again.
    HideWorkspaces,
    /// Opens an address.
    Page(&'static str),
    /// Whether to serve a screen reader.
    Reader(&'static str),
    /// What to do about a lost connection.
    Connection(Step),
    /// Secrets go into files, because there is no keyring.
    #[cfg(keyring)]
    KeepSecrets,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reply {
    /// The number that the program gave the button.
    Button(usize),
    Dismiss,
    /// No program can show messages from now on.
    Never,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub label: String,
    pub act: Act,
}

/// Who has to know that a message is gone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Owner {
    /// The extensions of the profile are others now.
    Profile,
    #[default]
    Nobody,
    Question(u64),
    Progress(u64),
    Recommendations,
    Tools,
    Repositories,
    Limits,
    Updates,
    /// This version is old.
    Version,
    /// What happens to a report about a problem.
    Report,
    /// The save of an editor failed.
    Save(u64),
    /// A program in a terminal sent it.
    Program(u64),
    Reader,
    /// The way to the other computer is closed.
    Connection,
    /// The folder has workspace files.
    Workspaces,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub id: u64,
    pub level: Level,
    pub text: Text,
    pub source: Option<Source>,
    pub buttons: Vec<Button>,
    /// What the gear has besides the choices for an extension.
    pub more: Vec<Button>,
    /// Something is under way, and how much of it is done if that is known.
    pub progress: Option<Option<f64>>,
    /// Only the list shows it.
    pub silent: bool,
    /// It comes up even if the user does not want to be disturbed.
    pub urgent: bool,
    pub sticky: bool,
    pub expanded: bool,
    pub owner: Owner,
}

impl Notice {
    pub fn new(level: Level, text: Text) -> Self {
        Self {
            id: 0,
            level,
            text,
            source: None,
            buttons: vec![],
            more: vec![],
            progress: None,
            silent: false,
            urgent: false,
            sticky: false,
            expanded: false,
            owner: Owner::Nobody,
        }
    }

    pub fn with_buttons(mut self, buttons: Vec<Button>) -> Self {
        self.expanded = !buttons.is_empty();
        self.buttons = buttons;
        self
    }

    /// Buttons must stay in sight.
    pub fn can_collapse(&self) -> bool {
        self.buttons.is_empty()
    }

    pub fn is_busy(&self) -> bool {
        self.progress.is_some()
    }

    /// Whether its toast stays until the user does something.
    pub fn stays(&self) -> bool {
        let asks = !self.buttons.is_empty();
        self.sticky
            || (asks && self.level == Level::Error)
            || (!asks && self.expanded)
            || self.is_busy()
    }

    /// The extension that sent it.
    pub fn extension(&self) -> Option<&Source> {
        self.source.as_ref().filter(|source| source.id.is_some())
    }

    /// What the keyboard can reach inside. `cut` tells that the text has no
    /// room on one line.
    pub fn controls(&self, cut: bool) -> Vec<Control> {
        let links = (0..self.text.links.len()).map(Control::Link);
        let buttons = (0..self.buttons.len()).map(Control::Button);
        let mut controls: Vec<_> = links.chain(buttons).collect();
        if self.extension().is_some() || !self.more.is_empty() {
            controls.push(Control::More);
        }
        if self.can_collapse() && (self.expanded || self.can_expand(cut)) {
            controls.push(Control::Toggle);
        }
        if !self.is_busy() {
            controls.push(Control::Close);
        }
        controls
    }

    pub fn can_expand(&self, cut: bool) -> bool {
        cut || self.source.is_some()
    }

    fn repeats(&self, other: &Self) -> bool {
        !self.is_busy()
            && !other.is_busy()
            && self.source == other.source
            && self.text.raw == other.text.raw
            && (self.buttons.iter().map(|b| &b.label)).eq(other.buttons.iter().map(|b| &b.label))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    /// In the text.
    Link(usize),
    Button(usize),
    More,
    Toggle,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Go {
    Next,
    Previous,
    First,
    Last,
}

/// The sign of the bell and its hint.
#[derive(Clone, Debug, PartialEq)]
pub struct Bell {
    pub icon: &'static str,
    pub glyph: char,
    pub tip: String,
}

/// What happened to a new message.
#[derive(Debug, Default, PartialEq)]
pub struct Added {
    pub id: u64,
    pub toast: bool,
    /// Earlier ones that said the same.
    pub replaced: Vec<Notice>,
}

#[derive(Default)]
pub struct List {
    /// The newest comes first, here and in the toasts.
    items: Vec<Notice>,
    toasts: Vec<u64>,
    center: bool,
    /// How many have come since the user had a look at the list.
    unseen: usize,
    last: u64,
    burst: VecDeque<Instant>,
    /// The message with the keyboard, and its button, or 0 for the message.
    at: Option<u64>,
    pub slot: usize,
}

impl List {
    pub fn items(&self) -> &[Notice] {
        &self.items
    }

    pub fn get(&self, id: u64) -> Option<&Notice> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Notice> {
        self.items.iter_mut().find(|item| item.id == id)
    }

    /// Messages without a question stay when nobody waits for them any more.
    pub fn release_plain(&mut self) {
        for item in &mut self.items {
            if matches!(item.owner, Owner::Question(_)) && item.buttons.is_empty() {
                item.owner = Owner::Nobody;
            }
        }
    }

    pub fn owned(&self, owner: Owner) -> Option<u64> {
        self.items
            .iter()
            .find(|item| item.owner == owner)
            .map(|i| i.id)
    }

    pub fn center(&self) -> bool {
        self.center
    }

    pub fn toasts(&self) -> impl Iterator<Item = &Notice> {
        self.toasts.iter().filter_map(|id| self.get(*id))
    }

    pub fn has_toasts(&self) -> bool {
        !self.toasts.is_empty()
    }

    pub fn is_toast(&self, id: u64) -> bool {
        self.toasts.contains(&id)
    }

    /// Whether the user can see a message, in the list or on its own.
    pub fn is_seen(&self, id: u64) -> bool {
        self.center || self.is_toast(id)
    }

    pub fn add(&mut self, mut notice: Notice, now: Instant) -> Added {
        let old: Vec<_> = (self.items.iter())
            .filter(|item| item.repeats(&notice))
            .map(|item| item.id)
            .collect();
        let replaced = old.into_iter().filter_map(|id| self.remove(id)).collect();
        self.last += 1;
        let id = self.last;
        notice.id = id;
        let mut toast = !notice.silent && !self.center;
        self.items.insert(0, notice);
        if !self.center {
            self.unseen += 1;
        }
        if toast {
            let (most, within) = BURST;
            self.burst.retain(|at| now.duration_since(*at) < within);
            self.burst.push_back(now);
            toast = self.burst.len() <= most;
        }
        if toast {
            self.toasts.insert(0, id);
        }
        Added {
            id,
            toast,
            replaced,
        }
    }

    pub fn remove(&mut self, id: u64) -> Option<Notice> {
        let ix = self.items.iter().position(|item| item.id == id)?;
        self.leave(id);
        self.toasts.retain(|toast| *toast != id);
        if !self.center {
            self.unseen = self.unseen.saturating_sub(1);
        }
        let notice = self.items.remove(ix);
        if self.items.is_empty() {
            self.set_center(false);
        }
        Some(notice)
    }

    /// Everything but what is still under way.
    pub fn clear(&mut self) -> Vec<Notice> {
        let done = self.items.iter().filter(|item| !item.is_busy());
        let done: Vec<_> = done.map(|item| item.id).collect();
        done.into_iter().filter_map(|id| self.remove(id)).collect()
    }

    pub fn can_clear(&self) -> bool {
        self.items.iter().any(|item| !item.is_busy())
    }

    pub fn set_center(&mut self, shown: bool) {
        if shown != self.center {
            self.center = shown;
            self.unseen = 0;
            self.toasts.clear();
            self.focus(None);
        }
    }

    pub fn hide_toast(&mut self, id: u64) {
        if self.is_toast(id) {
            self.leave(id);
            self.toasts.retain(|toast| *toast != id);
        }
    }

    pub fn hide_toasts(&mut self, which: impl Fn(&Notice) -> bool) {
        let gone = self.toasts().filter(|item| which(item));
        let gone: Vec<_> = gone.map(|item| item.id).collect();
        gone.into_iter().for_each(|id| self.hide_toast(id));
    }

    /// The messages that the keyboard can reach.
    fn reachable(&self) -> Vec<u64> {
        match self.center {
            true => self.items.iter().map(|item| item.id).collect(),
            false => self.toasts.iter().copied().take(TOASTS).collect(),
        }
    }

    pub fn at(&self) -> Option<u64> {
        self.at
    }

    pub fn focus(&mut self, id: Option<u64>) {
        self.at = id;
        self.slot = 0;
    }

    /// Something else gets the keyboard when a message goes away.
    fn leave(&mut self, id: u64) {
        if self.at != Some(id) {
            return;
        }
        let mut ids = self.reachable();
        let ix = ids.iter().position(|other| *other == id);
        let next = ix.and_then(|ix| {
            ids.remove(ix);
            ids.get(ix).or(ids.last()).copied()
        });
        self.focus(next);
    }

    pub fn go(&mut self, go: Go) {
        let ids = self.reachable();
        let at = self.at.and_then(|at| ids.iter().position(|id| *id == at));
        let end = ids.len().saturating_sub(1);
        let ix = match (go, at) {
            (Go::First, _) | (Go::Next | Go::Previous, None) => 0,
            (Go::Last, _) => end,
            (Go::Next, Some(at)) => (at + 1).min(end),
            (Go::Previous, Some(at)) => at.saturating_sub(1),
        };
        self.focus(ids.get(ix).copied());
    }

    pub fn bell(&self, muted: bool) -> Bell {
        // Toasts and the list tell it themselves.
        let hidden = !self.center && self.toasts.is_empty();
        let busy = self.items.iter().filter(|item| hidden && item.is_busy());
        let busy = busy.count();
        let news = busy > 0 || self.unseen > 0;
        let (icon, glyph) = match (muted, news) {
            (false, false) => ("bell", '\u{eaa2}'),
            (false, true) => ("bell-dot", '\u{eb9a}'),
            (true, false) => ("bell-slash", '\u{ec08}'),
            (true, true) => ("bell-slash-dot", '\u{ec09}'),
        };
        let tip = if muted {
            "Do Not Disturb Mode is Enabled".into()
        } else if self.center {
            "Hide Notifications".into()
        } else if self.items.is_empty() {
            "No Notifications".into()
        } else {
            let mut tip = match self.unseen {
                0 => "No New Notifications".into(),
                1 => "1 New Notification".into(),
                count => format!("{count} New Notifications"),
            };
            if busy > 0 {
                tip.push_str(&format!(" ({busy} in progress)"));
            }
            tip
        };
        Bell { icon, glyph, tip }
    }
}

/// How many toasts of these heights fit into the window. There is always
/// room for the newest.
pub fn fitting(heights: impl IntoIterator<Item = f32>, room: f32) -> usize {
    let mut left = room * SHARE;
    let fits = |(ix, height): (usize, f32)| {
        left -= height;
        ix == 0 || left >= 0.
    };
    let heights = heights.into_iter().enumerate().take(TOASTS);
    heights.map(fits).take_while(|fits| *fits).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(text: &str) -> Notice {
        Notice::new(Level::Info, Text::plain(text))
    }

    fn asks(text: &str, labels: &[&str]) -> Notice {
        let buttons = labels.iter().enumerate().map(|(ix, label)| Button {
            label: (*label).into(),
            act: Act::Answer(ix as u64),
        });
        notice(text).with_buttons(buttons.collect())
    }

    struct Clock(Instant);

    impl Clock {
        /// Late enough to be no burst.
        fn add(&mut self, list: &mut List, notice: Notice) -> Added {
            self.0 += Duration::from_secs(1);
            list.add(notice, self.0)
        }
    }

    fn shown(list: &List) -> Vec<&str> {
        list.toasts().map(|item| item.text.shown.as_str()).collect()
    }

    #[test]
    fn the_same_message_comes_once() {
        let (mut list, mut clock) = (List::default(), Clock(Instant::now()));
        let first = clock.add(&mut list, asks("Again?", &["Yes"])).id;
        clock.add(&mut list, asks("Again?", &["Yes", "No"]));
        let third = clock.add(&mut list, asks("Again?", &["Yes"]));
        assert_eq!(third.replaced.len(), 1);
        assert_eq!(third.replaced[0].id, first);
        assert_eq!(list.items().len(), 2);
        assert_eq!(list.bell(false).tip, "2 New Notifications");
        // Two operations can have the same name.
        let mut busy = notice("Working");
        busy.progress = Some(None);
        clock.add(&mut list, busy.clone());
        assert!(clock.add(&mut list, busy).replaced.is_empty());
    }

    #[test]
    fn a_burst_ends_up_in_the_list() {
        let (mut list, start) = (List::default(), Instant::now());
        let toasts: Vec<_> = (0..5)
            .map(|n| list.add(notice(&n.to_string()), start).toast)
            .collect();
        assert_eq!(toasts, [true, true, true, false, false]);
        assert_eq!(shown(&list), ["2", "1", "0"]);
        assert!(
            list.add(notice("later"), start + Duration::from_millis(801))
                .toast
        );
        assert_eq!(list.items().len(), 6);
    }

    #[test]
    fn quiet_messages_and_an_open_list_show_no_toasts() {
        let (mut list, mut clock) = (List::default(), Clock(Instant::now()));
        let mut quiet = notice("quiet");
        quiet.silent = true;
        assert!(!clock.add(&mut list, quiet).toast);
        assert_eq!(list.bell(false).icon, "bell-dot");
        clock.add(&mut list, notice("loud"));
        list.set_center(true);
        assert!(!list.has_toasts());
        assert_eq!(list.bell(false).tip, "Hide Notifications");
        assert!(!clock.add(&mut list, notice("third")).toast);
        list.set_center(false);
        let bell = list.bell(false);
        assert_eq!(
            (bell.icon, bell.tip.as_str()),
            ("bell", "No New Notifications")
        );
    }

    #[test]
    fn the_bell_counts_what_is_new_and_hidden() {
        let (mut list, mut clock) = (List::default(), Clock(Instant::now()));
        let tip = |list: &List| list.bell(false).tip;
        assert_eq!(tip(&list), "No Notifications");
        let one = clock.add(&mut list, notice("one")).id;
        assert_eq!(tip(&list), "1 New Notification");
        let mut busy = notice("busy");
        busy.progress = Some(Some(10.));
        clock.add(&mut list, busy);
        assert_eq!(tip(&list), "2 New Notifications");
        list.hide_toasts(|_| true);
        assert_eq!(tip(&list), "2 New Notifications (1 in progress)");
        list.remove(one);
        assert_eq!(tip(&list), "1 New Notification (1 in progress)");
        let bell = list.bell(true);
        assert_eq!(bell.icon, "bell-slash-dot");
        assert_eq!(bell.tip, "Do Not Disturb Mode is Enabled");
        list.set_center(true);
        list.set_center(false);
        assert_eq!(tip(&list), "No New Notifications (1 in progress)");
    }

    #[test]
    fn clearing_leaves_what_is_under_way() {
        let (mut list, mut clock) = (List::default(), Clock(Instant::now()));
        let mut busy = notice("busy");
        busy.progress = Some(None);
        let busy = clock.add(&mut list, busy).id;
        clock.add(&mut list, notice("one"));
        list.set_center(true);
        assert_eq!(list.clear().len(), 1);
        assert!(!list.can_clear());
        assert!(list.center());
        // An empty list hides itself.
        list.remove(busy);
        assert!(!list.center());
    }

    #[test]
    fn the_keyboard_moves_on_when_a_message_goes() {
        let (mut list, mut clock) = (List::default(), Clock(Instant::now()));
        let ids: Vec<_> = ["a", "b", "c", "d"]
            .map(|text| clock.add(&mut list, notice(text)).id)
            .into();
        // Only three of them are visible.
        list.go(Go::Last);
        assert_eq!(list.at(), Some(ids[1]));
        list.go(Go::Next);
        assert_eq!(list.at(), Some(ids[1]));
        list.go(Go::Previous);
        assert_eq!(list.at(), Some(ids[2]));
        list.slot = 2;
        list.remove(ids[2]);
        assert_eq!((list.at(), list.slot), (Some(ids[1]), 0));
        list.go(Go::First);
        assert_eq!(list.at(), Some(ids[3]));
        list.hide_toasts(|_| true);
        assert_eq!(list.at(), None);
        list.set_center(true);
        list.go(Go::Last);
        assert_eq!(list.at(), Some(ids[0]));
        list.remove(ids[0]);
        assert_eq!(list.at(), Some(ids[1]));
    }

    #[test]
    fn only_some_toasts_wait_for_the_user() {
        let mut plain = notice("text");
        assert!(!plain.stays() && plain.can_collapse());
        plain.expanded = true;
        assert!(plain.stays());
        let mut question = asks("Sure?", &["Yes"]);
        assert!(question.expanded && !question.can_collapse() && !question.stays());
        question.level = Level::Error;
        assert!(question.stays());
    }

    #[test]
    fn a_message_has_the_controls_that_make_sense() {
        use Control::*;
        let mut plain = notice("text");
        assert_eq!(plain.controls(false), [Close]);
        assert_eq!(plain.controls(true), [Toggle, Close]);
        plain.source = Some(Source {
            id: Some("a.b".into()),
            label: "B".into(),
        });
        assert_eq!(plain.controls(false), [More, Toggle, Close]);
        plain.progress = Some(None);
        assert_eq!(plain.controls(false), [More, Toggle]);
        let question = asks("Sure?", &["Yes", "No"]);
        assert_eq!(question.controls(true), [Button(0), Button(1), Close]);
        let linked = Notice::new(Level::Info, Text::linked("See [this](command:a)."));
        assert_eq!(linked.controls(false), [Link(0), Close]);
    }

    #[test]
    fn a_small_window_shows_fewer_toasts() {
        assert_eq!(fitting([42.; 5], 700.), 3);
        assert_eq!(fitting([100.; 3], 330.), 2);
        assert_eq!(fitting([900., 42.], 300.), 1);
        assert_eq!(fitting([], 300.), 0);
    }
}
