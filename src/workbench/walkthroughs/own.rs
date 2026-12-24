//! The walkthroughs of Code GPUI itself. They also work without extensions.
use super::*;

/// The walkthrough for people who use a screen reader or only the keyboard.
pub(in crate::workbench) const ACCESSIBLE: &str = "SetupAccessibility";
/// The one with layouts for notebooks, which needs a setting.
pub(in crate::workbench) const NOTEBOOKS: &str = "notebooks";

type Keys = &'static [(&'static str, &'static str)];

struct Text {
    id: &'static str,
    title: &'static str,
    /// Lines with links as in Markdown. A line with only a link is a button.
    text: &'static str,
    keys: Keys,
    folder: Option<bool>,
}

const fn step(id: &'static str, title: &'static str, text: &'static str, keys: Keys) -> Text {
    let folder = None;
    Text {
        id,
        title,
        text,
        keys,
        folder,
    }
}

const SETUP: &[Text] = &[
    step(
        "theme",
        "Choose your colors",
        "A theme gives colors to the whole window and to your code. More of them come with extensions.
[Choose Color Theme](command:workbench.action.selectTheme)",
        &[
            ("workbench.action.selectTheme", "Choose the colors"),
            (
                "workbench.action.selectIconTheme",
                "Choose the icons of files",
            ),
            (
                "workbench.action.selectProductIconTheme",
                "Choose the icons of buttons",
            ),
        ],
    ),
    step(
        "languages",
        "Add your languages",
        "Many languages have colors from the start. Extensions add suggestions, checks and debuggers.
[Browse Extensions](command:workbench.view.extensions)",
        &[
            ("workbench.view.extensions", "Show the extensions"),
            (
                "workbench.action.editor.changeLanguageMode",
                "Change the language of a file",
            ),
        ],
    ),
    step(
        "settings",
        "Set things up as you like",
        "Each setting has a description, and you can search for all of them. The same settings are also in a [text file](command:workbench.action.openSettingsJson).
[Open Settings](command:workbench.action.openSettings)",
        &[
            ("workbench.action.openSettings", "Open the settings"),
            (
                "workbench.action.openGlobalKeybindings",
                "Change keyboard shortcuts",
            ),
        ],
    ),
    step(
        "commands",
        "Find every command by its name",
        "The Command Palette lists everything that Code GPUI can do, with its keyboard shortcut. Type a part of the name.
[Show All Commands](command:workbench.action.showCommands)",
        &[
            ("workbench.action.showCommands", "Show all commands"),
            ("workbench.action.quickOpen", "Go to a file"),
            ("workbench.action.gotoLine", "Go to a line"),
            ("workbench.action.gotoSymbol", "Go to a symbol in the file"),
        ],
    ),
    Text {
        folder: Some(false),
        ..step(
            "folder",
            "Open your code",
            "Open the folder of a project to see its files, search in them and use Git.
[Open Folder](command:workbench.action.files.openFolder)
Or get a copy of a project from elsewhere: [clone a repository](command:git.clone).",
            &[
                ("workbench.action.files.openFolder", "Open a folder"),
                ("workbench.action.openRecent", "Open something again"),
                ("workbench.action.files.newUntitledFile", "Start a new file"),
            ],
        )
    },
    Text {
        folder: Some(true),
        ..step(
            "file",
            "Jump to a file",
            "Type a few letters of a name to open a file of your project, without a look at the folders.
[Go to File](command:workbench.action.quickOpen)",
            &[
                ("workbench.action.quickOpen", "Go to a file"),
                ("workbench.view.explorer", "Show the folders"),
                ("workbench.action.findInFiles", "Find in all files"),
            ],
        )
    },
];

