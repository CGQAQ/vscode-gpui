//! The shells that a computer has without a setting. Looks where
//! `terminalProfiles.ts` and `powershell.ts` of Code - OSS look.
use std::path::{Path, PathBuf};

/// A shell under the name of its profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench::terminals::profiles) struct Found {
    pub name: String,
    /// The first one that exists counts. One without a folder can be in any
    /// folder of the PATH.
    pub paths: Vec<PathBuf>,
    pub args: Vec<&'static str>,
    pub env: Option<(&'static str, &'static str)>,
    /// A file that has to be there. Other people of this computer can change
    /// it, because its folder has no protection.
    pub needs: Option<(PathBuf, bool)>,
    /// The same for the shell itself.
    pub is_open: bool,
    /// The settings of VS Code don't name it from the start.
    pub is_extra: bool,
}

impl Found {
    fn new(name: &str, paths: impl IntoIterator<Item = PathBuf>) -> Self {
        Self {
            name: name.to_owned(),
            paths: paths.into_iter().collect(),
            ..Default::default()
        }
    }
}

/// The profiles that VS Code has in its settings for each system.
pub(in crate::workbench::terminals::profiles) fn common(system: &str) -> &'static [&'static str] {
    match system {
        "windows" => &["PowerShell", "Command Prompt", "Git Bash"],
        _ => &["bash", "zsh", "fish", "tmux", "pwsh"],
    }
}

/// The value of a variable of the system.
#[cfg(any(windows, test))]
type Vars<'a> = &'a dyn Fn(&str) -> Option<String>;

#[cfg(windows)]
pub(super) fn all(project: &crate::workspace::Project) -> Vec<Found> {
    let git = super::resolve("git.exe", project).map(|git| git.requested);
    windows(&|name| std::env::var(name).ok(), git.as_deref())
}

#[cfg(not(windows))]
pub(super) fn all(_: &crate::workspace::Project) -> Vec<Found> {
    let list = std::fs::read_to_string("/etc/shells").unwrap_or_default();
    let logins = logins();
    unix(&list, &logins, cfg!(target_os = "macos"))
}

/// A shell that a check adds, as if the computer had it.
#[cfg(feature = "smoke")]
pub(in crate::workbench::terminals::profiles) static MORE: std::sync::Mutex<Option<Found>> =
    std::sync::Mutex::new(None);

/// What a profile means with a `source` instead of a path.
#[cfg(windows)]
pub(super) fn source(name: &str, project: &crate::workspace::Project) -> Option<Found> {
    let is_known = matches!(name, "PowerShell" | "Git Bash");
    let mut all = all(project).into_iter().filter(|_| is_known);
    all.find(|found| found.name == name)
}

/// The shell of new terminals if nobody chooses another one.
#[cfg(windows)]
pub(super) fn usual() -> Option<PathBuf> {
    let var = |name: &str| std::env::var(name).ok();
    let prompt = || var("ComSpec").map(PathBuf::from);
    // PowerShell keeps what somebody types. A check must not add to that.
    if cfg!(feature = "smoke") {
        return prompt();
    }
    let shells = powershells(&var);
    shells
        .into_iter()
        .find(|path| is_there(path))
        .or_else(prompt)
}

#[cfg(not(windows))]
pub(super) fn usual() -> Option<PathBuf> {
    let usual = logins().into_iter().next();
    let usual = usual.unwrap_or_else(|| "/bin/sh".into());
    // Some accounts have this one, which ends at once.
    let is_none = usual == Path::new("/bin/false");
    Some(if is_none { "/bin/bash".into() } else { usual })
}

/// The shell of the variable, and the one of the account. An app of the Dock
/// can have an old variable.
#[cfg(not(windows))]
fn logins() -> Vec<PathBuf> {
    let named = crate::shell_env::var("SHELL").map(PathBuf::from);
    let mut logins: Vec<_> = named.into_iter().chain(account()).collect();
    logins.retain(|path| path.is_absolute());
    logins.dedup();
    logins
}

