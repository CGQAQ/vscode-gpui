//! The processes that a program started, with their CPU and memory.
use anyhow::{Context as _, Result, ensure};
use std::{collections::HashMap, time::Instant};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Process {
    pub id: u32,
    pub parent: u32,
    /// The program with its arguments, or its name alone.
    pub command: String,
    /// Percent of the whole computer on Windows, and of one core elsewhere.
    pub load: f64,
    /// The memory it uses now, in bytes.
    pub memory: u64,
    /// Tells it from a later process with the same id.
    pub started: String,
    /// CPU time until now, where the load has to be measured.
    time: u64,
}

/// What was there at the last look. The load is what happened since then.
#[derive(Default)]
pub struct Before {
    times: HashMap<(u32, String), u64>,
    at: Option<Instant>,
}

/// This process and all below it. The parent of each comes before it.
pub fn list(root: u32, before: &mut Before) -> Result<Vec<Process>> {
    let mut found = below(all()?, root);
    ensure!(!found.is_empty(), "Process {root} is gone.");
    measure(&mut found, before);
    Ok(found)
}

fn below(all: Vec<Entry>, root: u32) -> Vec<Process> {
    let mut children = HashMap::<u32, Vec<Entry>>::new();
    let mut open = vec![];
    for entry in all {
        if entry.id == root {
            open.push(entry);
        } else if entry.id != entry.parent {
            children.entry(entry.parent).or_default().push(entry);
        }
    }
    let mut found: Vec<Process> = vec![];
    while let Some(entry) = open.pop() {
        let Some(process) = details(entry) else {
            continue;
        };
        let mut next = children.remove(&process.id).unwrap_or_default();
        next.sort_by_key(|entry| std::cmp::Reverse(entry.id));
        // An id can be used again: a child is never older than its parent.
        next.retain(|entry| !older(entry.id, &process));
        open.extend(next);
        found.push(process);
    }
    found
}

fn measure(found: &mut [Process], before: &mut Before) {
    let now = Instant::now();
    let passed = before.at.map(|at| now.duration_since(at).as_secs_f64());
    let cores = std::thread::available_parallelism().map_or(1, |count| count.get());
    let key = |process: &Process| (process.id, process.started.clone());
    if cfg!(windows) {
        for process in found.iter_mut() {
            let old = before.times.get(&key(process));
            process.load = match (old, passed) {
                (Some(old), Some(passed)) if passed > 0. => {
                    let used = process.time.saturating_sub(*old) as f64 / 1e7;
                    (used / passed / cores as f64 * 100.).min(100.)
                }
                _ => 0.,
            };
        }
    }
    before.times = found.iter().map(|p| (key(p), p.time)).collect();
    before.at = Some(now);
}

#[cfg(windows)]
use windows_processes::{Entry, all, details, older, terminate};

/// Whether the first process started before the second one. Then it can't be
/// its child, even if it has its number as the one of its parent: Windows gives
/// the number of an ended process to a new one.
#[cfg(windows)]
pub fn was_before(id: u32, other: u32) -> bool {
    use windows_processes::created;
    matches!((created(id), created(other)), (Some(own), Some(other)) if own < other)
}

/// Other systems give the children of an ended process to another one.
#[cfg(unix)]
pub fn was_before(_: u32, _: u32) -> bool {
    false
}

