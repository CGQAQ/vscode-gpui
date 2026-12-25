//! New repositories: in a folder that is there, or as a copy of another one.
use super::{tool::*, *};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    time::Duration,
};

/// How much of what Git says is kept.
const MOST: usize = 64 * 1024;

/// The folder for a repository has the last part of its address as its name.
fn folder_name(url: &str) -> String {
    let url = url.trim_end_matches(['/', '\\']);
    let last = url.rsplit(['/', '\\', ':']).next().unwrap_or_default();
    let name = percent_encoding::percent_decode_str(last).decode_utf8_lossy();
    let name = name.strip_suffix(".git").unwrap_or(&name);
    if matches!(name, "" | "." | "..") || name.contains(['/', '\\', ':']) {
        return "repository".into();
    }
    name.to_owned()
}

/// A folder that does not exist yet, if that is not too hard to find.
fn free_folder(parent: &Path, name: &str) -> PathBuf {
    let mut path = parent.join(name);
    for count in 1..20 {
        if !files::exists(&path) {
            break;
        }
        path = parent.join(format!("{name}-{count}"));
    }
    path
}

/// How far a clone is, of 100. Git counts each of its steps on its own.
fn percent(line: &str) -> Option<u32> {
    let steps = [
        ("Counting objects:", 0, 10),
        ("Compressing objects:", 10, 10),
        ("Receiving objects:", 20, 40),
        ("Resolving deltas:", 60, 40),
    ];
    steps.into_iter().find_map(|(step, start, share)| {
        let (_, rest) = line.split_once(step)?;
        let (count, _) = rest.split_once('%')?;
        let count: u32 = count.trim().parse().ok()?;
        Some(start + count.min(100) * share / 100)
    })
}

