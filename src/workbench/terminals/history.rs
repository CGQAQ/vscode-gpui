//! Commands and folders of earlier terminals. All windows of a profile share
//! them. Shells write a history of their own, which is only read here.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    env,
    fs::{self, File},
    path::{Path, PathBuf},
};

use crate::{terminal::Shell, workbench::settings::Settings};

const FILE: &str = "terminal-history.json";
const MAX_BYTES: u64 = 1024 * 1024;
/// A history file of a shell can be larger. Its end has the newest commands.
const TAIL: usize = MAX_BYTES as usize;
/// How much a history can hold, whatever the settings say.
const FULL: usize = MAX_BYTES as usize / 2;
const COUNT: &str = "terminal.integrated.shellIntegration.history";

/// How many commands and how many folders stay.
pub(super) fn limit(settings: &Settings) -> usize {
    let count = settings.get(COUNT, "").as_f64();
    count.map_or(100, |count| count.clamp(0., 10_000.) as usize)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Entry {
    pub text: String,
    /// Commands mean something in one kind of shell.
    pub shell: String,
}

/// Newest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Stored {
    pub commands: Vec<Entry>,
    pub folders: Vec<String>,
}

impl Stored {
    pub fn add(&mut self, commands: Vec<Entry>, folders: Vec<String>, most: usize) {
        for entry in commands {
            self.commands.retain(|old| old.text != entry.text);
            self.commands.insert(0, entry);
        }
        for folder in folders {
            self.folders.retain(|old| *old != folder);
            self.folders.insert(0, folder);
        }
        self.keep(most);
    }

    /// Forget the oldest ones.
    pub fn keep(&mut self, most: usize) {
        let mut room = FULL;
        let mut fits = |text: &str| {
            // A line break takes two letters in the file.
            let size = text.len() + text.matches(['\\', '"', '\n', '\r']).count() + 40;
            let fits = size <= room;
            room = if fits { room - size } else { 0 };
            fits
        };
        self.folders.truncate(most);
        self.commands.truncate(most);
        let folders = self.folders.iter().take_while(|text| fits(text)).count();
        let commands = (self.commands.iter()).take_while(|entry| fits(&entry.text));
        let commands = commands.count();
        self.folders.truncate(folders);
        self.commands.truncate(commands);
    }
}