#[cfg(not(windows))]
fn account() -> Option<PathBuf> {
    use std::{
        ffi::{CStr, OsStr},
        os::unix::ffi::OsStrExt,
    };
    let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut found = std::ptr::null_mut();
    let mut texts = vec![0; 16384];
    // SAFETY: The system writes no more texts than there is room for. It
    // fills the entry and names it if it returns 0.
    let shell = unsafe {
        let user = libc::getuid();
        let room = texts.len();
        let done = libc::getpwuid_r(
            user,
            entry.as_mut_ptr(),
            texts.as_mut_ptr(),
            room,
            &mut found,
        );
        if done != 0 || found.is_null() || (*found).pw_shell.is_null() {
            return None;
        }
        CStr::from_ptr((*found).pw_shell)
    };
    let shell = PathBuf::from(OsStr::from_bytes(shell.to_bytes()));
    (!shell.as_os_str().is_empty()).then_some(shell)
}

/// The names of `/etc/shells`, and the usual ones of the settings. A second
/// shell with the same name gets a number.
#[cfg(any(not(windows), test))]
fn unix(list: &str, logins: &[PathBuf], is_mac: bool) -> Vec<Found> {
    let mut all: Vec<Found> = vec![];
    let lines = list
        .lines()
        .map(|line| line.split('#').next().unwrap_or(line));
    for path in lines.map(str::trim).filter(|line| !line.is_empty()) {
        let name = path.rsplit('/').next().unwrap_or(path);
        let names = (1..).map(|count| match count {
            1 => name.to_owned(),
            _ => format!("{name} ({count})"),
        });
        let mut names = names.skip_while(|name| all.iter().any(|found| found.name == *name));
        let name = names.next().unwrap_or_default();
        all.push(Found {
            is_extra: true,
            ..Found::new(&name, [path.into()])
        });
    }
    for name in common("linux").iter().copied() {
        let same = |path: &&PathBuf| path.file_name().is_some_and(|file| file == name);
        let mut usual = Found::new(name, [name.into()]);
        usual.paths.extend(logins.iter().filter(same).cloned());
        // Each terminal of a Mac has a login shell. Only that one sets the
        // PATH there.
        if is_mac && !matches!(name, "tmux" | "pwsh") {
            usual.args.push("-l");
        }
        match all.iter_mut().find(|found| found.name == name) {
            Some(found) => {
                usual.paths.append(&mut found.paths);
                *found = usual;
            }
            None => all.push(usual),
        }
    }
    all
}

#[cfg(any(windows, test))]
fn windows(var: Vars, git: Option<&Path>) -> Vec<Found> {
    let system = var("windir").or_else(|| var("SystemRoot"));
    let system = PathBuf::from(system.unwrap_or_default()).join("System32");
    let prompt = system.join("cmd.exe");
    let drive = var("HOMEDRIVE").unwrap_or_else(|| "C:".into());
    let on_drive = |path: &str| PathBuf::from(format!("{drive}\\{path}"));
    // The setup of these lets everybody write into their folders.
    let open = |name, paths: &[&str], args| Found {
        args,
        is_open: true,
        is_extra: true,
        ..Found::new(name, paths.iter().map(|path| on_drive(path)))
    };
    let mut msys = open(
        "bash (MSYS2)",
        &[r"msys64\usr\bin\bash.exe"],
        vec!["--login", "-i"],
    );
    // It stays in the folder of the terminal.
    msys.env = Some(("CHERE_INVOKING", "1"));
    let own_cmder = var("CMDER_ROOT").filter(|root| !root.is_empty());
    let cmder = own_cmder
        .as_ref()
        .map_or_else(|| on_drive("cmder"), PathBuf::from);
    let cmder = Found {
        args: vec!["/K"],
        needs: Some((
            cmder.join(r"vendor\bin\vscode_init.cmd"),
            own_cmder.is_none(),
        )),
        is_extra: true,
        ..Found::new("Cmder", [prompt.clone()])
    };
    vec![
        Found::new("PowerShell", powershells(var)),
        Found {
            is_extra: true,
            ..Found::new("Windows PowerShell", [windows_powershell(var)])
        },
        Found {
            args: vec!["--login", "-i"],
            ..Found::new("Git Bash", git_bashes(var, git))
        },
        Found::new("Command Prompt", [prompt]),
        open(
            "Cygwin",
            &[r"cygwin64\bin\bash.exe", r"cygwin\bin\bash.exe"],
            vec!["--login"],
        ),
        msys,
        cmder,
    ]
}