#[cfg(windows)]
mod windows_processes {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::{
        Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation},
        Win32::{
            Foundation::{FILETIME, HANDLE, UNICODE_STRING},
            System::{
                Diagnostics::ToolHelp::{
                    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                    TH32CS_SNAPPROCESS,
                },
                ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
                Threading::{
                    GetProcessTimes, OpenProcess, PROCESS_ACCESS_RIGHTS,
                    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess,
                },
            },
        },
    };

    pub(super) struct Entry {
        pub id: u32,
        pub parent: u32,
        name: String,
    }

    pub(super) fn all() -> Result<Vec<Entry>> {
        let mut all = vec![];
        // SAFETY: the snapshot is a new handle that nothing else owns, and
        // every entry is written into a structure that knows its size.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
                .context("Windows gave no list of processes")?;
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
                all.push(Entry {
                    id: entry.th32ProcessID,
                    parent: entry.th32ParentProcessID,
                    name: String::from_utf16_lossy(&name[..len.unwrap_or(name.len())]),
                });
                found = Process32NextW(handle, &mut entry);
            }
        }
        Ok(all)
    }

    fn open(id: u32, rights: PROCESS_ACCESS_RIGHTS) -> Result<OwnedHandle> {
        // SAFETY: the handle is new and nothing else owns it.
        unsafe {
            let handle = OpenProcess(rights, false, id)?;
            Ok(OwnedHandle::from_raw_handle(handle.0))
        }
    }

    /// When it started, and the CPU time until now, in units of 100 ns.
    fn times(process: &OwnedHandle) -> Option<(u64, u64)> {
        let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
        // SAFETY: the handle is open and all four places are valid.
        unsafe {
            GetProcessTimes(
                HANDLE(process.as_raw_handle()),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            )
            .ok()?;
        }
        let value =
            |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
        Some((value(created), value(kernel) + value(user)))
    }

    fn memory(process: &OwnedHandle) -> Option<u64> {
        let mut counters = PROCESS_MEMORY_COUNTERS::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        // SAFETY: the handle is open and the size is that of the structure.
        let ok = unsafe {
            K32GetProcessMemoryInfo(HANDLE(process.as_raw_handle()), &mut counters, size)
        };
        ok.as_bool().then_some(counters.WorkingSetSize as u64)
    }

    fn command(process: &OwnedHandle) -> Option<String> {
        let handle = HANDLE(process.as_raw_handle());
        let mut size = 0;
        // SAFETY: without room it only says how much it needs.
        unsafe {
            let _ = NtQueryInformationProcess(
                handle,
                ProcessCommandLineInformation,
                std::ptr::null_mut(),
                0,
                &mut size,
            );
        }
        if size == 0 || size > 1 << 20 {
            return None;
        }
        // Numbers of 8 bytes keep the structure at the start aligned.
        let mut room = vec![0u64; size as usize / 8 + 1];
        // SAFETY: the room has at least `size` bytes. On success it starts
        // with a string whose text lies in the same room.
        unsafe {
            NtQueryInformationProcess(
                handle,
                ProcessCommandLineInformation,
                room.as_mut_ptr().cast(),
                size,
                &mut size,
            )
            .ok()
            .ok()?;
            let text = &*room.as_ptr().cast::<UNICODE_STRING>();
            if text.Buffer.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(text.Buffer.0, usize::from(text.Length) / 2);
            Some(String::from_utf16_lossy(units))
        }
    }

    pub(super) fn details(entry: Entry) -> Option<Process> {
        let process = open(entry.id, PROCESS_QUERY_LIMITED_INFORMATION).ok();
        let (created, time) = process.as_ref().and_then(times).unwrap_or_default();
        let command = process.as_ref().and_then(command);
        Some(Process {
            id: entry.id,
            parent: entry.parent,
            command: command
                .filter(|text| !text.is_empty())
                .unwrap_or(entry.name),
            load: 0.,
            memory: process.as_ref().and_then(memory).unwrap_or_default(),
            started: created.to_string(),
            time,
        })
    }

    pub(super) fn created(id: u32) -> Option<u64> {
        let process = open(id, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
        times(&process).map(|(created, _)| created)
    }

    pub(super) fn older(id: u32, parent: &Process) -> bool {
        let parent = parent.started.parse::<u64>().ok();
        matches!((created(id), parent), (Some(own), Some(parent)) if own < parent)
    }

    /// Checks and stops the process through one handle, so that no other
    /// process can get the same id in between.
    pub(super) fn terminate(id: u32, started: &str) -> Result<()> {
        let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE;
        let process = open(id, rights).with_context(|| format!("Cannot stop process {id}"))?;
        let created = times(&process).map(|(created, _)| created.to_string());
        ensure!(
            created.as_deref() == Some(started),
            "Process {id} is another one now."
        );
        // SAFETY: the handle is open and may stop the process.
        unsafe { TerminateProcess(HANDLE(process.as_raw_handle()), 1) }
            .with_context(|| format!("Cannot stop process {id}"))
    }
}

#[cfg(any(unix, test))]
mod unix_processes {
    use super::*;

    /// One process in each line: its number, that of its parent, percent,
    /// kilobytes, five words for its start, and the command.
    pub(super) fn listed(text: &str) -> Vec<Process> {
        let line = |line: &str| {
            let mut rest = line;
            let mut word = || {
                rest = rest.trim_start();
                let end = rest.find(char::is_whitespace)?;
                let (word, next) = rest.split_at(end);
                rest = next;
                Some(word)
            };
            let (id, parent) = (word()?.parse().ok()?, word()?.parse().ok()?);
            let load = word()?.replace(',', ".").parse().ok()?;
            let memory = word()?.parse::<u64>().ok()? * 1024;
            let started = (0..5).map(|_| word()).collect::<Option<Vec<_>>>()?;
            Some(Process {
                id,
                parent,
                load,
                memory,
                started: started.join(" "),
                command: rest.trim().to_owned(),
                time: 0,
            })
        };
        text.lines().filter_map(line).collect()
    }
}

