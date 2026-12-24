//! Sounds, and texts for a screen reader, that tell what has happened or what
//! is at the cursor.
use super::*;
use gpui::{div, px};
use std::collections::VecDeque;

mod cursor;
mod list;
mod player;
mod preferences;
mod reader;
mod table;

pub(super) use list::{SOUNDS, TEXTS, is_pick};
pub(super) use preferences::preferences;
pub(super) use reader::{ASK as ASK_READER, SETTING as READER, TOGGLE as TOGGLE_READER};
use table::Row;
pub(super) use table::Signal;

const VOLUME: &str = "accessibility.signalOptions.volume";

/// Commands that empty a list. The list can be out of sight.
const CLEARS: [&str; 4] = [
    "workbench.output.action.clearOutput",
    "debug.clearConsole",
    "workbench.action.terminal.clear",
    search::commands::CLEAR,
];

/// How long something runs before it is worth a signal, and the time between
/// two of them.
const PROGRESS: [Duration; 2] = [Duration::from_secs(3), Duration::from_secs(5)];

/// The two ways to tell the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Way {
    Sound,
    Text,
}

impl Way {
    fn key(self) -> &'static str {
        match self {
            Self::Sound => "sound",
            Self::Text => "announcement",
        }
    }
}

#[derive(Default)]
pub(super) struct Signals {
    player: player::Player,
    reader: reader::Reader,
    cursor: cursor::Watch,
    progress: Option<Task<()>>,
    /// The last sound that the list has played.
    listed: Option<usize>,
    /// The line that an inline suggestion would make.
    suggested: Option<(gpui::EntityId, usize, String)>,
    texts: Texts,
}

/// What a screen reader has to say. Each text is new to it, also if it says
/// the same as the last one.
#[derive(Default)]
struct Texts {
    count: u64,
    last: VecDeque<(u64, String)>,
}

impl Texts {
    /// Texts of one moment must not replace each other before they are read.
    const KEPT: usize = 4;

    fn say(&mut self, text: String) {
        self.count += 1;
        self.last.push_back((self.count, text));
        if self.last.len() > Self::KEPT {
            self.last.pop_front();
        }
    }
}

impl Signals {
    /// The text of the editor in front has changed, or a change was undone or
    /// done again.
    pub(super) fn edited(&mut self, replayed: bool) {
        self.cursor.edited(replayed);
    }
}

/// Whether a value of a setting wants the signal now.
fn wants(value: &str, reads: bool, asked: bool) -> bool {
    match value {
        "on" | "always" => true,
        "auto" => reads,
        "userGesture" => asked,
        _ => false,
    }
}

fn volume(setting: &Value) -> f32 {
    let percent = match setting {
        Value::Null => 70.,
        value => value.as_f64().unwrap_or(50.),
    };
    (percent.clamp(0., 100.) / 100.) as f32
}

impl Workbench {
    fn signal_value(&self, row: &Row, way: Way) -> String {
        let set = self.settings.merged(None, &row.setting());
        let value = set.get(way.key()).and_then(Value::as_str);
        value.unwrap_or(row.usual(way)).to_owned()
    }

    fn signal_wanted(&self, signal: Signal, way: Way, asked: bool) -> bool {
        let row = signal.row();
        let reads = self.reader_optimized();
        let possible = way == Way::Sound || reads && row.text.is_some();
        possible && wants(&self.signal_value(row, way), reads, asked)
    }

    fn give_signal(&mut self, signal: Signal, way: Way, cx: &mut Context<Self>) {
        let row = signal.row();
        match (way, row.text) {
            (Way::Sound, _) => self.play_signal(row, false),
            (Way::Text, Some(text)) => self.announce(text, cx),
            _ => {}
        }
    }

    fn play_signal(&mut self, row: &Row, again: bool) {
        let volume = volume(self.settings.get(VOLUME, ""));
        self.signals.player.play(row.sound, volume, again);
    }

    /// Let a screen reader say something as soon as it is quiet.
    pub(super) fn announce(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        if self.reader_optimized() {
            self.signals.texts.say(text.into());
            cx.notify();
        }
    }

    /// Something has happened that the user didn't ask for directly.
    pub(super) fn signal(&mut self, signal: Signal, cx: &mut Context<Self>) {
        self.signal_asked(signal, false, cx);
    }

    pub(super) fn signal_asked(&mut self, signal: Signal, asked: bool, cx: &mut Context<Self>) {
        for way in [Way::Text, Way::Sound] {
            if self.signal_wanted(signal, way, asked) {
                self.give_signal(signal, way, cx);
            }
        }
    }

    /// `always` is for users who did not choose a sound but want to hear it.
    pub(super) fn ring_bell(&mut self, always: bool, cx: &mut Context<Self>) {
        let row = Signal::TerminalBell.row();
        let chosen = self.settings.merged(None, &row.setting());
        if always && chosen.get(Way::Sound.key()).is_none() {
            self.play_signal(row, false);
        } else {
            self.signal(Signal::TerminalBell, cx);
        }
    }

