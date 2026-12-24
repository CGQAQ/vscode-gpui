//! A break from inline suggestions, and the commands for their settings.
use super::*;
use std::time::Instant;

const SNOOZE: &str = "editor.action.inlineSuggest.snooze";
pub const RESUME: &str = "editor.action.inlineSuggest.cancelSnooze";
const TOOLBAR: &str = "editor.action.inlineSuggest.toggleAlwaysShowToolbar";
pub const COMMANDS: [(&str, &str, &str); 4] = [
    (SNOOZE, "Snooze Inline Suggestions", ""),
    (RESUME, "Cancel Snooze Inline Suggestions", ""),
    (TOOLBAR, "Toggle Always Show Inline Suggestion Toolbar", ""),
    (
        edits::TOGGLE,
        "Toggle Inline Suggestions Show Collapsed",
        "",
    ),
];
const TOOLBAR_KEY: &str = "editor.inlineSuggest.showToolbar";
const SNIPPET_KEY: &str = "editor.inlineSuggest.suppressInSnippetMode";
const USUAL: f64 = 5.;

pub fn handles(id: &str) -> bool {
    COMMANDS.iter().any(|command| command.0 == id)
}

#[derive(Default)]
pub struct Snooze {
    until: Option<Instant>,
    /// The minutes of the last break.
    last: Option<f64>,
}

impl Snooze {
    pub fn is_on(&self) -> bool {
        self.until.is_some_and(|until| Instant::now() < until)
    }

    /// False if this is no time to wait for.
    fn start(&mut self, minutes: f64) -> bool {
        let time = Duration::try_from_secs_f64(minutes * 60.).ok();
        let until = time
            .filter(|time| !time.is_zero())
            .and_then(|time| Instant::now().checked_add(time));
        if until.is_some() {
            self.until = until;
            self.last = Some(minutes);
        }
        until.is_some()
    }
}

/// How long the break is.
pub enum Menu {
    Times {
        times: Vec<f64>,
        last: f64,
    },
    /// Typed by the user.
    Own,
}

impl Menu {
    fn new(last: f64) -> Self {
        let mut times = vec![1., 5., 10., 15., 30., 60.];
        if !times.contains(&last) {
            times.push(last);
            times.sort_by(f64::total_cmp);
        }
        Self::Times { times, last }
    }

    pub fn prompt(&self) -> &'static str {
        match self {
            Self::Times { .. } => "Select snooze duration for Inline Suggestions",
            Self::Own => "Duration in minutes (e.g. 90)",
        }
    }

    /// The last break, which Enter takes again.
    pub fn current(&self) -> Option<usize> {
        match self {
            Self::Times { times, last } => times.iter().position(|time| time == last),
            Self::Own => None,
        }
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        let Self::Times { times, .. } = self else {
            return;
        };
        for (index, time) in times.iter().enumerate() {
            let unit = if *time == 1. { "minute" } else { "minutes" };
            add(index, &format!("{time} {unit}"), "");
        }
        add(times.len(), "Custom...", "");
    }

    pub fn submit(
        self,
        item: Option<usize>,
        query: &str,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        match self {
            Self::Times { times, .. } => match item {
                Some(index) if index == times.len() => {
                    app.pick(Picker::Snooze(Self::Own), w, cx);
                }
                Some(index) => app.snooze_inline(times[index], cx),
                None => {}
            },
            Self::Own => app.snooze_inline(query.trim().parse().unwrap_or(0.), cx),
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn inline_command(
        &mut self,
        id: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            SNOOZE => match arg.as_f64().filter(|minutes| *minutes != 0.) {
                Some(minutes) => self.snooze_inline(minutes, cx),
                None => {
                    let last = self.inline.snooze.last.unwrap_or(USUAL);
                    self.pick(Picker::Snooze(Menu::new(last)), w, cx);
                }
            },
            RESUME => self.inline.snooze.until = None,
            edits::TOGGLE => self.toggle_inline(edits::COLLAPSED, |value| json!(value != true), cx),
            _ => {
                let next = |value: &Value| match value == "always" {
                    true => json!("onHover"),
                    false => json!("always"),
                };
                self.toggle_inline(TOOLBAR_KEY, next, cx);
            }
        }
    }

    fn snooze_inline(&mut self, minutes: f64, cx: &mut Context<Self>) {
        if self.inline.snooze.start(minutes) {
            self.cancel_inline(false, cx);
        } else {
            self.message("error", "Please enter a positive number of minutes.", cx);
        }
    }

    fn toggle_inline(&mut self, key: &str, next: fn(&Value) -> Value, cx: &mut Context<Self>) {
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        let (path, language) = doc.map_or((None, ""), |doc| (doc.path.as_deref(), doc.language()));
        let value = next(self.settings.at(path, key, language));
        if let Err(error) = self.write_preference(false, key, value, cx) {
            let text = format!("Could not change {key}. {error:#}");
            self.message("error", text, cx);
        }
    }

    pub(in crate::workbench) fn snoozes_inline(&self) -> bool {
        self.inline.snooze.is_on()
    }

    /// Whether a field of a snippet, if there is one, can have a suggestion.
    pub(in crate::workbench) fn inline_in_snippet(&self, doc: &Document) -> bool {
        doc.snippet.is_none()
            || self
                .settings
                .at(doc.path.as_deref(), SNIPPET_KEY, doc.language())
                == false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(menu: &Menu) -> Vec<String> {
        let mut titles = vec![];
        menu.choices(|_, title, _| titles.push(title.to_owned()));
        titles
    }

    #[test]
    fn the_last_break_is_selected() {
        let menu = Menu::new(5.);
        let usual = titles(&menu);
        assert_eq!(usual[..3], ["1 minute", "5 minutes", "10 minutes"]);
        assert_eq!(usual.last().unwrap(), "Custom...");
        assert_eq!((usual.len(), menu.current()), (7, Some(1)));
        let menu = Menu::new(2.5);
        let own = titles(&menu);
        assert_eq!(own[..3], ["1 minute", "2.5 minutes", "5 minutes"]);
        assert_eq!((own.len(), menu.current()), (8, Some(1)));
        assert!(titles(&Menu::Own).is_empty());
    }

    #[test]
    fn a_break_needs_a_time_and_ends() {
        let mut snooze = Snooze::default();
        for wrong in [0., -1., f64::NAN, f64::INFINITY, 1e300] {
            assert!(!snooze.start(wrong), "{wrong}");
        }
        assert!(!snooze.is_on() && snooze.last.is_none());
        assert!(snooze.start(90.) && snooze.is_on());
        assert_eq!(snooze.last, Some(90.));
        // A shorter one takes its place.
        assert!(snooze.start(0.0001));
        std::thread::sleep(Duration::from_millis(20));
        assert!(!snooze.is_on());
    }
}
