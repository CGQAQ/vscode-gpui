//! Developer: Startup Performance. A document says when the app did what until
//! it was ready, and what the extensions took.
use super::*;
use host::{Activation, Mark};
use std::{
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

const URI: &str = "perf:Startup Performance";
const TITLE: &str = "Startup Performance";

static STARTED: OnceLock<f64> = OnceLock::new();

fn now() -> f64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0., |now| now.as_micros() as f64 / 1000.)
}

/// Call this first in the program.
pub fn begin() {
    STARTED.get_or_init(now);
}

/// What this window did while it opened, in milliseconds since 1970.
#[derive(Default)]
pub struct Marks {
    marks: Vec<(&'static str, f64)>,
    /// The marks and extensions of the extension host, once it answered.
    host: Option<(Vec<Mark>, Vec<Activation>)>,
    /// A document waits for them.
    asked: bool,
}

/// `scripts/speed.mjs` starts the app to read these times. Its window stays
/// hidden.
#[cfg(feature = "smoke")]
pub fn measured() -> bool {
    std::env::var_os("CODE_GPUI_SPEED_START").is_some()
}

impl Marks {
    pub fn set(&mut self, name: &'static str) {
        if !self.marks.iter().any(|(old, _)| *old == name) {
            self.marks.push((name, now()));
            #[cfg(feature = "smoke")]
            if measured() {
                let started = STARTED.get().copied().unwrap_or_default();
                println!("speed start.{name} {:.1}", now() - started);
            }
        }
    }

    pub fn forget(&mut self, name: &str) {
        self.marks.retain(|(old, _)| *old != name);
        self.host = None;
    }

    pub fn has(&self, name: &str) -> bool {
        self.marks.iter().any(|(old, _)| *old == name)
    }

    fn at(&self, name: &str) -> Option<f64> {
        let host = self.host.iter().flat_map(|(marks, _)| marks);
        (self.marks.iter().map(|(name, at)| (*name, *at)))
            .chain(host.map(|mark| (mark.name.as_str(), mark.start_time)))
            .find(|(other, _)| *other == name)
            .map(|(_, at)| at)
    }
}

pub const NEW: &str = "window/willCreate";
pub const MADE: &str = "window/didCreate";
pub const DRAWN: &str = "window/firstDraw";
pub const HOST: &str = "host/willStart";
pub const READY: &str = "host/ready";

/// A table whose columns line up in the source.
fn table(head: &[&str], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<_> = head.iter().map(|text| text.chars().count()).collect();
    for row in rows {
        for (width, text) in widths.iter_mut().zip(row) {
            *width = text.chars().count().max(*width);
        }
    }
    let line = |cells: &mut dyn Iterator<Item = &str>| {
        let cells = cells.zip(&widths).map(|(text, &width)| {
            let rest = width - text.chars().count();
            format!(" {text}{} ", " ".repeat(rest))
        });
        format!("|{}|\n", cells.collect::<Vec<_>>().join("|"))
    };
    let mut out = line(&mut head.iter().copied());
    let rule = widths.iter().map(|width| "-".repeat(width + 2));
    out += &format!("|{}|\n", rule.collect::<Vec<_>>().join("|"));
    for row in rows {
        out += &line(&mut row.iter().map(String::as_str));
    }
    out
}

fn ms(value: Option<f64>) -> String {
    value.map_or("-".into(), |value| format!("{value:.0}"))
}

fn report(started: f64, info: &[(&str, String)], marks: &Marks) -> String {
    let between = |from: Option<f64>, to: &str| Some((marks.at(to)? - from?).max(0.));
    let start = Some(started);
    let spans = [
        ("start => window", between(start, NEW), "main", ""),
        (
            "create window",
            between(marks.at(NEW), MADE),
            "window",
            "settings, session, editors",
        ),
        ("first draw", between(marks.at(MADE), DRAWN), "window", ""),
        ("start => first draw", between(start, DRAWN), "window", ""),
        (
            "start extension host",
            between(marks.at(HOST), READY),
            "extension host",
            "until its extensions are known",
        ),
        ("start => extensions", between(start, READY), "window", ""),
    ];
    let mut out = String::from("## System Info\n\n");
    for (name, value) in info {
        out += &format!("*  {name}: {value}\n");
    }
    out += "\n## Performance Marks\n\n";
    let rows: Vec<_> = (spans.iter())
        .map(|(what, took, process, note)| {
            vec![
                what.to_string(),
                ms(*took),
                format!("[{process}]"),
                (if note.is_empty() { "-" } else { note }).to_string(),
            ]
        })
        .collect();
    out += &table(&["What", "Duration", "Process", "Info"], &rows);
    out += "\n## Extension Activation Stats\n\n";
    match marks.host.as_ref().map(|(_, extensions)| extensions) {
        Some(all) if !all.is_empty() => {
            let mut all: Vec<_> = all.iter().collect();
            all.sort_by_key(|item| !item.startup);
            let text = |text: &Option<String>| text.clone().unwrap_or("-".into());
            let rows: Vec<_> = (all.iter())
                .map(|item| {
                    vec![
                        item.id.clone(),
                        item.startup.to_string(),
                        ms(item.load),
                        ms(item.call),
                        ms(item.resolve),
                        text(&item.event),
                        text(&item.requester),
                    ]
                })
                .collect();
            let head = [
                "Extension",
                "Eager",
                "Load Code",
                "Call Activate",
                "Finish Activate",
                "Event",
                "By",
            ];
            out += &table(&head, &rows);
        }
        Some(_) => out += "No extension has been activated yet.\n",
        None => out += "The extension host is not running.\n",
    }
    let mut own: Vec<_> = marks.marks.clone();
    own.insert(0, ("main/start", started));
    let host = marks.host.iter().flat_map(|(marks, _)| marks);
    let host: Vec<_> = host.map(|mark| (&*mark.name, mark.start_time)).collect();
    for (source, list) in [("window", own), ("extension host", host)] {
        if list.is_empty() {
            continue;
        }
        out += &format!("\n## Raw Perf Marks: {source}\n\n```\nName\tTimestamp\tDelta\tTotal\n");
        let mut last = started;
        for (name, at) in list {
            out += &format!(
                "{name}\t{at:.0}\t{:.0}\t{:.0}\n",
                (at - last).max(0.),
                at - started
            );
            last = at;
        }
        out += "```\n";
    }
    out
}

impl Workbench {
    pub(super) fn show_startup(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.developer.marks.host = None;
        self.developer.marks.asked = self.host.is_some();
        if self.host.is_some() {
            self.send(json!({"type":"startupInfo"}));
        } else {
            self.write_startup(w, cx);
        }
    }