const BEGINNER: &[Text] = &[
    step(
        "playground",
        "Try the editor",
        "The playground has short pieces of code to practice on. Nothing in it is saved.
[Open the Playground](command:workbench.action.showInteractivePlayground)",
        &[
            (
                "editor.action.addSelectionToNextFindMatch",
                "Also select the next one like this",
            ),
            ("editor.action.moveLinesDownAction", "Move lines down"),
            ("editor.action.commentLine", "Make lines a comment"),
        ],
    ),
    step(
        "terminal",
        "Use the terminal",
        "Run programs below your code. Errors that they print with a file and a line are links.
[Show the Terminal](command:workbench.action.terminal.toggleTerminal)",
        &[
            (
                "workbench.action.terminal.toggleTerminal",
                "Show or hide the terminal",
            ),
            ("workbench.action.terminal.new", "Open one more terminal"),
        ],
    ),
    step(
        "debug",
        "Watch your code run",
        "Stop at a line, look at the values there and go on step by step.
[Show Run and Debug](command:workbench.view.debug)",
        &[
            ("workbench.view.debug", "Show Run and Debug"),
            ("workbench.action.debug.start", "Start"),
            ("editor.debug.action.toggleBreakpoint", "Stop at this line"),
            ("workbench.action.debug.stepOver", "Go to the next line"),
        ],
    ),
    step(
        "git",
        "Keep your changes with Git",
        "See what you changed, commit it and share it, without leaving the window.
[Show Source Control](command:workbench.view.scm)",
        &[("workbench.view.scm", "Show Source Control")],
    ),
    step(
        "tasks",
        "Let tasks do the work",
        "Build and test with one command. Code GPUI finds the scripts of many projects by itself.
[Run a Task](command:workbench.action.tasks.runTask)",
        &[
            ("workbench.action.tasks.build", "Build"),
            ("workbench.action.tasks.runTask", "Run any task"),
        ],
    ),
    step(
        "split",
        "See files side by side",
        "Split the editor, or drag a tab to an edge.
[Split the Editor](command:workbench.action.splitEditor)",
        &[
            ("workbench.action.splitEditor", "Split the editor"),
            ("workbench.action.toggleZenMode", "Show only the editor"),
        ],
    ),
    step(
        "shortcuts",
        "Learn the shortcuts",
        "Look up what a key does, and give your own keys to the commands you use a lot.
[Open Keyboard Shortcuts](command:workbench.action.openGlobalKeybindings)",
        &[(
            "workbench.action.openGlobalKeybindings",
            "Open the keyboard shortcuts",
        )],
    ),
];

const ACCESS: &[Text] = &[
    step(
        "help",
        "Ask for help where you are",
        "Each part of the window has a help with its commands and keys. Press the key while you are in that part.",
        &[
            ("editor.action.accessibilityHelp", "Open the help"),
            ("workbench.action.showCommands", "Show all commands"),
        ],
    ),
    step(
        "view",
        "Read things line by line",
        "The Accessible View shows a hover, a notification or the output of a terminal as plain text. Go through it with the arrow keys.",
        &[("editor.action.accessibleView", "Open the Accessible View")],
    ),
    step(
        "sounds",
        "Listen for what happens",
        "Sounds and announcements tell about errors, breakpoints and tasks. Hear them all and choose the ones you want.
[List Signal Sounds](command:signals.sounds.help)
[List Signal Announcements](command:accessibility.announcement.help)",
        &[],
    ),
    step(
        "keyboard",
        "Move without a mouse",
        "Every part of the window has a key that takes you there.",
        &[
            ("workbench.action.focusNextPart", "Go to the next part"),
            (
                "workbench.action.focusPreviousPart",
                "Go to the previous part",
            ),
            (
                "editor.action.toggleTabFocusMode",
                "Let Tab leave the editor",
            ),
            ("editor.action.showHover", "Show the hover at the cursor"),
            ("editor.action.marker.next", "Go to the next problem"),
        ],
    ),
    step(
        "folding",
        "Hide what you don't need",
        "Fold a part of the code to pass over it, and open it again later.",
        &[
            ("editor.toggleFold", "Fold or unfold"),
            ("editor.foldAll", "Fold everything"),
            ("editor.unfoldAll", "Unfold everything"),
        ],
    ),
    step(
        "settings",
        "Change how it works",
        "These settings are about screen readers, sounds, contrast and motion.
[Open Accessibility Settings](command:workbench.action.openAccessibilitySettings)",
        &[],
    ),
];

const LAYOUTS: &[Text] = &[step(
    "notebookProfile",
    "Select the layout for your notebooks",
    "Get notebooks to feel just the way you prefer. A layout changes several settings, and you can change each of them again.
[Default](command:notebook.setProfile?%7B%22profile%22%3A%22default%22%7D)
Buttons for new cells are in the toolbar and between the cells. Those of a cell are at its right.
[Jupyter](command:notebook.setProfile?%7B%22profile%22%3A%22jupyter%22%7D)
Buttons for new cells are only in the toolbar. Those of a cell are at its left.
[Colab](command:notebook.setProfile?%7B%22profile%22%3A%22colab%22%7D)
There is no toolbar, and the selected cell has a frame.",
    &[],
)];

