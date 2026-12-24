//! Terminal programs outside of this one.
use std::{collections::BTreeMap, path::Path, process::Command};

/// A program with everything it needs, as a debugger asked for it.
pub(in crate::workbench) struct Run<'a> {
    pub program: &'a Path,
    pub args: &'a [String],
    pub folder: &'a Path,
    pub env: &'a BTreeMap<String, Option<String>>,
}

pub(in crate::workbench) struct Shell {
    pub program: String,
}

impl Shell {
    pub const SETTING: &'static str = if cfg!(windows) {
        "terminal.external.windowsExec"
    } else if cfg!(target_os = "macos") {
        "terminal.external.osxExec"
    } else {
        "terminal.external.linuxExec"
    };

    pub fn new(setting: Option<&str>) -> Self {
        let named = setting.map(str::trim).filter(|named| !named.is_empty());
        Self {
            program: named.map_or_else(usual, str::to_owned),
        }
    }

    /// The name of the program alone, in small letters.
    fn name(&self) -> String {
        let name = Path::new(&self.program).file_stem().unwrap_or_default();
        name.to_string_lossy().to_lowercase()
    }

    pub fn is_windows_terminal(&self) -> bool {
        cfg!(windows) && self.name() == "wt"
    }

    /// A window for commands in the folder.
    pub fn command(&self, folder: &Path) -> Command {
        let mut command;
        #[cfg(target_os = "macos")]
        {
            command = Command::new("/usr/bin/open");
            command.arg("-a").arg(&self.program).arg(folder);
        }
        #[cfg(not(target_os = "macos"))]
        {
            command = Command::new(&self.program);
            command.current_dir(folder);
        }
        #[cfg(windows)]
        {
            window(&mut command);
            match self.name().as_str() {
                // These don't start in their working directory.
                "wt" => drop(command.args(["-d", "."])),
                "cmder" => drop(command.arg(folder)),
                _ => {}
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        if self.name() == "ghostty" {
            command.arg(working_directory(folder));
        }
        command.envs(crate::shell_env::vars());
        command
    }

    /// A window for one program, which stays when the program is done.
    pub fn run(&self, run: &Run) -> std::io::Result<Command> {
        let mut command = self.window_for(run)?;
        command
            .current_dir(run.folder)
            .envs(crate::shell_env::vars());
        for (name, value) in run.env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        Ok(command)
    }
}

#[cfg(windows)]
fn usual() -> String {
    // The shell that Windows itself names, or its usual place.
    std::env::var("ComSpec").unwrap_or_else(|_| "C:\\Windows\\System32\\cmd.exe".into())
}

#[cfg(target_os = "macos")]
fn usual() -> String {
    "Terminal.app".into()
}

/// Debian has a name for the terminal that somebody chose. Elsewhere the
/// desktop tells which one is there.
#[cfg(all(unix, not(target_os = "macos")))]
fn usual() -> String {
    const CHOSEN: &str = "x-terminal-emulator";
    let path = crate::shell_env::var("PATH").unwrap_or_default();
    let has = |name: &str| std::env::split_paths(&path).any(|folder| folder.join(name).is_file());
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let own = match desktop.to_lowercase() {
        desktop if desktop.contains("kde") => "konsole",
        desktop if desktop.contains("xfce") => "xfce4-terminal",
        _ => "gnome-terminal",
    };
    let names = [CHOSEN, own, "gnome-terminal", "konsole", "xterm"];
    let found = names.into_iter().find(|name| has(name));
    found.unwrap_or(CHOSEN).into()
}

#[cfg(windows)]
fn window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x10;
    command.creation_flags(CREATE_NEW_CONSOLE);
}

#[cfg(all(unix, not(target_os = "macos")))]
fn working_directory(folder: &Path) -> std::ffi::OsString {
    let mut arg = std::ffi::OsString::from("--working-directory=");
    arg.push(folder);
    arg
}

#[cfg(windows)]
impl Shell {
    /// The prompt runs the program and waits for a key then. It gets the
    /// words in variables, which it puts in after it has read the line. So
    /// it takes no part of a word for something of its own.
    fn window_for(&self, run: &Run) -> std::io::Result<Command> {
        use std::os::windows::process::CommandExt;
        const LINE: &str = "/d /v:on /c !CODE_GPUI_RUN! !CODE_GPUI_WITH! & pause";
        // The prompt has no room for longer lines.
        const MOST: usize = 8000;
        let program = quoted(&run.program.to_string_lossy());
        let args = run.args.iter().map(|arg| quoted(arg));
        let args = args.collect::<Vec<_>>().join(" ");
        if program.len() + args.len() > MOST {
            return Err(std::io::Error::other("The command line is too long."));
        }
        let prompt = std::env::var("ComSpec").unwrap_or_else(|_| "cmd.exe".into());
        let mut command = if self.is_windows_terminal() {
            let mut command = Command::new(&self.program);
            command.args(["-d", ".", &prompt]);
            command
        } else {
            // Windows shows it in the terminal of its own settings.
            let mut command = Command::new(prompt);
            window(&mut command);
            command
        };
        command
            .raw_arg(LINE)
            .env("CODE_GPUI_RUN", program)
            .env("CODE_GPUI_WITH", args);
        Ok(command)
    }
}