/// End a program with all that it has started.
pub(super) fn end(child: &mut Child) {
    match child.here() {
        Some(child) => end_here(child),
        None => {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn end_here(child: &mut std::process::Child) {
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        use std::os::windows::process::CommandExt;
        let kill = PathBuf::from(root).join("System32").join("taskkill.exe");
        let _ = std::process::Command::new(kill)
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(0x08000000)
            .status();
    }
    #[cfg(unix)]
    {
        // SAFETY: nobody has waited for this child yet, so it owns its ID.
        unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
        // Git removes what it has made.
        for _ in 0..30 {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn failed(what: &str, error: impl std::fmt::Display) -> Failure {
    Failure::new(String::new(), format!("{what} {error}"))
}

/// A repository to copy from somewhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Copying {
    url: String,
    to: PathBuf,
    recursive: bool,
    pub env: Vec<(&'static str, String)>,
}

impl Copying {
    pub fn new(url: &str, parent: &Path, recursive: bool) -> Self {
        // Other programs show an address with its spaces.
        let url = if url.contains("://") {
            url.replace(' ', "%20")
        } else {
            url.to_owned()
        };
        Self {
            to: free_folder(parent, &folder_name(&url)),
            url,
            recursive,
            env: vec![],
        }
    }

    /// Returns where the copy is, or nothing if somebody has stopped it.
    pub fn run(self, stop: &AtomicBool, report: impl Fn(u32)) -> Done<Option<PathBuf>> {
        let parent = self.to.parent().unwrap_or(&self.to);
        files::create_dir_all(parent)
            .map_err(|error| failed("Could not make the folder.", error))?;
        let is_new = !files::exists(&self.to);
        let mut git = Tool::outside(parent).asking(self.env.clone()).command();
        git.args(["clone", "--progress"]);
        if self.recursive {
            git.arg("--recursive");
        }
        let git = git.arg("--").arg(&self.url).arg(&self.to);
        let git = git.stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = git
            .spawn()
            .map_err(|error| failed("Could not start Git.", error))?;
        let mut pipe = child.stderr.take().unwrap();
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut bytes, mut line) = ([0; 4096], vec![]);
            while let Ok(count @ 1..) = pipe.read(&mut bytes) {
                for byte in &bytes[..count] {
                    if !matches!(byte, b'\r' | b'\n') {
                        line.push(*byte);
                    } else if !line.is_empty() && sender.send(std::mem::take(&mut line)).is_err() {
                        return;
                    }
                }
            }
            let _ = sender.send(line);
        });
        let mut said = String::new();
        let mut hear = |line: Vec<u8>| {
            let line = String::from_utf8_lossy(&line);
            if let Some(percent) = percent(&line) {
                report(percent);
            } else if !line.starts_with("Cloning into ") && said.len() + line.len() < MOST {
                said += line.strip_prefix("ERROR: ").unwrap_or(&line);
                said.push('\n');
            }
        };
        let status = loop {
            if stop.load(Ordering::Relaxed) {
                end(&mut child);
                if is_new {
                    // Nobody but Git has put something there.
                    let _ = files::remove_dir_all(&self.to);
                }
                return Ok(None);
            }
            match lines.recv_timeout(Duration::from_millis(100)) {
                Ok(line) => hear(line),
                Err(RecvTimeoutError::Disconnected) => break child.wait(),
                Err(RecvTimeoutError::Timeout) => match child.try_wait() {
                    Ok(None) => {}
                    Ok(Some(status)) => break Ok(status),
                    Err(error) => break Err(error),
                },
            }
        };
        lines.try_iter().for_each(&mut hear);
        match status {
            Ok(status) if status.success() => Ok(Some(self.to)),
            Ok(_) => Err(Failure::new(String::new(), said)),
            Err(error) => Err(failed("Git did not finish.", error)),
        }
    }
}

impl Tool {
    /// Make a repository of a folder. Without a name Git chooses the branch.
    pub fn init(folder: &Path, branch: &str) -> Done {
        let mut args = vec!["init"];
        if !branch.is_empty() {
            args.extend(["-b", branch]);
        }
        Self::outside(folder).run(&args).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::fs;

    #[test]
    fn folders_have_the_name_of_the_repository() {
        for (url, name) in [
            ("https://example.invalid/a/tool.git", "tool"),
            ("https://example.invalid/a/tool/", "tool"),
            ("git@example.invalid:a/tool.git", "tool"),
            ("git@example.invalid:tool.git", "tool"),
            ("C:\\work\\my tool", "my tool"),
            ("https://example.invalid/my%20tool.git", "my tool"),
            ("https://example.invalid/%2e%2e", "repository"),
            ("https://example.invalid/a%2Fb", "repository"),
            ("..", "repository"),
            ("/", "repository"),
        ] {
            assert_eq!(folder_name(url), name, "{url}");
        }
    }

    #[test]
    fn a_taken_folder_gets_a_number() {
        let dir = tempfile::tempdir().unwrap();
        let free = |name| free_folder(dir.path(), name);
        assert_eq!(free("a"), dir.path().join("a"));
        fs::create_dir(dir.path().join("a")).unwrap();
        assert_eq!(free("a"), dir.path().join("a-1"));
        fs::write(dir.path().join("a-1"), "").unwrap();
        assert_eq!(free("a"), dir.path().join("a-2"));
    }

    #[test]
    fn the_steps_of_a_clone_make_one_hundred() {
        assert_eq!(percent("remote: Counting objects:  50% (1/2)"), Some(5));
        assert_eq!(
            percent("remote: Compressing objects: 100% (2/2), done."),
            Some(20)
        );
        assert_eq!(percent("Receiving objects:   5% (1/20)"), Some(22));
        assert_eq!(
            percent("Resolving deltas: 100% (3/3), completed with 1 local object."),
            Some(100)
        );
        assert_eq!(percent("Cloning into 'a'..."), None);
        assert_eq!(percent("Resolving deltas: many"), None);
    }

    #[test]
    fn makes_a_repository_with_a_branch() {
        let dir = tempfile::tempdir().unwrap();
        let head = |name: &str| fs::read_to_string(dir.path().join(name).join(".git/HEAD"));
        for name in ["named", "usual"] {
            fs::create_dir(dir.path().join(name)).unwrap();
        }
        Tool::init(&dir.path().join("named"), "trunk").unwrap();
        assert_eq!(head("named").unwrap(), "ref: refs/heads/trunk\n");
        Tool::init(&dir.path().join("usual"), "").unwrap();
        assert!(head("usual").unwrap().starts_with("ref: refs/heads/"));
    }

    #[test]
    fn copies_a_repository_and_says_how_far_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let (_, _, remote) = fixture::seed(dir.path());
        // A plain path would only copy files.
        let url = url::Url::from_file_path(&remote).unwrap();
        let copying = Copying::new(url.as_str(), &dir.path().join("new/place"), true);
        assert_eq!(copying.to, dir.path().join("new/place/bare"));
        let seen = RefCell::new(vec![]);
        let done = copying.run(&AtomicBool::new(false), |at| seen.borrow_mut().push(at));
        let to = done.unwrap().unwrap();
        assert_eq!(fs::read_to_string(to.join("file")).unwrap(), "initial");
        let seen = seen.into_inner();
        assert!(
            seen.is_sorted() && seen.last() >= Some(&60),
            "{seen:?} should end near 100"
        );
        let wrong = Copying::new(&format!("{url}x"), &dir.path().join("new"), false);
        let error = wrong.run(&AtomicBool::new(false), |_| {}).unwrap_err();
        assert!(!error.stderr.contains("Cloning into"), "{error:?}");
        assert!(error.text().starts_with("Git: fatal: "), "{error:?}");
        assert!(!dir.path().join("new/bare.gitx").exists());
    }

    #[test]
    fn a_stopped_copy_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (_, _, remote) = fixture::seed(dir.path());
        let copying = Copying::new(remote.to_str().unwrap(), dir.path(), false);
        let to = copying.to.clone();
        assert_eq!(copying.run(&AtomicBool::new(true), |_| {}).unwrap(), None);
        assert!(!to.exists());
    }
}