pub(super) fn guides() -> Vec<Guide> {
    [
        (
            "Setup",
            "Get Started with Code GPUI",
            "Choose how the window looks, learn the most important keys and start to write code",
            SETUP,
        ),
        (
            "Beginner",
            "Learn the Fundamentals",
            "What you need every day, in short steps",
            BEGINNER,
        ),
        (
            ACCESSIBLE,
            "Get Started with Accessibility Features",
            "Use Code GPUI with a screen reader, with sounds or only with the keyboard",
            ACCESS,
        ),
        (
            NOTEBOOKS,
            "Customize Notebooks",
            "Choose how notebooks look",
            LAYOUTS,
        ),
    ]
    .map(|(id, title, description, steps)| Guide {
        id: id.into(),
        title: title.into(),
        description: lines(description),
        source: "Code GPUI".into(),
        steps: steps.iter().map(|text| text.step(id)).collect(),
        ..Default::default()
    })
    .into()
}

impl Text {
    fn step(&self, guide: &str) -> Step {
        let id = format!("{guide}#{}", self.id);
        let lines = lines(self.text);
        let buttons = lines.iter().filter(|line| line.button);
        let commands = buttons.filter_map(|line| line.nodes[0].href.as_deref());
        let commands = commands.filter_map(|href| href.strip_prefix("command:"));
        let commands = commands.map(|href| href.split('?').next().unwrap_or_default());
        let mut events: Vec<_> = commands.map(|id| format!("onCommand:{id}")).collect();
        if events.is_empty() {
            events.push(format!("stepSelected:{id}"));
        }
        Step {
            id,
            title: self.title.into(),
            lines,
            media: (!self.keys.is_empty()).then_some(Media::Keys(self.keys)),
            events,
            folder: self.folder,
            met: false,
        }
    }
}

/// The lines of an own text, with their links and with code between ``.
pub(in crate::workbench) fn lines(text: &str) -> Vec<Line> {
    let node = |text: &str, href: Option<&str>| Node {
        parts: vec![StatusPart::Text { text: text.into() }],
        href: href.map(Into::into),
        ..Default::default()
    };
    let plain = |text: &str| {
        let parts = text.split('`').enumerate();
        let parts = parts.filter(|(_, part)| !part.is_empty());
        let nodes = parts.map(|(ix, part)| Node {
            look: (ix % 2 == 1).then_some(Look::Code),
            ..node(part, None)
        });
        nodes.collect::<Vec<_>>()
    };
    let line = |mut rest: &str| {
        let mut nodes = Vec::new();
        while let Some((before, after)) = rest.split_once('[')
            && let Some((label, after)) = after.split_once("](")
            && let Some((href, after)) = after.split_once(')')
        {
            nodes.extend(plain(before));
            nodes.push(node(label, Some(href)));
            rest = after;
        }
        nodes.extend(plain(rest));
        let button = nodes.len() == 1 && nodes[0].href.is_some();
        Line { button, nodes }
    };
    text.lines().map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::menus::user::canonical;

    #[test]
    fn texts_become_lines_with_links() {
        let found = lines("Open [this](command:a) now.\n[Go](command:b)");
        let nodes = |line: &Line| {
            let nodes = line.nodes.iter().map(|node| {
                let StatusPart::Text { text } = &node.parts[0] else {
                    unreachable!()
                };
                (text.clone(), node.href.clone())
            });
            nodes.collect::<Vec<_>>()
        };
        assert_eq!(
            nodes(&found[0]),
            [
                ("Open ".into(), None),
                ("this".into(), Some("command:a".into())),
                (" now.".into(), None)
            ]
        );
        assert!(!found[0].button && found[1].button);
        assert_eq!(nodes(&found[1]), [("Go".into(), Some("command:b".into()))]);
    }

    #[test]
    fn every_command_of_the_own_walkthroughs_exists() {
        let known = |id: &str| COMMANDS.iter().any(|entry| entry.0 == canonical(id));
        for guide in guides() {
            assert!(guide.steps.len() > 3 || guide.id == NOTEBOOKS);
            for step in &guide.steps {
                let links = step.lines.iter().flat_map(|line| &line.nodes);
                for link in links.filter_map(|node| node.href.as_deref()) {
                    let id = link.strip_prefix("command:").unwrap();
                    let id = id.split('?').next().unwrap();
                    assert!(known(id), "{id}");
                }
                if let Some(Media::Keys(keys)) = step.media {
                    for (id, _) in keys {
                        assert!(known(id), "{id}");
                    }
                }
                assert!(!step.events.is_empty());
            }
        }
    }
}
