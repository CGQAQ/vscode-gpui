//! What a window says while the way to its computer is closed, and how the
//! user can open it again.
use super::*;
use notices::{
    model::{Act, Button, Level, Notice, Owner},
    text::Text,
};

/// Nobody has to hear of a shorter loss. This counts from the last word of the
/// other computer. A workflow doesn't have that much time.
const PATIENCE: u64 = if cfg!(feature = "smoke") {
    1_000
} else {
    40_000
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Step {
    Now,
    Reload,
    /// Start from the beginning, without the window losing anything.
    Again,
    Close,
}

fn buttons(steps: &[Step]) -> Vec<Button> {
    let label = |step| match step {
        Step::Now => "Reconnect Now",
        Step::Reload => "Reload Window",
        Step::Again => "Retry",
        Step::Close => "Close Remote Connection",
    };
    let button = |&step| Button {
        label: say(label(step)).into(),
        act: Act::Connection(step),
    };
    steps.iter().map(button).collect()
}

/// What a message in the corner says about a state, if one is there or if the
/// loss lasts long enough.
fn says(state: &link::State, shown: bool) -> Option<(&'static str, &'static [Step])> {
    use Step::{Now, Reload};
    let told = |quiet: u64| shown || quiet > PATIENCE;
    Some(match *state {
        link::State::Lost { quiet } if told(quiet) => ("Connection Lost", &[Now, Reload]),
        // The time follows.
        link::State::Waiting { .. } if shown => ("", &[Now, Reload]),
        link::State::Connecting { quiet } if told(quiet) => {
            ("Disconnected. Attempting to reconnect...", &[Reload])
        }
        _ => return None,
    })
}

fn countdown(seconds: u64) -> String {
    match seconds {
        1 => say("Attempting to reconnect in 1 second...").into(),
        _ => {
            let text = format!("Attempting to reconnect in {seconds} seconds...");
            phrase(&text).into_owned()
        }
    }
}

impl Workbench {
    pub(super) fn tell_connection(&mut self, state: &link::State, cx: &mut Context<Self>) {
        self.distant.countdown = None;
        let shown = self.notices.list.owned(Owner::Connection).is_some();
        if let link::State::Failed { text, handled } = state {
            self.drop_owned(Owner::Connection, cx);
            return self.tell_no_way(text, *handled, cx);
        }
        let Some((text, steps)) = says(state, shown) else {
            return self.drop_owned(Owner::Connection, cx);
        };
        let text = match *state {
            link::State::Waiting { seconds } => {
                self.count_down(seconds, cx);
                countdown(seconds)
            }
            _ => say(text).into(),
        };
        let mut notice = Notice::new(Level::Warning, Text::plain(text));
        notice = notice.with_buttons(buttons(steps));
        notice.sticky = true;
        self.replace_notice(notice, Owner::Connection, cx);
    }

    /// Nobody tries again by itself.
    fn tell_no_way(&mut self, text: &str, handled: bool, cx: &mut Context<Self>) {
        let authority = self.authority().unwrap_or_default();
        let place = remote::place(authority);
        self.log_as(
            output::ERROR,
            format!("Could not connect to {authority}. {text}"),
        );
        if handled {
            return;
        }
        let text = match self.distant.reached {
            true => format!("Cannot reconnect to {place}. {text}"),
            false => {
                format!("Failed to connect to the remote extension host server (Error: {text})")
            }
        };
        let notice = Notice::new(Level::Error, Text::plain(remote::legible(&text)));
        let notice = notice.with_buttons(buttons(&[Step::Again, Step::Close]));
        self.replace_notice(notice, Owner::Connection, cx);
    }

    fn count_down(&mut self, seconds: u64, cx: &mut Context<Self>) {
        self.distant.countdown = Some(cx.spawn(async move |this, cx| {
            for left in (1..seconds).rev() {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let told = this.update(cx, |app, cx| {
                    let list = &mut app.notices.list;
                    let own = list.owned(Owner::Connection);
                    if let Some(notice) = own.and_then(|id| list.get_mut(id)) {
                        notice.text = Text::plain(countdown(left));
                        cx.notify();
                    }
                });
                if told.is_err() {
                    break;
                }
            }
        }));
    }

    pub(in crate::workbench) fn answer_connection(
        &mut self,
        step: Step,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match step {
            Step::Now => {
                if let Some(link) = &self.distant.link {
                    link.hurry();
                }
            }
            Step::Reload => self.windows_command(windows::RELOAD, w, cx),
            Step::Again => self.connect_again(w, cx),
            Step::Close => self.windows_command(windows::CLOSE_REMOTE, w, cx),
        }
    }

    /// The client of VS Code gives up for good after some tries, so another
    /// process has to go on.
    pub(in crate::workbench) fn connect_again(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.distant.reach() != Reach::Lost {
            return;
        }
        self.drop_owned(Owner::Connection, cx);
        self.distant.state = None;
        self.distant.asked = None;
        self.revive_extensions(w, cx);
        // The old connection goes after the new one is there, so that nothing
        // that is known about the files gets lost.
        self.connect(w, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use link::State;

    #[test]
    fn a_short_loss_stays_quiet() {
        let text = |state, shown| says(&state, shown).map(|(text, _)| text);
        assert_eq!(
            text(
                State::Lost {
                    quiet: PATIENCE / 2
                },
                false
            ),
            None
        );
        assert_eq!(text(State::Waiting { seconds: 5 }, false), None);
        assert_eq!(text(State::Connecting { quiet: PATIENCE }, false), None);
        let long = PATIENCE + 1;
        assert_eq!(
            text(State::Lost { quiet: long }, false),
            Some("Connection Lost")
        );
        assert!(text(State::Connecting { quiet: long }, false).is_some());
        // It changes together with the state once it is there.
        assert!(text(State::Waiting { seconds: 5 }, true).is_some());
        assert!(text(State::Connecting { quiet: 0 }, true).is_some());
        let connected = State::Connected {
            home: None,
            system: None,
            settings: None,
            readonly: false,
            why: None,
        };
        assert_eq!(text(connected, true), None);
        assert!(countdown(1).ends_with("in 1 second...") && countdown(2).contains("2 seconds"));
    }
}
