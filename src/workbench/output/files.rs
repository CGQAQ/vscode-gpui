//! Logs on disk. Each start of the app has a folder, with one in it for each
//! window. Only the last ones stay, as in VS Code.
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{OnceLock, mpsc},
    time::Duration,
};

/// How many starts keep their logs, with this one.
const KEPT: usize = 10;
/// A longer file starts again. The old text stays in a second file.
const MAX_BYTES: u64 = 5 * 1024 * 1024;

enum Job {
    Append(PathBuf, String),
    Empty(PathBuf),
    /// Answers when everything before it is on the disk.
    Tell(mpsc::Sender<()>),
}

/// The logs of one window.
pub(super) struct Files {
    /// The folder of the window.
    pub folder: PathBuf,
    jobs: mpsc::Sender<Job>,
}

/// The name of a start, such as 20260102T100000.
fn is_session(name: &str) -> bool {
    let digits = |text: &str| text.bytes().all(|c| c.is_ascii_digit());
    name.len() == 15
        && name.is_char_boundary(8)
        && name
            .split_once('T')
            .is_some_and(|(day, time)| day.len() == 8 && digits(day) && digits(time))
}

/// The folders of all starts, the last one first.
pub(super) fn sessions(all: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(all).into_iter().flatten().flatten();
    let mut found: Vec<_> = entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| entry.file_name().to_str().is_some_and(is_session))
        .map(|entry| entry.path())
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found
}

/// The logs in the folder of a start, by name.
pub(super) fn logs(session: &Path) -> Vec<PathBuf> {
    fn add(folder: &Path, depth: usize, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let kind = entry.file_type();
            if kind.as_ref().is_ok_and(|kind| kind.is_file()) {
                found.push(entry.path());
            } else if depth > 0 && kind.is_ok_and(|kind| kind.is_dir()) {
                add(&entry.path(), depth - 1, found);
            }
        }
    }
    let mut found = vec![];
    // Window, extensions, one extension and a folder of its own.
    add(session, 4, &mut found);
    found.sort();
    found
}

/// A label as the name of a file.
pub(super) fn file_name(label: &str) -> String {
    let name: String = label
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .take(80)
        .collect();
    // Windows keeps some names for devices.
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let device = ["con", "prn", "aux", "nul"].contains(&stem.to_lowercase().as_str())
        || stem.len() == 4
            && ["com", "lpt"].contains(&stem.get(..3).unwrap_or_default().to_lowercase().as_str());
    match device || name.trim_matches(['.', ' ']).is_empty() {
        true => format!("_{name}"),
        false => name,
    }
}

fn append(path: &Path, text: &str) -> io::Result<()> {
    let open = || OpenOptions::new().create(true).append(true).open(path);
    let mut file = open().or_else(|_| {
        fs::create_dir_all(path.parent().unwrap_or(path))?;
        open()
    })?;
    file.write_all(text.as_bytes())?;
    if file.metadata()?.len() > MAX_BYTES {
        drop(file);
        fs::rename(path, path.with_extension("1.log"))?;
    }
    Ok(())
}

fn work(jobs: mpsc::Receiver<Job>) {
    while let Ok(first) = jobs.recv() {
        // Many small texts become one write.
        let mut texts: Vec<(PathBuf, String)> = vec![];
        let mut places: HashMap<PathBuf, usize> = HashMap::new();
        let mut waiting = vec![];
        for job in std::iter::once(first).chain(jobs.try_iter().take(1000)) {
            match job {
                Job::Append(path, text) => match places.get(&path) {
                    Some(&ix) => texts[ix].1.push_str(&text),
                    None => {
                        places.insert(path.clone(), texts.len());
                        texts.push((path, text));
                    }
                },
                Job::Empty(path) => {
                    if let Some(&ix) = places.get(&path) {
                        texts[ix].1.clear();
                    }
                    if path.exists() {
                        let _ = fs::write(&path, "");
                    }
                }
                Job::Tell(sender) => waiting.push(sender),
            }
        }
        for (path, text) in texts.iter().filter(|(_, text)| !text.is_empty()) {
            // A full disk must not stop the app.
            let _ = append(path, text);
        }
        for sender in waiting {
            let _ = sender.send(());
        }
    }
}

