//! The view Run: what Run and Debug says before there is a configuration.
use super::*;
use empty_view::Item;
use launcher::INSTALL;

/// Its place among the lists of Run and Debug that can be closed.
pub(in crate::workbench) const SECTION: usize = 6;
pub(in crate::workbench) const VIEW: &str = "workbench.debug.welcome";

/// What the window knows about the next start.
struct Facts<'a> {
    has_host: bool,
    has_folder: bool,
    /// Languages of the debuggers that are on. None are on without any.
    debuggers: Option<&'a [String]>,
    /// The language of the active editor.
    language: Option<&'a str>,
    /// The keys that start a program.
    keys: String,
}

fn contents(facts: &Facts) -> Vec<Item> {
    const GROUP: &str = "4_debug";
    if !facts.has_host {
        return vec![Item::own(
            GROUP,
            1.,
            &[("Load Debugger Extension…", "load")],
        )];
    }
    let Some(languages) = facts.debuggers else {
        return vec![Item::sentence(
            GROUP,
            5.,
            &[
                (
                    "All debug extensions are disabled. Enable a debug extension or ",
                    "",
                ),
                ("install a new one", INSTALL),
                (" from the Marketplace.", ""),
            ],
        )];
    };
    let run = match facts.keys.is_empty() {
        true => "Run and Debug".to_owned(),
        false => format!("Run and Debug ({})", facts.keys),
    };
    // Extensions can put more buttons right after this one.
    let mut items = vec![Item::own(GROUP, 1., &[(&run, "debug.start")])];
    let fits = |language| languages.iter().any(|other| other == language);
    if !facts.language.is_some_and(fits) {
        let line = [
            ("Open a file", "open"),
            (" which can be debugged or run.", ""),
        ];
        items.push(Item::sentence("2_open", 5., &line));
    }
    let line = match facts.has_folder {
        true => vec![
            ("To customize Run and Debug ", ""),
            ("create a launch.json file", "debug.configure"),
            (".", ""),
        ],
        false => vec![
            ("To customize Run and Debug, ", ""),
            ("open a folder", "folder"),
            (" and create a launch.json file.", ""),
        ],
    };
    items.push(Item::sentence(GROUP, 5., &line));
    items
}

impl Debugger {
    /// Nothing runs, and there is no configuration to choose. The title has
    /// a list with them otherwise.
    pub(in crate::workbench) fn shows_welcome(&self) -> bool {
        self.status == Status::Idle && !self.has_launcher(false)
    }
}

impl Workbench {
    pub(in crate::workbench) fn debug_welcome(&self, cx: &App) -> Vec<Item> {
        let tab = self.tabs.get(self.active);
        let command = COMMANDS.iter().find(|command| command.0 == "debug.start");
        let keys = command.map_or("", |command| command.2);
        // Before the extensions are there, nobody knows what they can run.
        let unknown = self.debug.languages.is_none().then_some(&[][..]);
        contents(&Facts {
            has_host: self.host.is_some(),
            has_folder: self.has_folder(),
            debuggers: self.debug.debuggers.as_deref().or(unknown),
            language: match tab {
                Some(Tab::Virtual(doc)) => Some(doc.language.as_str()),
                Some(tab) => tab.source_text().map(Document::language),
                None => None,
            },
            keys: self.palette_shortcut("debug.start", keys, cx),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::StatusPart;

    fn texts(facts: &Facts) -> Vec<String> {
        let mut own = contents(facts);
        own.sort_by(|a, b| a.place().partial_cmp(&b.place()).unwrap());
        let text = |part: &StatusPart| match part {
            StatusPart::Text { text } => text.clone(),
            StatusPart::Icon { .. } => unreachable!(),
        };
        let lines = own.iter().flat_map(|item| &item.lines);
        let nodes = lines.map(|line| line.nodes.iter().flat_map(|node| &node.parts));
        nodes.map(|parts| parts.map(text).collect()).collect()
    }

    #[test]
    fn the_view_says_what_is_missing_for_a_start() {
        let javascript = ["javascript".to_owned()];
        let mut facts = Facts {
            has_host: true,
            has_folder: true,
            debuggers: Some(&javascript),
            language: Some("javascript"),
            keys: "F5".into(),
        };
        let button = "Run and Debug (F5)";
        let customize = "To customize Run and Debug create a launch.json file.";
        assert_eq!(texts(&facts), [button, customize]);
        facts.language = Some("markdown");
        facts.has_folder = false;
        facts.keys.clear();
        assert_eq!(
            texts(&facts),
            [
                "Open a file which can be debugged or run.",
                "Run and Debug",
                "To customize Run and Debug, open a folder and create a launch.json file."
            ]
        );
        facts.debuggers = None;
        assert!(texts(&facts)[0].starts_with("All debug extensions are disabled."));
        facts.has_host = false;
        assert_eq!(texts(&facts), ["Load Debugger Extension…"]);
    }

    #[test]
    fn a_configuration_takes_its_place() {
        let mut debug = Debugger::default();
        assert!(debug.shows_welcome());
        debug.status = Status::Running;
        assert!(!debug.shows_welcome());
        debug.status = Status::Idle;
        debug.launch = serde_json::from_value(json!({"name": "App"})).unwrap();
        debug.can_launch = true;
        assert!(!debug.shows_welcome());
        // launch.json has a mistake now.
        debug.can_launch = false;
        assert!(debug.shows_welcome());
    }
}