    /// What the extension host has done.
    pub(super) fn host_signal(&mut self, key: &str, asked: bool, cx: &mut Context<Self>) {
        match Signal::named(key) {
            // Two sounds right after each other are hard to tell apart.
            Some(signal @ Signal::CodeActionApplied) => cx
                .spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    let _ = this.update(cx, |app, cx| app.signal(signal, cx));
                })
                .detach(),
            Some(signal) => self.signal_asked(signal, asked, cx),
            None => {}
        }
    }

    pub(super) fn signal_command(&mut self, id: &str, cx: &mut Context<Self>) {
        if CLEARS.contains(&id) {
            self.signal(Signal::Clear, cx);
        }
    }

    /// Commands of a terminal are over. A shell that doesn't know how one
    /// ended counts it as done.
    pub(super) fn signal_ended(&mut self, codes: &[Option<i32>], cx: &mut Context<Self>) {
        for code in codes {
            let signal = match code {
                None | Some(0) => Signal::CommandSucceeded,
                Some(_) => Signal::CommandFailed,
            };
            self.signal(signal, cx);
        }
    }

    /// Call this when something starts or ends that the status bar shows.
    pub(super) fn watch_progress(&mut self, cx: &mut Context<Self>) {
        if self.progress.is_empty() {
            self.signals.progress = None;
        } else if self.signals.progress.is_none() {
            self.signals.progress = Some(cx.spawn(async move |this, cx| {
                let [mut pause, next] = PROGRESS;
                loop {
                    cx.background_executor().timer(pause).await;
                    let told = this.update(cx, |app, cx| app.signal(Signal::Progress, cx));
                    if told.is_err() {
                        return;
                    }
                    pause = next;
                }
            }));
        }
    }

    /// An inline suggestion is there. Typing its next letters leads to the
    /// same line, which is not worth another signal.
    pub(super) fn suggestion_shown(
        &mut self,
        editor: gpui::EntityId,
        row: usize,
        line: String,
        cx: &mut Context<Self>,
    ) {
        let shown = Some((editor, row, line));
        if self.signals.suggested != shown {
            let line = shown.as_ref().map(|(_, _, line)| line.clone());
            self.signals.suggested = shown;
            self.signal(Signal::InlineSuggestionOnLine, cx);
            self.suggested(&line.unwrap_or_default(), cx);
        }
    }

    /// The texts for a screen reader. Nothing of them is visible.
    pub(super) fn announcements(&self) -> impl IntoElement + use<> {
        use gpui::accesskit::{Live, Node, Role};
        let texts = self.signals.texts.last.clone();
        div()
            .id("announcements")
            .absolute()
            .size(px(1.))
            .role(Role::Group)
            .a11y_synthetic_children(move |nodes| {
                for (number, text) in texts {
                    let mut node = Node::new(Role::Label);
                    node.set_value(text);
                    node.set_live(Live::Polite);
                    nodes.push_child(nodes.synthetic_node_id(number), node);
                }
            })
    }
}

#[cfg(feature = "smoke")]
impl Signals {
    /// The sounds since the last call. Nothing plays them.
    pub(super) fn heard(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.player.heard)
    }

    /// As if enough time had passed for every sound to end.
    pub(super) fn quiet(&mut self) {
        self.player.playing.clear();
    }

    /// As if a screen reader had started.
    pub(super) fn pretend_reader(&mut self) {
        self.reader.pretended = true;
    }

    pub(super) fn said(&mut self) -> Vec<String> {
        self.texts.last.drain(..).map(|(_, text)| text).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_decide_with_the_reader_and_the_user() {
        let all = |value| {
            let ways = [(false, false), (true, false), (false, true)];
            ways.map(|(reads, asked)| wants(value, reads, asked))
        };
        assert_eq!(all("on"), [true; 3]);
        assert_eq!(all("always"), [true; 3]);
        assert_eq!(all("auto"), [false, true, false]);
        assert_eq!(all("userGesture"), [false, false, true]);
        for value in ["off", "never", "loud"] {
            assert_eq!(all(value), [false; 3]);
        }
    }

    #[test]
    fn the_volume_has_limits_and_a_middle_for_mistakes() {
        let found = [json!(null), json!(0), json!(35), json!(500), json!("loud")]
            .map(|value| volume(&value));
        assert_eq!(found, [0.7, 0., 0.35, 1., 0.5]);
    }

    #[test]
    fn equal_texts_stay_apart_and_old_ones_go() {
        let mut texts = Texts::default();
        for _ in 0..6 {
            texts.say("Error".into());
        }
        let numbers: Vec<_> = texts.last.iter().map(|(number, _)| *number).collect();
        assert_eq!(numbers, [3, 4, 5, 6]);
    }
}