#[cfg(any(windows, test))]
fn git_bashes(var: Vars, git: Option<&Path>) -> Vec<PathBuf> {
    // `git.exe` of the PATH is in the folder `cmd`.
    let beside = git.and_then(|git| Some(git.parent()?.parent()?.parent()?.to_owned()));
    let folders = ["ProgramW6432", "ProgramFiles", "ProgramFiles(X86)"].map(var);
    let folders = folders.into_iter().flatten().map(PathBuf::from);
    let local = var("LOCALAPPDATA").map(|local| Path::new(&local).join("Programs"));
    let mut found = vec![];
    for folder in beside.into_iter().chain(folders).chain(local) {
        for path in [r"Git\bin", r"Git\usr\bin", r"usr\bin"] {
            let path = folder.join(path).join("bash.exe");
            if !found.contains(&path) {
                found.push(path);
            }
        }
    }
    let home = var("USERPROFILE").map(PathBuf::from);
    let scoop = ["git", "git-with-openssh"].into_iter().filter_map(|app| {
        let apps = home.as_ref()?.join(r"scoop\apps");
        Some(apps.join(app).join(r"current\bin\bash.exe"))
    });
    found.extend(scoop);
    found
}

#[cfg(any(windows, test))]
fn windows_powershell(var: Vars) -> PathBuf {
    let system = var("windir").or_else(|| var("SystemRoot"));
    let path = r"System32\WindowsPowerShell\v1.0\powershell.exe";
    PathBuf::from(system.unwrap_or_default()).join(path)
}

/// The newest PowerShell comes first, and the one of Windows last.
#[cfg(any(windows, test))]
fn powershells(var: Vars) -> Vec<PathBuf> {
    let names = |folder: &Path| {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
        names.collect::<Vec<_>>()
    };
    let programs = |name: &str, is_preview: bool| {
        let folder = Path::new(&var(name)?).join("PowerShell");
        let versions = names(&folder).into_iter().filter_map(|name| {
            let number = match is_preview {
                true => name.strip_suffix("-preview")?,
                false => &name,
            };
            Some((
                number.parse::<u32>().ok()?,
                folder.join(&name).join("pwsh.exe"),
            ))
        });
        let versions = versions.filter(|(_, path)| is_there(path));
        Some(versions.max_by_key(|(version, _)| *version)?.1)
    };
    let store = |start: &str| {
        let folder = Path::new(&var("LOCALAPPDATA")?).join(r"Microsoft\WindowsApps");
        let name = names(&folder).into_iter().find(|name| {
            let id = name.strip_prefix(start);
            id.is_some_and(|id| !id.is_empty() && id.chars().all(char::is_alphanumeric))
        })?;
        Some(folder.join(name).join("pwsh.exe"))
    };
    let home = |path: &str| Some(Path::new(&var("USERPROFILE")?).join(path));
    let other = "ProgramFiles(x86)";
    let all = [
        programs("ProgramFiles", false),
        programs(other, false),
        store("Microsoft.PowerShell_"),
        home(r".dotnet\tools\pwsh.exe"),
        programs("ProgramFiles", true),
        store("Microsoft.PowerShellPreview_"),
        programs(other, true),
        home(r"scoop\apps\pwsh\current\pwsh.exe"),
        Some(windows_powershell(var)),
    ];
    all.into_iter().flatten().collect()
}