/// A word as programs on Windows read it from their command line.
#[cfg(any(windows, test))]
fn quoted(word: &str) -> String {
    let mut text = String::from('"');
    let mut slashes = 0;
    for ch in word.chars() {
        match ch {
            '\\' => slashes += 1,
            '"' => {
                text.extend(std::iter::repeat_n('\\', slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        text.push(ch);
    }
    text.extend(std::iter::repeat_n('\\', slashes));
    text + "\""
}

#[cfg(target_os = "macos")]
impl Shell {
    fn window_for(&self, run: &Run) -> std::io::Result<Command> {
        let mut command = Command::new("/usr/bin/open");
        if self.name() == "ghostty" {
            // It opens no script by itself, but runs one like any program.
            command
                .args(["-na", &self.program, "--args"])
                .args(["--wait-after-command=true", "-e"])
                .arg(script_file(&script(run))?);
            return Ok(command);
        }
        command
            .args(["-a", &self.program])
            .arg(script_file(&script(run))?);
        Ok(command)
    }
}

/// Terminal and iTerm run a file with this ending. Only its owner can read
/// it, and it deletes itself first.
#[cfg(target_os = "macos")]
fn script_file(text: &str) -> std::io::Result<std::path::PathBuf> {
    use std::{io::Write as _, os::unix::fs::PermissionsExt as _};
    let mut file = tempfile::Builder::new()
        .prefix("code-gpui-")
        .suffix(".command")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempfile()?;
    file.write_all(text.as_bytes())?;
    let (_, path) = file.keep().map_err(|failed| failed.error)?;
    Ok(path)
}

/// The window has the environment of its own app, so the script brings the
/// one of the program.
#[cfg(any(target_os = "macos", test))]
fn script(run: &Run) -> String {
    let word = |text: &str| format!("'{}'", text.replace('\'', r"'\''"));
    let mut text = String::from("#!/bin/sh\nrm -f -- \"$0\"\nclear\n");
    text += &format!(
        "cd {} || exit\nexec env",
        word(&run.folder.to_string_lossy())
    );
    let gone = run.env.iter().filter(|(_, value)| value.is_none());
    for (name, _) in gone {
        text += &format!(" -u {}", word(name));
    }
    for (name, value) in run.env {
        if let Some(value) = value {
            text += &format!(" {}", word(&format!("{name}={value}")));
        }
    }
    text += &format!(" {}", word(&run.program.to_string_lossy()));
    for arg in run.args {
        text += &format!(" {}", word(arg));
    }
    text + "\n"
}

#[cfg(all(unix, not(target_os = "macos")))]
impl Shell {
    fn window_for(&self, run: &Run) -> std::io::Result<Command> {
        // Bash gets the words as they are, not as a text to read again.
        const LINE: &str = "\"$@\"; echo; read -n1 -rp 'Press any key to continue...'";
        let mut command = Command::new(&self.program);
        let name = self.name();
        if name == "ghostty" {
            command
                .arg(working_directory(run.folder))
                .args(["--wait-after-command=true", "-e"]);
        } else {
            command.arg(match name.as_str() {
                "gnome-terminal" | "kgx" | "ptyxis" => "--",
                "xfce4-terminal" | "mate-terminal" | "terminator" => "-x",
                _ => "-e",
            });
            command.args(["bash", "-c", LINE, "bash"]);
        }
        command.arg(run.program).args(run.args);
        Ok(command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(command: &Command) -> Vec<String> {
        let words = command.get_args().map(|arg| arg.to_string_lossy().into());
        words.collect()
    }

    #[test]
    fn a_terminal_starts_in_the_folder() {
        assert!(!Shell::new(None).program.is_empty());
        assert_eq!(Shell::new(Some("  ")).program, Shell::new(None).program);
        let folder = std::env::temp_dir();
        let command = Shell::new(Some("my-terminal")).command(&folder);
        if cfg!(target_os = "macos") {
            assert_eq!(command.get_program(), "/usr/bin/open");
            assert_eq!(command.get_args().last(), Some(folder.as_os_str()));
        } else {
            assert_eq!(command.get_program(), "my-terminal");
            assert_eq!(command.get_current_dir(), Some(folder.as_path()));
        }
        let count = |program| words(&Shell::new(Some(program)).command(&folder)).len();
        if cfg!(windows) {
            assert_eq!(count("C:/Apps/WT.exe"), 2);
            assert_eq!(count("C:/Apps/Cmder.exe"), 1);
            assert_eq!(count("cmd.exe"), 0);
        }
        assert_eq!(Shell::new(Some("wt")).is_windows_terminal(), cfg!(windows));
    }

    #[test]
    fn a_script_keeps_each_word_as_it_is() {
        let args = ["it's".to_owned(), "$HOME `ls`".into(), String::new()];
        let env = BTreeMap::from([
            ("GONE".to_owned(), None),
            ("NAME".to_owned(), Some("a 'b'".to_owned())),
        ]);
        let run = Run {
            program: Path::new("/bin/my tool"),
            args: &args,
            folder: Path::new("/tmp/a b"),
            env: &env,
        };
        let text = script(&run);
        assert!(text.starts_with("#!/bin/sh\nrm -f -- \"$0\"\n"));
        let line =
            r"exec env -u 'GONE' 'NAME=a '\''b'\''' '/bin/my tool' 'it'\''s' '$HOME `ls`' ''";
        assert_eq!(text.lines().last(), Some(line));
        assert!(text.contains("\ncd '/tmp/a b' || exit\n"));
    }

    #[test]
    fn words_get_the_quotes_that_windows_programs_read() {
        for (word, wanted) in [
            ("", r#""""#),
            ("a b", r#""a b""#),
            (r"c:\dir\", r#""c:\dir\\""#),
            (r#"say "hi""#, r#""say \"hi\"""#),
            (r#"a\"b"#, r#""a\\\"b""#),
        ] {
            assert_eq!(quoted(word), wanted);
        }
    }

    /// The window doesn't get the environment of this process.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_script_brings_the_environment_into_each_terminal() {
        let env = BTreeMap::from([("NAME".to_owned(), Some("value".to_owned()))]);
        let run = Run {
            program: Path::new("/bin/echo"),
            args: &[],
            folder: Path::new("/tmp"),
            env: &env,
        };
        for terminal in ["Terminal.app", "Ghostty.app"] {
            let command = Shell::new(Some(terminal)).run(&run).unwrap();
            let words = words(&command);
            let file = words.last().unwrap();
            assert!(
                std::fs::read_to_string(file)
                    .unwrap()
                    .contains("'NAME=value'")
            );
            std::fs::remove_file(file).unwrap();
            assert_eq!(words.contains(&"-e".to_owned()), terminal == "Ghostty.app");
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_window_gets_the_program_after_its_own_option() {
        let (args, env) = (["two words".to_owned()], BTreeMap::new());
        let run = Run {
            program: Path::new("/bin/echo"),
            args: &args,
            folder: Path::new("/tmp"),
            env: &env,
        };
        for (terminal, option) in [
            ("/usr/bin/gnome-terminal", "--"),
            ("xfce4-terminal", "-x"),
            ("xterm", "-e"),
        ] {
            let command = Shell::new(Some(terminal)).run(&run).unwrap();
            let words = words(&command);
            assert_eq!(&words[..3], [option, "bash", "-c"]);
            assert_eq!(&words[4..], ["bash", "/bin/echo", "two words"]);
        }
    }

    /// The real prompt runs this test again, which writes down its words.
    #[cfg(windows)]
    #[test]
    fn the_prompt_takes_no_part_of_a_word_for_itself() {
        use std::os::windows::process::CommandExt;
        const HIDDEN: u32 = 0x0800_0000;
        const FILE: &str = "CODE_GPUI_WORDS";
        let own = "the_prompt_takes_no_part_of_a_word_for_itself";
        let words = [
            own,
            "two words",
            "%PATH%",
            "!PATH!",
            "a & echo b",
            "^c^",
            "x|y>z",
            r#"say "hi" & bye"#,
            "",
            r"c:\dir\",
        ];
        if let Some(file) = std::env::var_os(FILE) {
            let mine: Vec<_> = std::env::args().skip(1).collect();
            assert!(std::env::var_os("GONE_IN_THE_WINDOW").is_none());
            return std::fs::write(file, mine.join("\n")).unwrap();
        }
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("words.txt");
        let env = BTreeMap::from([
            (FILE.to_owned(), Some(file.to_string_lossy().into_owned())),
            ("GONE_IN_THE_WINDOW".to_owned(), None),
        ]);
        let args = words.map(str::to_owned);
        let run = Run {
            program: &std::env::current_exe().unwrap(),
            args: &args,
            folder: folder.path(),
            env: &env,
        };
        let mut command = Shell::new(Some("cmd.exe")).run(&run).unwrap();
        let nothing = std::process::Stdio::null;
        command.stdin(nothing()).stdout(nothing()).stderr(nothing());
        assert!(command.creation_flags(HIDDEN).status().unwrap().success());
        assert_eq!(std::fs::read_to_string(file).unwrap(), words.join("\n"));

        let long = ["a".repeat(9000)];
        let run = Run { args: &long, ..run };
        assert!(Shell::new(None).run(&run).is_err());
        let line = Shell::new(Some("wt")).run(&Run { args: &args, ..run });
        assert_eq!(line.unwrap().get_program(), "wt");
    }
}
