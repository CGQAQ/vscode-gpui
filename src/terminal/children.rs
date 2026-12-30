//! Whether a shell runs a program now, which one, and where it is.
use crate::processes::was_before;
use std::path::PathBuf;

/// Shells and other programs that wait for commands, like the shells inside
/// them.
#[cfg(any(windows, test))]
const SHELLS: [&str; 16] = [
    "cmd",
    "powershell",
    "pwsh",
    "bash",
    "git-cmd",
    "wsl",
    "ubuntu",
    "ubuntu1804",
    "kali",
    "debian",
    "opensuse-42",
    "sles-12",
    "julia",
    "nu",
    "node",
    "xonsh",
];

struct Process {
    id: u32,
    parent: u32,
    name: String,
}

/// Whether this process started others that still run. One alone does not
/// count if its name is to be ignored.
pub fn runs_something(shell: u32, ignored: &[String]) -> bool {
    let mut all = processes();
    // A number can come back, also that of a parent.
    all.retain(|process| process.parent != shell || !was_before(process.id, shell));
    is_busy(&all, shell, ignored)
}

fn is_busy(all: &[Process], shell: u32, ignored: &[String]) -> bool {
    let mut children = all.iter().filter(|process| process.parent == shell);
    match (children.next(), children.next()) {
        (None, _) => false,
        (Some(only), None) => !ignored.iter().any(|name| name == stem(&only.name)),
        _ => true,
    }
}

/// The name of a program without its folder and its ending.
fn stem(program: &str) -> &str {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    match name.rfind('.') {
        Some(at) if at > 0 => &name[..at],
        _ => name,
    }
}

/// How a program is called in a title.
pub(super) fn short(program: &str) -> &str {
    if cfg!(windows) {
        return stem(program);
    }
    let program = match program.starts_with('/') {
        true => program.rsplit('/').next(),
        false => program.split(' ').next(),
    };
    // Shells that begin a session have a minus in front.
    program.unwrap_or_default().trim_start_matches('-')
}

/// The innermost shell, or the program that it runs. Shells inside others
/// are only known by the numbers of their parents.
#[cfg(any(windows, test))]
fn innermost(all: &[Process], shell: u32, before: fn(u32, u32) -> bool) -> Option<&str> {
    let children = |id: u32| {
        let children = all.iter().filter(move |process| process.parent == id);
        children.filter(move |process| process.name != "conhost.exe" && !before(process.id, id))
    };
    let separate = |id: u32| {
        let mut children = all.iter().filter(move |process| process.parent == id);
        children
            .next()
            .is_some_and(|first| first.name == "conhost.exe")
    };
    let mut at = all.iter().find(|process| process.id == shell)?;
    // The number of an ended process can come back and close a circle.
    for _ in 0..32 {
        if !SHELLS.contains(&stem(&at.name.to_lowercase())) {
            break;
        }
        // Those with a console of their own are not in this terminal.
        match children(at.id).find(|child| !separate(child.id)) {
            Some(child) => at = child,
            None => break,
        }
    }
    Some(stem(&at.name))
}

/// The name of the program in front. `process` is the shell on Windows, and
/// the process that has the terminal on other systems.
#[cfg(windows)]
pub(super) fn program(process: u32) -> Option<String> {
    innermost(&processes(), process, was_before).map(str::to_owned)
}

#[cfg(unix)]
pub(super) fn program(process: u32) -> Option<String> {
    let name = if cfg!(target_os = "linux") {
        let line = std::fs::read(format!("/proc/{process}/cmdline")).ok()?;
        let name = line.split(|byte| *byte == 0).next()?;
        String::from_utf8_lossy(name).into_owned()
    } else {
        let output = std::process::Command::new("/bin/ps")
            .args(["-ww", "-o", "comm=", "-p", &process.to_string()])
            .output();
        String::from_utf8_lossy(&output.ok()?.stdout)
            .trim()
            .to_owned()
    };
    let name = short(&name);
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(windows)]
fn processes() -> Vec<Process> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::{
        Foundation::HANDLE,
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
    };
    let mut all = vec![];
    // SAFETY: the snapshot is a new handle that nothing else owns, and every
    // entry is written into a structure that knows its size.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return all;
        };
        let snapshot = OwnedHandle::from_raw_handle(snapshot.0);
        let handle = HANDLE(snapshot.as_raw_handle());
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Process32FirstW(handle, &mut entry);
        while found.is_ok() {
            let name = &entry.szExeFile;
            let len = name.iter().position(|unit| *unit == 0);
            all.push(Process {
                id: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                name: String::from_utf16_lossy(&name[..len.unwrap_or(name.len())]),
            });
            found = Process32NextW(handle, &mut entry);
        }
    }
    all.retain(|process| process.id != process.parent);
    all
}

#[cfg(unix)]
fn processes() -> Vec<Process> {
    let output = std::process::Command::new("/bin/ps")
        .args(["-ax", "-ww", "-o", "pid=,ppid=,comm="])
        .output();
    output.map_or(vec![], |output| {
        listed(&String::from_utf8_lossy(&output.stdout))
    })
}

