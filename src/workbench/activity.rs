//! Window focus and recent user activity are independent in vscode.window.
//! Idle tracking is local to each window, including while its host restarts.
use super::*;

#[derive(Default, Clone, Copy, Debug, PartialEq)]
enum Phase {
    #[default]
    Active,
    Quiet,
    Grace,
    Idle,
}

impl Phase {
    fn delay(self) -> Option<Duration> {
        // Same sampling periods as Code - OSS DomActivityTracker and
        // UserActivityService. Input does not reschedule every timer tick.
        match self {
            Self::Active | Self::Quiet => Some(Duration::from_secs(30)),
            Self::Grace => Some(Duration::from_secs(10)),
            Self::Idle => None,
        }
    }

    fn tick(self) -> Self {
        match self {
            Self::Active => Self::Quiet,
            Self::Quiet => Self::Grace,
            Self::Grace | Self::Idle => Self::Idle,
        }
    }
}

#[derive(Default)]
pub(super) struct Activity {
    phase: Phase,
    timer: Option<Task<()>>,
}

impl Activity {
    pub fn active(&self) -> bool {
        self.phase != Phase::Idle
    }
}

impl Workbench {
    pub(super) fn note_activity(&mut self, cx: &mut Context<Self>) {
        let previous = std::mem::take(&mut self.activity.phase);
        if previous == Phase::Idle {
            self.send(json!({"type":"windowState","active":true}));
        }
        if self.activity.timer.is_some() && matches!(previous, Phase::Active | Phase::Quiet) {
            return;
        }
        self.activity.timer = Some(cx.spawn(async move |this, cx| {
            let mut phase = Phase::Active;
            while let Some(delay) = phase.delay() {
                cx.background_executor().timer(delay).await;
                let Ok(next) = this.update(cx, |app, _| app.activity_tick()) else {
                    return;
                };
                phase = next;
            }
        }));
    }

    fn activity_tick(&mut self) -> Phase {
        self.activity.phase = self.activity.phase.tick();
        if !self.activity.active() {
            self.send(json!({"type":"windowState","active":false}));
        }
        self.activity.phase
    }

    #[cfg(feature = "smoke")]
    pub(super) fn simulate_idle(&mut self) {
        self.activity.timer = None;
        while self.activity.active() {
            self.activity_tick();
        }
    }

    pub(super) fn watch_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_activation(window, |app, w, cx| {
            if w.is_window_active() {
                app.sync_blame(true, cx);
                app.main_window_activated(w, cx);
            } else {
                app.selection_input.clear();
            }
            app.send(json!({"type":"windowState","focused":app.is_in_use(w)}));
        })
        .detach();
        self.note_activity(cx);
    }

    // Native browser input bypasses GPUI's normal event routing. Only
    // transmit the fact of interaction, never its key or pointer contents.
    pub(super) fn watch_panel_activity(panel: &crate::webview::Panel, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::bounded(1);
        panel.set_activity_sender(tx);
        cx.spawn(async move |this, cx| {
            while rx.recv().await.is_ok() {
                if this.update(cx, |app, cx| app.note_activity(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_quiet_intervals_and_grace_before_inactivity() {
        let mut phase = Phase::default();
        let mut seconds = 0;
        while let Some(delay) = phase.delay() {
            seconds += delay.as_secs();
            phase = phase.tick();
        }
        assert_eq!(seconds, 70);
        assert_eq!(phase, Phase::Idle);
        assert_eq!(std::mem::take(&mut phase), Phase::Idle);
        assert_eq!(phase, Phase::Active);
    }
}