impl Files {
    pub fn new(profile: &Path) -> Self {
        static SESSION: OnceLock<PathBuf> = OnceLock::new();
        let all = profile.join("logs");
        let mut first = false;
        let session = SESSION.get_or_init(|| {
            first = true;
            let now = jiff::Zoned::now().strftime("%Y%m%dT%H%M%S");
            all.join(now.to_string())
        });
        let files = Self::in_session(session);
        if first {
            std::thread::spawn(move || clean(&all));
        }
        files
    }

    fn in_session(session: &Path) -> Self {
        let _ = fs::create_dir_all(session);
        let mut number = 1;
        let folder = loop {
            let folder = session.join(format!("window{number}"));
            match fs::create_dir(&folder) {
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => number += 1,
                _ => break folder,
            }
        };
        let (jobs, receiver) = mpsc::channel();
        std::thread::spawn(move || work(receiver));
        Self { folder, jobs }
    }

    /// What extensions log, and where they can put their own logs.
    pub fn extensions(&self) -> PathBuf {
        self.folder.join("exthost")
    }

    /// The file for a channel of an extension.
    pub fn path(&self, extension: &str, label: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
        let folder = match extension {
            "" => self.folder.clone(),
            id => self.extensions().join(file_name(id)),
        };
        let name = file_name(label);
        let mut path = folder.join(format!("{name}.log"));
        for number in 2.. {
            if !taken(&path) {
                break;
            }
            path = folder.join(format!("{name} {number}.log"));
        }
        path
    }

    pub fn append(&self, path: &Path, text: String) {
        let _ = self.jobs.send(Job::Append(path.to_owned(), text));
    }

    pub fn empty(&self, path: &Path) {
        let _ = self.jobs.send(Job::Empty(path.to_owned()));
    }

    /// Wait until the files have everything.
    pub fn wait(&self) {
        let (sender, receiver) = mpsc::channel();
        if self.jobs.send(Job::Tell(sender)).is_ok() {
            let _ = receiver.recv_timeout(Duration::from_secs(2));
        }
    }
}

/// Remove the logs of old starts.
fn clean(all: &Path) {
    for old in sessions(all).into_iter().skip(KEPT) {
        let _ = fs::remove_dir_all(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_and_channels_have_their_own_files() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("20260102T100000");
        let files = Files::in_session(&session);
        let other = Files::in_session(&session);
        assert!(files.folder.ends_with("window1") && other.folder.ends_with("window2"));
        let path = files.path("me.tools", "Build: all", |_| false);
        assert!(path.ends_with("window1/exthost/me.tools/Build- all.log"));
        let second = files.path("me.tools", "Build: all", |taken| taken == path);
        assert!(second.ends_with("Build- all 2.log"));
        assert!(
            files
                .path("", "nul", |_| false)
                .ends_with("window1/_nul.log")
        );

        files.append(&path, "one\n".into());
        files.append(&second, "other\n".into());
        files.append(&path, "two\n".into());
        files.wait();
        assert_eq!(fs::read_to_string(&path).unwrap(), "one\ntwo\n");
        files.append(&path, "lost".into());
        files.empty(&path);
        files.append(&path, "three".into());
        files.wait();
        assert_eq!(fs::read_to_string(&path).unwrap(), "three");
        assert_eq!(logs(&session), [second, path]);
    }

    #[test]
    fn a_long_file_starts_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new/a.log");
        append(&path, &"x".repeat(MAX_BYTES as usize + 1)).unwrap();
        append(&path, "next").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "next");
        assert!(path.with_extension("1.log").is_file());
    }

    #[test]
    fn only_the_logs_of_old_starts_go_away() {
        let dir = tempfile::tempdir().unwrap();
        for number in 0..KEPT + 3 {
            fs::create_dir(dir.path().join(format!("20260102T1000{number:02}"))).unwrap();
        }
        // Folders with other names belong to somebody else.
        for name in ["0f3a", "20260102T1000", "20260102T10000x"] {
            fs::create_dir(dir.path().join(name)).unwrap();
        }
        clean(dir.path());
        let left = sessions(dir.path());
        assert_eq!(left.len(), KEPT);
        assert!(left[0].ends_with("20260102T100012"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), KEPT + 3);
    }
}