#[cfg(unix)]
type Entry = Process;

#[cfg(unix)]
fn all() -> Result<Vec<Entry>> {
    let output = std::process::Command::new("/bin/ps")
        .env("LC_ALL", "C")
        // Otherwise macOS cuts the lines.
        .args(["-ax", "-ww", "-o", "pid=,ppid=,pcpu=,rss=,lstart=,args="])
        .output()
        .context("Cannot run /bin/ps")?;
    let found = unix_processes::listed(&String::from_utf8_lossy(&output.stdout));
    // It lists itself as well.
    Ok(found
        .into_iter()
        .filter(|process| !process.command.starts_with("/bin/ps -ax"))
        .collect())
}

#[cfg(unix)]
fn details(entry: Entry) -> Option<Process> {
    Some(entry)
}

/// The system gives the children of a process that ended to another one.
#[cfg(unix)]
fn older(_: u32, _: &Process) -> bool {
    false
}

/// Stops a process that `root` started, directly or not, if it is still the
/// same one. `force` leaves it no time to finish.
pub fn stop(root: u32, target: &Process, force: bool) -> Result<()> {
    ensure!(target.id != root, "This is the app itself.");
    let found = below(all()?, root);
    ensure!(
        found
            .iter()
            .any(|p| p.id == target.id && p.started == target.started),
        "Process {} has ended.",
        target.id
    );
    #[cfg(windows)]
    {
        let _ = force;
        terminate(target.id, &target.started)
    }
    #[cfg(unix)]
    {
        let signal = if force { libc::SIGKILL } else { libc::SIGTERM };
        // Zero and negative numbers would mean whole groups of processes.
        let id = i32::try_from(target.id).ok().filter(|id| *id > 1);
        let id = id.context("This is not a process that can be stopped.")?;
        // SAFETY: a plain system call with a positive id.
        let result = unsafe { libc::kill(id, signal) };
        ensure!(
            result == 0,
            "Cannot stop process {}. {}",
            target.id,
            std::io::Error::last_os_error()
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_ps_prints() {
        let all = unix_processes::listed(
            "    1     0   0.3  12288 Thu Dec 24 01:02:03 2026 /sbin/launchd\n\
             \x20 40     1  12,5   1024 Thu Dec 24 01:02:04 2026 /opt/My App --type=x  y\n\
             broken line\n",
        );
        assert_eq!(all.len(), 2);
        assert_eq!(
            (all[0].id, all[0].parent, all[0].memory),
            (1, 0, 12_582_912)
        );
        assert_eq!(all[1].load, 12.5);
        assert_eq!(all[1].started, "Thu Dec 24 01:02:04 2026");
        assert_eq!(all[1].command, "/opt/My App --type=x  y");
    }

    #[test]
    fn finds_measures_and_stops_only_what_it_started() {
        let own = std::process::id();
        let mut child = if cfg!(windows) {
            let mut command = std::process::Command::new("cmd.exe");
            command.args(["/d", "/k", "title waits"]);
            command
        } else {
            std::process::Command::new("cat")
        }
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
        let mut before = Before::default();
        let found = list(own, &mut before).unwrap();
        assert_eq!(found[0].id, own);
        assert!(found[0].memory > 1 << 20, "{:?}", found[0]);
        // Something to measure between two looks.
        let end = Instant::now() + std::time::Duration::from_millis(300);
        while Instant::now() < end {
            std::hint::black_box((0..1000).sum::<u64>());
        }
        let found = list(own, &mut before).unwrap();
        if cfg!(windows) {
            assert!(
                found[0].load > 0. && found[0].load <= 100.,
                "{:?}",
                found[0]
            );
        }
        let process = found.iter().find(|p| p.id == child.id()).unwrap();
        assert_eq!(process.parent, own);
        let part = if cfg!(windows) { "title waits" } else { "cat" };
        assert!(process.command.contains(part), "{}", process.command);

        // Not itself, not one from before, not one that others started.
        assert!(stop(own, &found[0], true).is_err());
        let other = Process {
            started: "1".into(),
            ..process.clone()
        };
        assert!(stop(own, &other, true).is_err());
        assert!(stop(child.id(), &found[0], true).is_err());
        assert!(child.try_wait().unwrap().is_none());
        stop(own, process, false).unwrap();
        child.wait().unwrap();
        assert!(stop(own, process, false).is_err());
    }
}
