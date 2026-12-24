//! Zen owns only native fullscreen transitions that it initiated.
use gpui::Window;
use std::time::{Duration, Instant};

// A denied transition may never send a bounds change. Do not mistake an
// unrelated fullscreen change much later for the requested transition.
const TRANSITION_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct Controller {
    requested: bool,
    /// The way without a space of its own, which only macOS has.
    simple: bool,
    phase: Phase,
}

#[derive(Default)]
enum Phase {
    #[default]
    Passive,
    Pending {
        target: bool,
        deadline: Instant,
    },
    Owned,
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    None,
    Toggle,
    ExitZen,
}

impl Controller {
    pub(super) fn set(&mut self, requested: bool, own_space: bool, window: &mut Window) {
        if matches!(self.phase, Phase::Passive) {
            self.simple = cfg!(target_os = "macos") && !own_space;
        }
        self.update(requested, window);
    }

    /// Keep observing after leaving Zen. An in-flight entry can finish late.
    pub(super) fn observe(&mut self, window: &mut Window) -> bool {
        self.update(self.requested, window)
    }

    /// Whether the window is in full screen as Zen makes it, and in the other way.
    fn look(&self, window: &Window) -> (bool, bool) {
        let ways = (window.is_fullscreen(), window.is_simple_fullscreen());
        if self.simple { (ways.1, ways.0) } else { ways }
    }

    fn update(&mut self, requested: bool, window: &mut Window) -> bool {
        if requested == self.requested && matches!(self.phase, Phase::Passive) {
            return false;
        }
        let (full, other) = self.look(window);
        match self.transition(requested, full, other, Instant::now()) {
            Action::Toggle => {
                if self.simple {
                    window.toggle_simple_fullscreen();
                } else {
                    window.toggle_fullscreen();
                }
                // Some platforms switch immediately. AppKit posts the request
                // and confirms it through a later window bounds notification.
                if self.look(window).0 == requested {
                    self.settled(requested);
                }
                false
            }
            Action::ExitZen => true,
            Action::None => false,
        }
    }

    fn settled(&mut self, fullscreen: bool) {
        self.phase = if fullscreen {
            Phase::Owned
        } else {
            Phase::Passive
        };
    }

    fn transition(
        &mut self,
        requested: bool,
        fullscreen: bool,
        other: bool,
        now: Instant,
    ) -> Action {
        let changed = requested != self.requested;
        self.requested = requested;
        if other {
            // The two ways of macOS are independent of each other.
            self.phase = Phase::Passive;
            return Action::None;
        }
        match self.phase {
            Phase::Passive if !changed || !requested || fullscreen => return Action::None,
            Phase::Owned if !fullscreen => {
                self.phase = Phase::Passive;
                return if requested {
                    Action::ExitZen
                } else {
                    Action::None
                };
            }
            Phase::Owned if requested => return Action::None,
            Phase::Pending { target, deadline } => {
                if now >= deadline {
                    self.phase = Phase::Passive;
                    if !changed || !requested || fullscreen {
                        return Action::None;
                    }
                } else if fullscreen != target {
                    // Never invert an unconfirmed toggle. Remember the latest
                    // request and reconcile it when the platform catches up.
                    return Action::None;
                } else if fullscreen == requested {
                    self.settled(fullscreen);
                    return Action::None;
                }
            }
            _ => {}
        }
        self.phase = Phase::Pending {
            target: requested,
            deadline: now + TRANSITION_TIMEOUT,
        };
        Action::Toggle
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::{ExitZen, None, Toggle};

    #[test]
    fn preserves_preexisting_fullscreen_and_windowed_zen() {
        let now = Instant::now();
        for (native, simple) in [(true, false), (false, true)] {
            let mut c = Controller::default();
            assert_eq!(c.transition(true, native, simple, now), None);
            assert_eq!(c.transition(true, false, false, now), None);
            assert_eq!(c.transition(false, native, simple, now), None);
        }
        let mut c = Controller::default();
        assert_eq!(c.transition(false, false, false, now), None);
        assert_eq!(c.transition(false, true, false, now), None);
    }

    #[test]
    fn user_exit_ends_zen_once_only_after_confirmed_entry() {
        let now = Instant::now();
        let mut c = Controller::default();
        assert_eq!(c.transition(true, false, false, now), Toggle);
        assert_eq!(c.transition(true, false, false, now), None);
        assert_eq!(c.transition(true, true, false, now), None);
        assert_eq!(c.transition(true, false, false, now), ExitZen);
        assert_eq!(c.transition(true, false, false, now), None);
        assert_eq!(c.transition(false, false, false, now), None);
    }

    #[test]
    fn reversals_wait_for_each_in_flight_toggle() {
        let now = Instant::now();
        let mut c = Controller::default();
        assert_eq!(c.transition(true, false, false, now), Toggle);
        assert_eq!(c.transition(false, false, false, now), None);
        assert_eq!(c.transition(false, true, false, now), Toggle);
        assert_eq!(c.transition(true, true, false, now), None);
        assert_eq!(c.transition(true, false, false, now), Toggle);
        assert_eq!(c.transition(true, true, false, now), None);
        assert_eq!(c.transition(false, true, false, now), Toggle);
        assert_eq!(c.transition(false, true, false, now), None);
        assert_eq!(c.transition(false, false, false, now), None);
    }

    #[test]
    fn failed_entry_does_not_claim_a_later_manual_toggle() {
        let now = Instant::now();
        let mut c = Controller::default();
        assert_eq!(c.transition(true, false, false, now), Toggle);
        let later = now + TRANSITION_TIMEOUT;
        assert_eq!(c.transition(true, true, false, later), None);
        assert_eq!(c.transition(false, true, false, later), None);
        assert_eq!(c.transition(true, false, false, later), Toggle);
    }
}
