//! Commands and folders of earlier terminals. All windows of a profile share
//! them. Shells write a history of their own, which is only read here.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    env,
    fs::{self, File},
    path::{Path, PathBuf},
};

use crate::{
    disk, remote,
    terminal::{Shell, Terminal},
    workbench::settings::Settings,
};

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
pub(in crate::workbench) struct Entry {
    pub text: String,
    /// Commands mean something in one kind of shell.
    pub shell: String,
}

/// Newest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Stored {
    pub commands: Vec<Entry>,
    pub folders: Vec<String>,
    /// The folders of other computers, by their names.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub elsewhere: BTreeMap<String, Vec<String>>,
    /// The first one is the oldest.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pinned: Vec<Pin>,
}

/// A command or a folder at the top of its list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(in crate::workbench) struct Pin {
    /// The folders of a window.
    place: String,
    shell: String,
    text: String,
    #[serde(default)]
    folder: bool,
}

/// How many bytes pinned commands can have.
const PINS: usize = FULL / 4;

impl Stored {
    /// The folders of a computer. Without a name it is this one.
    pub fn folders_of(&mut self, place: Option<&str>) -> &mut Vec<String> {
        match place {
            Some(place) => self.elsewhere.entry(place.to_owned()).or_default(),
            None => &mut self.folders,
        }
    }

    pub fn add(
        &mut self,
        commands: Vec<Entry>,
        folders: Vec<String>,
        place: Option<&str>,
        most: usize,
    ) {
        for entry in commands {
            self.commands.retain(|old| old.text != entry.text);
            self.commands.insert(0, entry);
        }
        for folder in folders {
            let known = self.folders_of(place);
            known.retain(|old| *old != folder);
            known.insert(0, folder);
        }
        self.keep(most);
    }

    /// Forget all but what is pinned.
    pub fn clear(&mut self) {
        let pinned = std::mem::take(&mut self.pinned);
        *self = Self {
            pinned,
            ..Default::default()
        };
    }

    pub fn pins(&self, place: &str, shell: &str, folder: bool) -> Vec<String> {
        let own = |pin: &&Pin| pin.place == place && pin.shell == shell && pin.folder == folder;
        let pins = self.pinned.iter().filter(own);
        pins.map(|pin| pin.text.clone()).collect()
    }

    pub fn pin(&mut self, place: &str, shell: &str, folder: bool, text: &str, on: bool) {
        let pin = Pin {
            place: place.to_owned(),
            shell: shell.to_owned(),
            text: text.to_owned(),
            folder,
        };
        self.pinned.retain(|old| *old != pin);
        if on {
            self.pinned.push(pin);
        }
        // The oldest ones make room.
        let mut room = PINS;
        let fits = |pin: &&Pin| {
            let size = pin.place.len() + 2 * pin.text.len() + 60;
            room = room.saturating_sub(size);
            room > 0
        };
        let count = self.pinned.iter().rev().take_while(fits).count();
        self.pinned.drain(..self.pinned.len() - count);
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
        for known in self.elsewhere.values_mut() {
            known.truncate(most);
            let count = known.iter().take_while(|text| fits(text)).count();
            known.truncate(count);
        }
        self.elsewhere.retain(|_, known| !known.is_empty());
        let commands = (self.commands.iter()).take_while(|entry| fits(&entry.text));
        let commands = commands.count();
        self.folders.truncate(folders);
        self.commands.truncate(commands);
    }
}