pub(super) fn stored(dir: &Path) -> Result<Stored> {
    match File::open(dir.join(FILE)) {
        Ok(file) => {
            let size = file.metadata()?.len();
            ensure!(size <= MAX_BYTES, "The terminal history is too large");
            Ok(crate::small_file::read(file)?)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn change(dir: &Path, change: impl FnOnce(&mut Stored)) -> Result<()> {
    fs::create_dir_all(dir)?;
    let _lock = crate::profile_lock::ProfileLock::acquire(
        dir.join("terminal-history.lock"),
        "The terminal history is busy",
    )?;
    // Another window may have added a command. A broken file starts anew.
    let old = stored(dir).unwrap_or_default();
    let mut state = old.clone();
    change(&mut state);
    if state != old {
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        crate::small_file::write(file.as_file_mut(), &state)?;
        crate::document::replace(file, &dir.join(FILE))?;
    }
    Ok(())
}

/// The name of the history file of a shell, and its commands, newest first.
pub(super) fn of_shell(shell: Shell) -> Option<(String, Vec<String>)> {
    let home = env::home_dir()?;
    let (label, path): (&str, PathBuf) = match shell {
        Shell::Pwsh if cfg!(windows) => {
            let file = r"Microsoft\Windows\PowerShell\PSReadLine\ConsoleHost_history.txt";
            (
                r"$APPDATA\Microsoft\Windows\PowerShell\PSReadLine\ConsoleHost_history.txt",
                PathBuf::from(env::var_os("APPDATA")?).join(file),
            )
        }
        Shell::Pwsh => {
            let file = ".local/share/powershell/PSReadline/ConsoleHost_history.txt";
            (
                "~/.local/share/powershell/PSReadline/ConsoleHost_history.txt",
                home.join(file),
            )
        }
        _ if cfg!(windows) => return None,
        Shell::Bash => ("~/.bash_history", home.join(".bash_history")),
        Shell::Zsh => ("~/.zsh_history", home.join(".zsh_history")),
        Shell::Fish => match env::var_os("XDG_DATA_HOME") {
            Some(data) => (
                "$XDG_DATA_HOME/fish/fish_history",
                PathBuf::from(data).join("fish/fish_history"),
            ),
            None => (
                "~/.local/share/fish/fish_history",
                home.join(".local/share/fish/fish_history"),
            ),
        },
        _ => return None,
    };
    let bytes = fs::read(path).ok()?;
    let tail = &bytes[bytes.len().saturating_sub(TAIL)..];
    let mut commands = read(shell, &String::from_utf8_lossy(tail));
    if tail.len() < bytes.len() && !commands.is_empty() {
        // This one can be half a command.
        commands.remove(0);
    }
    // One that came again stays where it was first, as in VS Code.
    let mut seen = HashSet::new();
    commands.retain(|command| seen.insert(command.clone()));
    commands.reverse();
    Some((label.to_owned(), commands))
}

/// The commands in a history file, in the order in which they ran.
fn read(shell: Shell, text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n");
    let commands: Vec<String> = match shell {
        Shell::Pwsh => {
            // A command goes on after a grave accent at the end of a line.
            let mut commands = vec![String::new()];
            for line in text.split('\n') {
                let last = commands.last_mut().unwrap();
                match line.strip_suffix('`') {
                    Some(line) if line.matches('`').count() % 2 == 0 => {
                        last.push_str(line);
                        last.push('\n');
                    }
                    _ => {
                        last.push_str(line);
                        commands.push(String::new());
                    }
                }
            }
            commands
        }
        Shell::Bash => {
            // Only open quotes tell that a command goes on in the next line.
            let mut commands = vec![];
            let (mut command, mut quote) = (String::new(), None);
            for line in text.split('\n') {
                command.push_str(line);
                for ch in line.chars() {
                    quote = match quote {
                        Some(open) if ch == open => None,
                        None if matches!(ch, '\'' | '"') => Some(ch),
                        other => other,
                    };
                }
                if quote.is_none() {
                    commands.push(std::mem::take(&mut command));
                } else {
                    command.push('\n');
                }
            }
            commands
        }
        Shell::Zsh => {
            let mut commands: Vec<String> = vec![];
            let mut open = false;
            for line in text.split('\n') {
                let line = stamped(line).unwrap_or(line);
                if open {
                    let last = commands.last_mut().unwrap();
                    last.push('\n');
                    last.push_str(line);
                } else {
                    commands.push(line.to_owned());
                }
                let last = commands.last_mut().unwrap();
                open = last.ends_with('\\');
                if open {
                    last.pop();
                }
            }
            commands
        }
        Shell::Fish => (text.split('\n'))
            .filter_map(|line| line.strip_prefix("- cmd:"))
            .map(plain)
            .collect(),
        _ => vec![],
    };
    (commands.iter())
        .map(|command| command.trim())
        .filter(|command| !command.is_empty())
        .map(str::to_owned)
        .collect()
}

/// What fish writes with a backslash: line breaks and other backslashes.
fn plain(command: &str) -> String {
    let mut out = String::new();
    let mut rest = command;
    while let Some((before, after)) = rest.split_once('\\') {
        out += before;
        (out, rest) = match after.strip_prefix('n') {
            Some(after) => (out + "\n", after),
            None => (out + "\\", after.strip_prefix('\\').unwrap_or(after)),
        };
    }
    out + rest
}

/// The command after the time and duration that zsh can write.
fn stamped(line: &str) -> Option<&str> {
    let (numbers, command) = line.strip_prefix(": ")?.split_once(';')?;
    let (time, took) = numbers.split_once(':')?;
    let number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    (number(time) && number(took)).then_some(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(text: &str) -> Entry {
        Entry {
            text: text.into(),
            shell: "bash".into(),
        }
    }

    #[test]
    fn keeps_the_newest_of_each_in_front() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert_eq!(stored(dir.path())?, Stored::default());
        let folder = || vec!["/a".to_owned(), "/b".to_owned()];
        change(dir.path(), |s| {
            s.add(vec![entry("ls"), entry("pwd")], folder(), 100)
        })?;
        change(dir.path(), |s| {
            s.add(vec![entry("ls")], vec!["/a".into()], 100)
        })?;
        let state = stored(dir.path())?;
        assert_eq!(state.commands, [entry("ls"), entry("pwd")]);
        assert_eq!(state.folders, ["/a", "/b"]);
        change(dir.path(), |s| {
            let many = (0..200).map(|n| entry(&n.to_string()));
            s.add(many.collect(), vec![], 100)
        })?;
        let state = stored(dir.path())?;
        assert_eq!(state.commands.len(), 100);
        assert_eq!(state.commands[0].text, "199");
        fs::write(dir.path().join(FILE), "{")?;
        assert!(stored(dir.path()).is_err());
        change(dir.path(), |s| s.add(vec![entry("ok")], vec![], 100))?;
        assert_eq!(stored(dir.path())?.commands, [entry("ok")]);
        Ok(())
    }

    #[test]
    fn the_setting_decides_how_many_stay() -> Result<()> {
        let count = |value| {
            limit(&Settings {
                user: json!({ COUNT: value }),
                ..Default::default()
            })
        };
        assert_eq!(count(json!(3)), 3);
        assert_eq!(count(json!(0)), 0);
        assert_eq!(count(json!(-1)), 0);
        assert_eq!(count(json!("many")), 100);
        let mut state = Stored::default();
        let folders = || ["/a", "/b"].map(str::to_owned).to_vec();
        state.add(vec![entry("ls"), entry("pwd"), entry("make")], folders(), 1);
        assert_eq!(state.commands, [entry("make")]);
        assert_eq!(state.folders, ["/b"]);
        state.add(vec![entry("ls")], folders(), 0);
        assert_eq!(state, Stored::default());
        // Without this the next window could not read the file at all.
        let dir = tempfile::tempdir()?;
        let long = "\"\n".repeat(1_000);
        let many = (0..1_000).map(|n| entry(&format!("{n}{long}")));
        change(dir.path(), |s| s.add(many.collect(), folders(), 5_000))?;
        let state = stored(dir.path())?;
        assert_eq!(state.folders.len(), 2);
        assert!((50..1_000).contains(&state.commands.len()));
        assert!(state.commands[0].text.starts_with("999"));
        Ok(())
    }

    #[test]
    fn reads_the_files_of_each_shell() {
        let all = |shell, text| read(shell, text);
        assert_eq!(
            all(Shell::Pwsh, "ls\r\nfoo `\r\n  bar\r\necho ``\r\n"),
            ["ls", "foo \n  bar", "echo ``"]
        );
        assert_eq!(
            all(Shell::Bash, "ls\necho 'a\nb' c\n\npwd\n"),
            ["ls", "echo 'a\nb' c", "pwd"]
        );
        assert_eq!(
            all(
                Shell::Zsh,
                ": 1700000000:0;ls\n: 1700000001:3;a \\\nb\npwd\n"
            ),
            ["ls", "a \nb", "pwd"]
        );
        assert_eq!(
            all(
                Shell::Fish,
                "- cmd: ls\n  when: 1\n- cmd: a\\nb\n  when: 2\n- cmd: printf '\\\\n\\x'\n"
            ),
            ["ls", "a\nb", "printf '\\n\\x'"]
        );
        assert!(all(Shell::Prompt, "ls\n").is_empty());
    }
}
