//! All options of a start, and the help about them. The names, the groups and
//! the words are those of VS Code where both have an option.

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Takes {
    Nothing,
    Text,
    Texts,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Group {
    Options,
    Extensions,
    Troubleshooting,
}

use Group::{Extensions, Options, Troubleshooting};
use Takes::{Nothing, Text, Texts};

pub(super) struct Opt {
    pub name: &'static str,
    pub short: &'static str,
    pub takes: Takes,
    /// Whether it means something without a value.
    pub empty: bool,
    /// The name that it had before.
    pub old: &'static str,
    /// Without a group the help doesn't have it.
    group: Option<Group>,
    values: &'static str,
    help: &'static str,
    /// Why it does nothing here, for an option of VS Code.
    pub idle: &'static str,
}

const fn opt(name: &'static str, short: &'static str, takes: Takes) -> Opt {
    Opt {
        name,
        short,
        takes,
        empty: false,
        old: "",
        group: None,
        values: "",
        help: "",
        idle: "",
    }
}

const fn idle(name: &'static str, takes: Takes, why: &'static str) -> Opt {
    let mut opt = opt(name, "", takes);
    opt.idle = why;
    opt.empty = true;
    opt
}

impl Opt {
    const fn or_empty(mut self) -> Self {
        self.empty = true;
        self
    }

    const fn once(mut self, old: &'static str) -> Self {
        self.old = old;
        self
    }

    const fn is(mut self, group: Group, values: &'static str, help: &'static str) -> Self {
        self.group = Some(group);
        self.values = values;
        self.help = help;
        self
    }

    pub fn named(name: &str) -> Option<&'static Self> {
        OPTIONS.iter().find(|opt| opt.name == name)
    }

    pub fn once_named(name: &str) -> Option<&'static Self> {
        OPTIONS
            .iter()
            .find(|opt| opt.old == name && !name.is_empty())
    }

    pub fn letter(letter: char) -> Option<&'static Self> {
        OPTIONS.iter().find(|opt| opt.short.contains(letter))
    }

    fn usage(&self) -> String {
        let mut text = String::new();
        if let Some(letter) = self.short.chars().next() {
            text = format!("-{letter} ");
        }
        text += "--";
        text += self.name;
        if !self.values.is_empty() {
            text += " ";
            text += self.values;
        }
        text
    }
}

const SENDS_NOTHING: &str = "Code GPUI sends no usage data.";
const NO_CHROMIUM: &str = "It is for Chromium, which Code GPUI doesn't have.";
const NO_AGENTS: &str = "Code GPUI has no agents and no chat.";