    pub(in crate::workbench) fn receive_startup(
        &mut self,
        marks: Vec<Mark>,
        extensions: Vec<Activation>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.developer.marks.host = Some((marks, extensions));
        if std::mem::take(&mut self.developer.marks.asked) {
            self.write_startup(w, cx);
        }
    }

    fn write_startup(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        begin();
        let started = STARTED.get().copied().unwrap_or_default();
        let threads = std::thread::available_parallelism().map_or(0, |count| count.get());
        let editors = self.tabs.len();
        let info = [
            ("Code GPUI", env!("CARGO_PKG_VERSION").to_owned()),
            (
                "System",
                format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            ),
            ("CPU threads", threads.to_string()),
            ("Editors", editors.to_string()),
            ("Trusted folder", self.trust.trusted.to_string()),
            ("Installed extensions", self.installed.len().to_string()),
        ];
        let text = report(started, &info, &self.developer.marks);
        self.show_text(URI, TITLE, "markdown", text, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_measures_from_the_start_and_leaves_gaps_open() {
        let mut marks = Marks {
            marks: vec![(NEW, 1100.), (MADE, 1180.), (DRAWN, 1200.)],
            ..Default::default()
        };
        let info = [("CPU threads", "8".to_owned())];
        let text = report(1000., &info, &marks);
        assert!(text.starts_with("## System Info\n\n*  CPU threads: 8\n\n## Performance Marks"));
        assert!(text.contains("| start => first draw  | 200      | [window]"));
        assert!(text.contains("| start extension host | -        |"));
        assert!(text.contains("The extension host is not running."));
        assert!(text.contains("main/start\t1000\t0\t0\nwindow/willCreate\t1100\t100\t100\n"));
        let one = |id: &str, startup| Activation {
            id: id.into(),
            startup,
            load: Some(3.4),
            event: Some("*".into()),
            ..Default::default()
        };
        let mark = Mark {
            name: "code/extHost/ready".into(),
            start_time: 1500.,
        };
        marks.host = Some((vec![mark], vec![one("b.late", false), one("a.eager", true)]));
        let text = report(1000., &info, &marks);
        let rows: Vec<_> = text.lines().filter(|line| line.contains("| *")).collect();
        assert_eq!(
            rows,
            [
                "| a.eager   | true  | 3         | -             | -               | *     | -  |",
                "| b.late    | false | 3         | -             | -               | *     | -  |",
            ]
        );
        assert!(text.ends_with("code/extHost/ready\t1500\t500\t500\n```\n"));
    }

    #[test]
    fn a_mark_keeps_its_first_time_until_it_is_forgotten() {
        let mut marks = Marks::default();
        marks.set(HOST);
        let first = marks.at(HOST);
        marks.set(HOST);
        assert!(first.is_some() && marks.marks.len() == 1);
        marks.forget(HOST);
        assert_eq!(marks.at(HOST), None);
    }
}
