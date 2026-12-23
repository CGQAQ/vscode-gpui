//! Whether a shell runs a program now, and where it is.
use std::path::PathBuf;

struct Process {
    id: u32,
    parent: u32,
    name: String,
}

/// Whether this process started others that still run. One alone does not
/// count if its name is to be ignored.
pub(super) fn runs_something(shell: u32, ignored: &[String]) -> bool {
    is_busy(&processes(), shell, ignored)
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
        .args(["-ax", "-o", "pid=,ppid=,comm="])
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
        drop(child.stdin.take());
        child.wait().unwrap();
        if cfg!(target_os = "linux") {
            assert_eq!(folder(own), std::env::current_dir().ok());
        }
    }
}