pub(super) const OPTIONS: &[Opt] = &[
    opt("diff", "d", Nothing).is(Options, "<file> <file>", "Compare two files with each other."),
    opt("merge", "m", Nothing).is(
        Options,
        "<path1> <path2> <base> <result>",
        "Perform a three-way merge by providing paths for two modified versions of a file, the common origin of both modified versions and the output file to save merge results.",
    ),
    opt("add", "a", Nothing).is(Options, "<folder>", "Add folder(s) to the last active window."),
    opt("remove", "", Nothing).is(
        Options,
        "<folder>",
        "Remove folder(s) from the last active window.",
    ),
    opt("goto", "g", Nothing).is(
        Options,
        "<file:line[:character]>",
        "Open a file at the path on the specified line and character position.",
    ),
    opt("new-window", "n", Nothing).is(Options, "", "Force to open a new window."),
    opt("reuse-window", "r", Nothing).is(
        Options,
        "",
        "Force to open a file or folder in an already opened window.",
    ),
    opt("wait", "w", Nothing).is(
        Options,
        "",
        "Wait for the files to be closed before returning.",
    ),
    opt("locale", "", Text).is(
        Options,
        "<locale>",
        "The locale to use (e.g. en-US or zh-TW).",
    ),
    opt("user-data-dir", "", Text).is(
        Options,
        "<dir>",
        "Specifies the directory that user data is kept in. Can be used to open multiple distinct instances of Code GPUI.",
    ),
    opt("profile", "", Text).is(
        Options,
        "<profileName>",
        "Opens the provided folder or workspace with the given profile and associates the profile with the workspace. If the profile does not exist, a new empty one is created.",
    ),
    opt("profile-temp", "", Nothing).is(
        Options,
        "",
        "Use a new profile that goes away with its window.",
    ),
    opt("help", "h", Nothing).is(Options, "", "Print usage."),
    opt("folder-uri", "", Texts),
    opt("file-uri", "", Texts),
    opt("remote", "", Text),
    opt("extensions-dir", "", Text)
        .is(Extensions, "<dir>", "Set the root path for extensions.")
        .once("extensionHomePath"),
    opt("list-extensions", "", Nothing).is(Extensions, "", "List the installed extensions."),
    opt("show-versions", "", Nothing).is(
        Extensions,
        "",
        "Show versions of installed extensions, when using --list-extensions.",
    ),
    opt("category", "", Text).or_empty().is(
        Extensions,
        "<category>",
        "Filters installed extensions by provided category, when using --list-extensions.",
    ),
    opt("install-extension", "", Texts).is(
        Extensions,
        "<ext-id | path>",
        "Installs or updates an extension. The argument is either an extension id or a path to a VSIX. The identifier of an extension is 'publisher.name'. Use '--force' argument to update to latest version. To install a specific version provide '@version'. For example: 'vscode.csharp@1.2.3'.",
    ),
    opt("pre-release", "", Nothing).is(
        Extensions,
        "",
        "Installs the pre-release version of the extension, when using --install-extension",
    ),
    opt("force", "", Nothing),
    opt("uninstall-extension", "", Texts).is(Extensions, "<ext-id>", "Uninstalls an extension."),
    opt("update-extensions", "", Nothing).is(Extensions, "", "Update the installed extensions."),
    opt("locate-extension", "", Texts),
    opt("extension", "", Texts).is(
        Extensions,
        "<folder | path>",
        "Loads a trusted extension from its folder or a VSIX until the window closes.",
    ),
    // The capital letter is from the first versions of this app.
    opt("version", "vV", Nothing).is(Troubleshooting, "", "Print version."),
    opt("verbose", "", Nothing).is(
        Troubleshooting,
        "",
        "Print verbose output (implies --wait).",
    ),
    opt("log", "", Texts).is(
        Troubleshooting,
        "<level>",
        "Log level to use. Default is 'info'. Allowed values are 'critical', 'error', 'warn', 'info', 'debug', 'trace', 'off'. You can also configure the log level of an extension by passing extension id and log level in the following format: 'publisher.name:logLevel'. For example: 'vscode.csharp:trace'. Can receive one or more such entries.",
    ),
    opt("status", "s", Nothing).is(
        Troubleshooting,
        "",
        "Print process usage and diagnostics information.",
    ),
    opt("disable-extensions", "", Nothing)
        .is(
            Troubleshooting,
            "",
            "Disable all installed extensions. This option is not persisted and is effective only when the command opens a new window.",
        )
        .once("disableExtensions"),
    opt("disable-extension", "", Texts).is(
        Troubleshooting,
        "<ext-id>",
        "Disable the provided extension. This option is not persisted and is effective only when the command opens a new window.",
    ),
    opt("inspect-extensions", "", Text)
        .or_empty()
        .is(
            Troubleshooting,
            "<port>",
            "Allow debugging and profiling of extensions. Check the output of the window for the address.",
        )
        .once("debugPluginHost"),
    opt("inspect-brk-extensions", "", Text)
        .or_empty()
        .is(
            Troubleshooting,
            "<port>",
            "Allow debugging and profiling of extensions with the extension host being paused after start. Check the output of the window for the address.",
        )
        .once("debugBrkPluginHost"),
    opt("locate-shell-integration-path", "", Text).is(
        Troubleshooting,
        "<shell>",
        "Print the path to a terminal shell integration script. Allowed values are 'bash', 'pwsh', 'zsh' or 'fish'.",
    ),
    opt("transient", "", Nothing).is(
        Troubleshooting,
        "",
        "Run with temporary data and extension directories, as if launched for the first time.",
    ),
    opt("skip-welcome", "", Nothing),
    opt("skip-add-to-recently-opened", "", Nothing),
    opt("disable-workspace-trust", "", Nothing),
    opt("disable-updates", "", Nothing),
    opt("extensionDevelopmentPath", "", Texts),
    opt("extensionTestsPath", "", Text),
    // The debugger of VS Code names its session so. Here it says that one is there.
    opt("debugId", "", Text),
    opt("open-url", "", Nothing),
    // "New Window" in the Jump List of Windows.
    opt(crate::workbench::launcher::OPTION, "", Text),
    idle(
        "skip-release-notes",
        Nothing,
        "Release notes only open when you ask for them.",
    ),
    idle(
        "enable-proposed-api",
        Texts,
        "Extensions can always use the proposals that they name.",
    ),
    idle(
        "extensionDevelopmentKind",
        Texts,
        "Each extension runs where its manifest says.",
    ),
    idle("sync", Text, "Code GPUI has no Settings Sync."),
    idle("telemetry", Nothing, SENDS_NOTHING),
    idle("disable-telemetry", Nothing, SENDS_NOTHING),
    idle("telemetry-level", Text, SENDS_NOTHING),
    idle("disable-crash-reporter", Nothing, "Code GPUI sends no crash reports."),
    idle("crash-reporter-directory", Text, "Code GPUI writes no crash reports."),
    idle("disable-experiments", Nothing, "Code GPUI has no experiments."),
    idle("agents", Nothing, NO_AGENTS),
    idle("add-mcp", Texts, NO_AGENTS),
    idle("agent-plugins-dir", Text, NO_AGENTS),
    idle("agents-user-data-dir", Text, NO_AGENTS),
    idle("agents-extensions-dir", Text, NO_AGENTS),
    idle("skip-sessions-welcome", Nothing, NO_AGENTS),
    idle("disable-gpu", Nothing, NO_CHROMIUM),
    idle("disable-gpu-sandbox", Nothing, NO_CHROMIUM),
    idle("disable-lcd-text", Nothing, NO_CHROMIUM),
    idle("disable-chromium-sandbox", Nothing, NO_CHROMIUM),
    idle("no-sandbox", Nothing, NO_CHROMIUM),
    idle("disable-dev-shm-usage", Nothing, NO_CHROMIUM),
    idle("force-device-scale-factor", Text, NO_CHROMIUM),
    idle("ozone-platform", Text, NO_CHROMIUM),
    #[cfg(target_os = "linux")]
    opt("password-store", "", Text),
    #[cfg(not(target_os = "linux"))]
    idle("password-store", Text, "It is for Linux."),
    idle("no-cached-data", Nothing, NO_CHROMIUM),
    idle("prof-startup", Nothing, "Developer: Startup Performance shows how long a start takes."),
    idle("do-not-sync", Nothing, "Code GPUI has no Settings Sync."),
];