/// A program of the store is a link that only the system can follow.
pub(super) fn is_there(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| !meta.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn names(all: &[Found]) -> Vec<&str> {
        all.iter().map(|found| found.name.as_str()).collect()
    }

    fn find<'a>(all: &'a [Found], name: &str) -> &'a Found {
        all.iter().find(|found| found.name == name).unwrap()
    }

    #[test]
    fn a_mac_has_the_shells_of_its_list_and_the_usual_ones() {
        let list = "# List of acceptable shells\n\n/bin/bash\n/bin/sh # old\n/bin/zsh\n/opt/homebrew/bin/bash\n/usr/local/bin/bash\n";
        let login = PathBuf::from("/opt/homebrew/bin/fish");
        let all = unix(list, std::slice::from_ref(&login), true);
        let wanted = [
            "bash", "sh", "zsh", "bash (2)", "bash (3)", "fish", "tmux", "pwsh",
        ];
        assert_eq!(names(&all), wanted);
        let bash = find(&all, "bash");
        assert_eq!(bash.paths, ["bash", "/bin/bash"].map(PathBuf::from));
        assert_eq!(bash.args, ["-l"]);
        assert_eq!(find(&all, "fish").paths, ["fish".into(), login]);
        let extra = all.iter().filter(|found| found.is_extra).cloned();
        let extra: Vec<_> = extra.collect();
        assert_eq!(names(&extra), ["sh", "bash (2)", "bash (3)"]);
        assert!(find(&all, "bash (2)").args.is_empty());
        assert!(find(&all, "tmux").args.is_empty());
        let linux = unix("", &[], false);
        assert_eq!(names(&linux), ["bash", "zsh", "fish", "tmux", "pwsh"]);
        assert!(linux.iter().all(|found| found.args.is_empty()));
    }

    #[test]
    fn windows_has_the_newest_powershell_and_every_bash() {
        let dir = tempfile::tempdir().unwrap();
        let file = |path: &str| {
            let path = path
                .split('/')
                .fold(dir.path().to_owned(), |all, part| all.join(part));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "").unwrap();
            path
        };
        let folder = |name: &str| dir.path().join(name).display().to_string();
        let mut vars = BTreeMap::from([
            ("windir", folder("windows")),
            ("ProgramFiles", folder("programs")),
            ("ProgramFiles(x86)", folder("old")),
            ("LOCALAPPDATA", folder("local")),
            ("USERPROFILE", folder("home")),
            ("HOMEDRIVE", "D:".to_owned()),
        ]);
        let first = |vars: &BTreeMap<&str, String>| {
            let all = powershells(&|name| vars.get(name).cloned());
            all.into_iter().find(|path| is_there(path))
        };
        assert_eq!(first(&vars), None);
        let preview = file("programs/PowerShell/8-preview/pwsh.exe");
        assert_eq!(first(&vars), Some(preview));
        for path in ["7", "9", "10", "11"] {
            std::fs::create_dir_all(dir.path().join("programs/PowerShell").join(path)).unwrap();
        }
        file("programs/PowerShell/7/pwsh.exe");
        file("programs/PowerShell/9/pwsh.exe");
        let newest = file("programs/PowerShell/10/pwsh.exe");
        assert_eq!(first(&vars), Some(newest));
        vars.remove("ProgramFiles");
        file("local/Microsoft/WindowsApps/Microsoft.PowerShellPreview_abc1/pwsh.exe");
        let store = file("local/Microsoft/WindowsApps/Microsoft.PowerShell_abc1/pwsh.exe");
        assert_eq!(first(&vars), Some(store));

        let git = Path::new("E:")
            .join("tools")
            .join("Git")
            .join("cmd")
            .join("git.exe");
        let all = windows(&|name| vars.get(name).cloned(), Some(&git));
        let wanted = [
            "PowerShell",
            "Windows PowerShell",
            "Git Bash",
            "Command Prompt",
            "Cygwin",
            "bash (MSYS2)",
            "Cmder",
        ];
        assert_eq!(names(&all), wanted);
        let bash = &find(&all, "Git Bash").paths[0];
        assert_eq!(
            bash.parent().unwrap().file_name(),
            Path::new(r"Git\bin").file_name()
        );
        assert!(find(&all, "Cygwin").is_open && !find(&all, "Git Bash").is_open);
        let (path, is_open) = find(&all, "Cmder").needs.clone().unwrap();
        assert!(is_open && path.display().to_string().starts_with(r"D:\cmder"));
        vars.insert("CMDER_ROOT", folder("cmder"));
        let all = windows(&|name| vars.get(name).cloned(), None);
        assert!(!find(&all, "Cmder").needs.as_ref().unwrap().1);
    }
}