/// One process in each line: its number, that of its parent, and its name.
#[cfg(any(unix, test))]
fn listed(text: &str) -> Vec<Process> {
    text.lines()
        .filter_map(|line| {
            let (id, rest) = line.trim_start().split_once(' ')?;
            let (parent, name) = rest.trim_start().split_once(' ')?;
            Some(Process {
                id: id.parse().ok()?,
                parent: parent.parse().ok()?,
                name: name.trim().to_owned(),
            })
        })
        .filter(|process| process.id != process.parent)
        .collect()
}

/// The folder a process is in now. Windows doesn't tell.
pub(super) fn folder(process: u32) -> Option<PathBuf> {
    if cfg!(target_os = "linux") {
        std::fs::read_link(format!("/proc/{process}/cwd")).ok()
    } else if cfg!(target_os = "macos") {
        let output = std::process::Command::new("/usr/sbin/lsof")
            .args(["-OPln", "-a", "-d", "cwd", "-Fn", "-p"])
            .arg(process.to_string())
            .output();
        let text = String::from_utf8(output.ok()?.stdout).ok()?;
        text.lines()
            .find_map(|line| line.strip_prefix('n'))
            .map(PathBuf::from)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_is_busy_while_a_child_runs() {
        let all = listed(
            "    1     0 /sbin/launchd\n  40     1 /Applications/My App\n  41    40 zsh\n\
              42    41 /opt/bin/starship\n  50    40 -bash\n  51    50 node\n  52    50 starship\n\
              60    40 fish\nbroken\n",
        );
        assert_eq!(all.len(), 8);
        assert_eq!(all[1].name, "/Applications/My App");
        let ignored = ["starship".to_owned(), "bash".to_owned()];
        assert!(!is_busy(&all, 60, &ignored));
        assert!(!is_busy(&all, 41, &ignored) && is_busy(&all, 41, &[]));
        assert!(is_busy(&all, 50, &ignored));
    }

    #[test]
    fn the_innermost_shell_or_its_program_is_in_front() {
        let all = listed(
            "10 1 cmd.exe\n11 10 bash.exe\n12 11 bash.exe\n13 12 PING.EXE\n14 13 other.exe\n\
              20 1 cmd.exe\n21 20 notes.exe\n22 21 conhost.exe\n\
              30 1 powershell.exe\n31 30 notes.exe\n32 31 conhost.exe\n33 30 node.exe\n\
              40 41 cmd.exe\n41 40 cmd.exe\n\
              5 50 service.exe\n50 1 powershell.exe\n51 50 git.exe\n\
              6 60 service.exe\n60 1 powershell.exe\n",
        );
        // Lower numbers are older here.
        let innermost = |shell| innermost(&all, shell, |id, parent| id < parent);
        assert_eq!(innermost(10), Some("PING"));
        assert_eq!(innermost(20), Some("cmd"));
        assert_eq!(innermost(30), Some("node"));
        assert_eq!(innermost(40), Some("cmd"));
        assert_eq!(innermost(99), None);
        // These services had a parent with a number that came back.
        assert_eq!(innermost(50), Some("git"));
        assert_eq!(innermost(60), Some("powershell"));
    }

    #[test]
    fn titles_have_the_name_of_a_program_alone() {
        if cfg!(windows) {
            assert_eq!(short(r"C:\Windows\System32\cmd.exe"), "cmd");
            return;
        }
        for (program, name) in [
            ("/usr/bin/python3.13", "python3.13"),
            ("npm run watch", "npm"),
            ("-zsh", "zsh"),
            ("", ""),
        ] {
            assert_eq!(short(program), name);
        }
    }

    #[test]
    fn names_have_no_folder_and_no_ending() {
        for (program, name) in [
            ("bash.exe", "bash"),
            (r"C:\Program Files\oh-my-posh.exe", "oh-my-posh"),
            ("/usr/bin/python3.13", "python3"),
            (".hidden", ".hidden"),
            ("zsh", "zsh"),
        ] {
            assert_eq!(stem(program), name);
        }
    }

    #[test]
    fn finds_a_real_child() {
        let own = std::process::id();
        let mut child = if cfg!(windows) {
            std::process::Command::new("cmd.exe")
        } else {
            std::process::Command::new("cat")
        };
        let mut child = child
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let all = processes();
        let found = all.iter().find(|process| process.id == child.id()).unwrap();
        assert_eq!(found.parent, own);
        assert_eq!(stem(&found.name), if cfg!(windows) { "cmd" } else { "cat" });
        assert!(is_busy(&all, own, &[]) && !is_busy(&all, child.id(), &[]));
        assert!(runs_something(own, &[]) && !runs_something(child.id(), &[]));
        assert!(!was_before(child.id(), own));
        assert_eq!(was_before(own, child.id()), cfg!(windows));
        let name = program(child.id());
        assert_eq!(
            name.as_deref(),
            Some(if cfg!(windows) { "cmd" } else { "cat" })
        );
        drop(child.stdin.take());
        child.wait().unwrap();
        if cfg!(target_os = "linux") {
            assert_eq!(folder(own), std::env::current_dir().ok());
        }
    }
}