pub(in crate::workbench) fn stored(dir: &Path) -> Result<Stored> {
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

pub(in crate::workbench) fn change(dir: &Path, change: impl FnOnce(&mut Stored)) -> Result<()> {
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

/// Where the shells of a computer keep their files.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Place {
    home: PathBuf,
    windows: bool,
    /// What `$APPDATA` is on Windows.
    app_data: Option<PathBuf>,
    /// What `$XDG_DATA_HOME` is, if the user has chosen it.
    data: Option<PathBuf>,
}

impl Place {
    fn here() -> Option<Self> {
        let folder = |name: &str| env::var_os(name).map(PathBuf::from);
        Some(Self {
            home: env::home_dir()?,
            windows: cfg!(windows),
            app_data: folder("APPDATA"),
            data: folder("XDG_DATA_HOME"),
        })
    }

    /// The computer of this terminal.
    pub fn of(term: &Terminal) -> Option<Self> {
        if !term.is_far() {
            return Self::here();
        }
        let home = term.home_there()?;
        let windows = term.on_windows();
        let usual = || windows.then(|| inside(&home, "AppData/Roaming"));
        Some(Self {
            windows,
            app_data: term.variable_folder("APPDATA").or_else(usual),
            data: term.variable_folder("XDG_DATA_HOME"),
            home,
        })
    }

    /// The history file of a shell, and what people call it.
    fn file(&self, shell: Shell) -> Option<(&'static str, PathBuf)> {
        let home = |label: &'static str| Some((label, inside(&self.home, &label[2..])));
        match shell {
            Shell::Pwsh if self.windows => {
                let label =
                    r"$APPDATA\Microsoft\Windows\PowerShell\PSReadLine\ConsoleHost_history.txt";
                let (_, file) = label.split_once('\\')?;
                Some((label, inside(self.app_data.as_ref()?, file)))
            }
            Shell::Pwsh => home("~/.local/share/powershell/PSReadline/ConsoleHost_history.txt"),
            _ if self.windows => None,
            Shell::Bash => home("~/.bash_history"),
            Shell::Zsh => home("~/.zsh_history"),
            Shell::Fish => match &self.data {
                Some(data) => {
                    let label = "$XDG_DATA_HOME/fish/fish_history";
                    Some((label, inside(data, "fish/fish_history")))
                }
                None => home("~/.local/share/fish/fish_history"),
            },
            _ => None,
        }
    }
}

/// Paths of other computers only grow by single names.
fn inside(folder: &Path, file: &str) -> PathBuf {
    let mut path = folder.to_owned();
    path.extend(file.split(['/', '\\']));
    path
}

/// The end of a file, and whether there is more in front of it.
fn tail(path: &Path) -> Option<(Vec<u8>, bool)> {
    if remote::is(path) {
        let (all, bytes) = disk::part(path, -(TAIL as i64), TAIL as u64).ok()?;
        let more = all.len > bytes.len() as u64;
        return Some((bytes, more));
    }
    let mut bytes = fs::read(path).ok()?;
    let start = bytes.len().saturating_sub(TAIL);
    bytes.drain(..start);
    Some((bytes, start > 0))
}

/// The name of the history file of a shell, its path and its commands, newest first. Only
/// a thread that may wait can ask for one of another computer.
pub(super) fn of_shell(shell: Shell, place: &Place) -> Option<(String, PathBuf, Vec<String>)> {
    let (label, path) = place.file(shell)?;
    let (tail, more) = tail(&path)?;
    let mut commands = read(shell, &String::from_utf8_lossy(&tail));
    if more && !commands.is_empty() {
        // This one can be half a command.
        commands.remove(0);
    }
    // One that came again stays where it was first, as in VS Code.
    let mut seen = HashSet::new();
    commands.retain(|command| seen.insert(command.clone()));
    commands.reverse();
    Some((label.to_owned(), path, commands))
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
            s.add(vec![entry("ls"), entry("pwd")], folder(), None, 100)
        })?;
        change(dir.path(), |s| {
            s.add(vec![entry("ls")], vec!["/a".into()], None, 100)
        })?;
        let state = stored(dir.path())?;
        assert_eq!(state.commands, [entry("ls"), entry("pwd")]);
        assert_eq!(state.folders, ["/a", "/b"]);
        change(dir.path(), |s| {
            let many = (0..200).map(|n| entry(&n.to_string()));
            s.add(many.collect(), vec![], None, 100)
        })?;
        let state = stored(dir.path())?;
        assert_eq!(state.commands.len(), 100);
        assert_eq!(state.commands[0].text, "199");
        fs::write(dir.path().join(FILE), "{")?;
        assert!(stored(dir.path()).is_err());
        change(dir.path(), |s| s.add(vec![entry("ok")], vec![], None, 100))?;
        assert_eq!(stored(dir.path())?.commands, [entry("ok")]);
        Ok(())
    }

    #[test]
    fn pins_stay_when_the_rest_is_forgotten() {
        let mut state = Stored::default();
        state.add(vec![entry("ls")], vec!["/a".into()], None, 100);
        for text in ["ls", "make", "ls"] {
            state.pin("here", "bash", false, text, true);
        }
        state.pin("here", "bash", true, "/a", true);
        state.pin("there", "bash", false, "pwd", true);
        assert_eq!(state.pins("here", "bash", false), ["make", "ls"]);
        assert_eq!(state.pins("here", "bash", true), ["/a"]);
        assert!(state.pins("here", "zsh", false).is_empty());
        state.pin("here", "bash", false, "make", false);
        state.keep(0);
        assert_eq!(state.commands.len(), 0);
        state.clear();
        assert_eq!(state.pins("here", "bash", false), ["ls"]);
        assert_eq!(state.pinned.len(), 3);
        // A long one takes the place of older ones.
        state.pin("here", "bash", false, &"x".repeat(PINS / 2 - 40), true);
        assert_eq!(state.pinned.len(), 1);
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
        state.add(
            vec![entry("ls"), entry("pwd"), entry("make")],
            folders(),
            None,
            1,
        );
        assert_eq!(state.commands, [entry("make")]);
        assert_eq!(state.folders, ["/b"]);
        state.add(vec![entry("ls")], folders(), None, 0);
        assert_eq!(state, Stored::default());
        // Without this the next window could not read the file at all.
        let dir = tempfile::tempdir()?;
        let long = "\"\n".repeat(1_000);
        let many = (0..1_000).map(|n| entry(&format!("{n}{long}")));
        change(dir.path(), |s| {
            s.add(many.collect(), folders(), None, 5_000)
        })?;
        let state = stored(dir.path())?;
        assert_eq!(state.folders.len(), 2);
        assert!((50..1_000).contains(&state.commands.len()));
        assert!(state.commands[0].text.starts_with("999"));
        Ok(())
    }

    #[test]
    fn folders_belong_to_their_computer() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let add = |folder: &str, place: Option<&str>| {
            let folders = vec![folder.to_owned()];
            change(dir.path(), |s| s.add(vec![], folders, place, 2))
        };
        for folder in ["/a", "/b", "/c", "/b"] {
            add(folder, Some("test+box"))?;
        }
        add("/other", Some("ssh+farm"))?;
        add("/here", None)?;
        let mut state = stored(dir.path())?;
        assert_eq!(state.folders_of(None), &["/here"]);
        assert_eq!(state.folders_of(Some("test+box")), &["/b", "/c"]);
        assert_eq!(state.folders_of(Some("ssh+farm")), &["/other"]);
        state.keep(0);
        assert_eq!(state, Stored::default());
        // A file from before still counts.
        fs::write(dir.path().join(FILE), r#"{"folders":["/old"]}"#)?;
        assert_eq!(stored(dir.path())?.folders_of(None), &["/old"]);
        Ok(())
    }

    #[test]
    fn each_shell_has_its_file_on_its_computer() {
        let at = |path: &str| remote::path("test+shells", path).unwrap();
        let place = |home: &str, windows: bool, data: Option<&str>| Place {
            home: at(home),
            windows,
            app_data: windows.then(|| at(home).join("AppData").join("Roaming")),
            data: data.map(at),
        };
        let unix = place("/home/me", false, None);
        let file = |place: &Place, shell| place.file(shell).map(|(_, path)| path);
        assert_eq!(file(&unix, Shell::Bash), Some(at("/home/me/.bash_history")));
        assert_eq!(file(&unix, Shell::Zsh), Some(at("/home/me/.zsh_history")));
        let fish = "/home/me/.local/share/fish/fish_history";
        assert_eq!(file(&unix, Shell::Fish), Some(at(fish)));
        let chosen = place("/home/me", false, Some("/data"));
        let found = chosen.file(Shell::Fish).unwrap();
        let label = "$XDG_DATA_HOME/fish/fish_history";
        assert_eq!(found, (label, at("/data/fish/fish_history")));
        let windows = place("/c:/Users/me", true, None);
        let kept = [
            "/c:/Users/me/AppData/Roaming/Microsoft/Windows",
            "PowerShell/PSReadLine/ConsoleHost_history.txt",
        ]
        .join("/");
        assert_eq!(file(&windows, Shell::Pwsh), Some(at(&kept)));
        for shell in [Shell::Bash, Shell::GitBash, Shell::Prompt] {
            assert_eq!(file(&windows, shell), None);
        }
        let long = format!("{}\nmake\nls", "x".repeat(TAIL));
        let files = [("/home/me/.bash_history", "make\nls\n"), (&*kept, &*long)];
        let _computer = crate::remote::fake::Fake::computer("test+shells", &files);
        let (label, path, commands) = of_shell(Shell::Bash, &unix).unwrap();
        assert!(path.ends_with(".bash_history"));
        assert_eq!(label, "~/.bash_history");
        assert_eq!(commands, ["ls", "make"]);
        // The first line of the last part isn't whole.
        assert_eq!(of_shell(Shell::Pwsh, &windows).unwrap().2, ["ls", "make"]);
        assert_eq!(of_shell(Shell::Zsh, &unix), None);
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
