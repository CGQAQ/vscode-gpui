//! How the last run of a cell went and how long it took, in the words of
//! VS Code.
use super::*;
use crate::workbench::locale::Tooltip;
use crate::workbench::locale::say;
use gpui::{Div, div, px, rgb};
use options::Options;
use std::time::{SystemTime, UNIX_EPOCH};

const CHECK: char = '\u{eab2}';
const ERROR: char = '\u{ea87}';
const CLOCK: char = '\u{ea82}';
const SYNC: char = '\u{ea77}';
/// How often a running time changes, and later that of a long run.
const TICK: Duration = Duration::from_millis(100);
const SLOW: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Done,
    Failed,
    Pending,
    Running,
}

/// A time in milliseconds. Short ones can be exact.
fn length(time: f64, exact: bool) -> String {
    let time = time.max(0.) as u64;
    if exact && time < 1000 {
        return format!("{time}ms");
    }
    let (seconds, tenths) = (time / 1000, time % 1000 / 100);
    match seconds / 60 {
        0 => format!("{seconds}.{tenths}s"),
        minutes => format!("{minutes}m {}.{tenths}s", seconds % 60),
    }
}

fn now() -> f64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0., |now| now.as_secs_f64() * 1000.)
}

fn phase(running: bool, success: Option<bool>, last: &LastRun) -> Option<Phase> {
    match (running, success) {
        (true, _) if last.started.is_none() => Some(Phase::Pending),
        (true, _) => Some(Phase::Running),
        (false, Some(true)) => Some(Phase::Done),
        (false, Some(false)) => Some(Phase::Failed),
        (false, None) => None,
    }
}

/// The time to show, and more about it.
fn told(last: &LastRun, running: bool, verbose: bool, now: f64) -> Option<(String, String)> {
    let started = last.started?;
    if running {
        return Some((length(now - started, false), String::new()));
    }
    let time = last.ended? - started;
    let clock = last.clock.as_deref().unwrap_or_default();
    let short = length(time, false);
    let text = match verbose {
        true => format!("Last Execution: {clock}, Duration: {short}"),
        false => short,
    };
    let more = format!(
        "Last Execution {clock}\nExecution Time {}",
        length(time, true)
    );
    Some((text, more))
}

/// What the heading of a cell says about its run.
pub(super) fn view(cell: &Cell, options: &Options, cx: &App) -> Option<impl IntoElement + use<>> {
    if !options.says_runs {
        return None;
    }
    let colors = crate::theme::palette(cx);
    let status = |kind| {
        let name = format!("notebookStatus{kind}Icon.foreground");
        crate::theme::named(cx, &name, colors.editor)
    };
    let phase = phase(cell.running, cell.success, &cell.last)?;
    let (glyph, color, title) = match phase {
        Phase::Done => (CHECK, status("Success"), "Success"),
        Phase::Failed => (ERROR, status("Error"), "Failed"),
        Phase::Pending => (CLOCK, colors.dim, "Pending"),
        Phase::Running => (SYNC, status(say("Running")), say("Executing")),
    };
    let icon = gpui::svg()
        .data(icons::drawn(glyph))
        .size(px(14.))
        .text_color(rgb(color));
    let time = told(&cell.last, cell.running, options.says_when, now());
    let time = time.filter(|_| !cell.paused).map(|(text, more)| {
        let time = div().id(("run-time", cell.handle)).child(text);
        match more.is_empty() {
            true => time,
            false => time
                .tooltip(move |w, cx| Tooltip::new(more.clone()).build(w, cx))
                .tooltip_show_delay(crate::workbench::view::tip_delay::delay()),
        }
    });
    let mark = div().id(("run-mark", cell.handle)).child(icon);
    let mark = mark
        .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
        .tooltip_show_delay(crate::workbench::view::tip_delay::delay());
    let line: Div = parts::row().gap(px(4.)).flex_shrink_0();
    Some(line.child(mark).children(time))
}

impl Workbench {
    /// Draw again while the time of a cell on the screen goes on.
    pub(super) fn sync_run_times(&mut self, view: &str, cx: &mut Context<Self>) {
        let Some(book) = self.view_mut(view) else {
            return;
        };
        if book.clock.is_some() {
            return;
        }
        let seen = book.viewport.clone().unwrap_or(0..book.cells.len());
        let cells = book.cells.get(seen).unwrap_or_default().iter();
        let starts =
            cells.filter_map(|cell| cell.last.started.filter(|_| cell.running && !cell.paused));
        let Some(latest) = starts.reduce(f64::max) else {
            return;
        };
        let pause = if now() - latest < 60_000. { TICK } else { SLOW };
        let view = view.to_owned();
        book.clock = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(pause).await;
            let _ = this.update(cx, |app, cx| {
                if let Some(book) = app.view_mut(&view) {
                    book.clock = None;
                    cx.notify();
                }
            });
        }));
    }
}

#[cfg(feature = "smoke")]
impl Notebook {
    /// What the heading of a cell says about its run.
    pub(in crate::workbench) fn run_of(&self, index: usize, verbose: bool) -> Option<String> {
        let cell = &self.cells[index];
        let phase = phase(cell.running, cell.success, &cell.last)?;
        let time = told(&cell.last, cell.running, verbose, now());
        let time = time.filter(|_| !cell.paused);
        Some(format!("{phase:?} {}", time.unwrap_or_default().0))
    }

    /// Whether the time of a run is drawn again soon.
    pub(in crate::workbench) fn is_ticking(&self) -> bool {
        self.clock.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_look_as_in_vs_code() {
        let short = |time| length(time, false);
        assert_eq!(
            [short(0.), short(99.), short(1234.)],
            ["0.0s", "0.0s", "1.2s"]
        );
        assert_eq!([short(59_999.), short(60_000.)], ["59.9s", "1m 0.0s"]);
        assert_eq!(short(3_723_456.), "62m 3.4s");
        assert_eq!(short(-5.), "0.0s");
        assert_eq!([length(999., true), length(1000., true)], ["999ms", "1.0s"]);
    }

    #[test]
    fn a_run_waits_goes_on_and_ends() {
        let mut last = LastRun::default();
        assert_eq!(phase(false, None, &last), None);
        assert_eq!(phase(true, None, &last), Some(Phase::Pending));
        assert_eq!(told(&last, true, false, 5000.), None);
        last.started = Some(1000.);
        assert_eq!(phase(true, Some(true), &last), Some(Phase::Running));
        let text = |last: &LastRun, running, verbose| {
            told(last, running, verbose, 5000.).map(|(text, _)| text)
        };
        assert_eq!(text(&last, true, true).unwrap(), "4.0s");
        // A kernel does not have to say when a run ended.
        assert_eq!(text(&last, false, false), None);
        last.ended = Some(1250.);
        last.clock = Some("10:20".into());
        assert_eq!(phase(false, Some(false), &last), Some(Phase::Failed));
        assert_eq!(text(&last, false, false).unwrap(), "0.2s");
        let (long, more) = told(&last, false, true, 0.).unwrap();
        assert_eq!(long, "Last Execution: 10:20, Duration: 0.2s");
        assert_eq!(more, "Last Execution 10:20\nExecution Time 250ms");
    }
}