/// Words that start another program of VS Code when they come first.
pub(super) fn subcommand(word: &str) -> Option<&'static str> {
    Some(match word {
        "chat" | "agent" => NO_AGENTS,
        "tunnel" => "Code GPUI can't be reached from other computers.",
        "serve-web" => "Code GPUI doesn't run in a browser.",
        _ => return None,
    })
}

/// Lines of at most so many columns.
fn wrap(text: &str, columns: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split(' ') {
        let line = lines.last_mut().expect("a line");
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > columns {
            lines.push(word.to_owned());
            continue;
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    lines
}

fn list(group: Group, columns: usize) -> String {
    let all = || OPTIONS.iter().filter(|opt| opt.group == Some(group));
    let left = all().map(|opt| opt.usage().len()).max().unwrap_or(0) + 3;
    let mut text = String::new();
    for opt in all() {
        let usage = opt.usage();
        // A narrow terminal has no room for two columns.
        if columns < left + 25 {
            text += &format!("  {usage}\n      {}\n", opt.help);
            continue;
        }
        let lines = wrap(opt.help, columns - left - 1);
        text += &format!("  {usage:width$}{}\n", lines[0], width = left - 2);
        for line in &lines[1..] {
            text += &format!("{:left$}{line}\n", "");
        }
    }
    text
}

/// How to use standard input.
pub(super) fn stdin_hint() -> String {
    let example = match cfg!(windows) {
        true => "echo Hello World | code-gpui -",
        false => "ps aux | grep code | code-gpui -",
    };
    format!("To read from stdin, append '-' (e.g. '{example}')")
}

pub(super) fn help(columns: usize) -> String {
    format!(
        "Code GPUI {}\n\nUsage: code-gpui [options] [paths...]\n\n{}\n\nOptions\n{}\nExtensions Management\n{}\nTroubleshooting\n{}\nExtensions run as your user. Only load trusted code in trusted workspaces.",
        env!("CARGO_PKG_VERSION"),
        stdin_hint(),
        list(Options, columns),
        list(Extensions, columns),
        list(Troubleshooting, columns),
    )
}
