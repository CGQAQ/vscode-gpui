//! Git for the library of VS Code in the extension host, which reads what it
//! says on its own.
use super::{create::end, tool::*, *};
use std::{
    io::Write,
    process::{Child, Output},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    time::Duration,
};

/// More than this is no text that an extension could want.
const MOST: usize = 256 * 1024 * 1024;

#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) struct Said {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

enum Part {
    Out(Vec<u8>),
    /// Something new, or everything if nobody listens.
    Err(Vec<u8>),
    Closed,
}

fn read_all(
    mut pipe: impl Read + Send + 'static,
    parts: mpsc::Sender<Part>,
    part: fn(Vec<u8>) -> Part,
) {
    std::thread::spawn(move || {
        let mut bytes = vec![0; 64 * 1024];
        while let Ok(count @ 1..) = pipe.read(&mut bytes) {
            if parts.send(part(bytes[..count].to_vec())).is_err() {
                return;
            }
        }
        let _ = parts.send(Part::Closed);
    });
}

/// Read what a program says until it ends, or until somebody stops it.
fn follow(
    mut child: Child,
    stop: &AtomicBool,
    hear: Option<&dyn Fn(String)>,
) -> std::io::Result<Option<Output>> {
    let (sender, parts) = mpsc::channel();
    if let Some(pipe) = child.stdout.take() {
        read_all(pipe, sender.clone(), Part::Out);
    }
    if let Some(pipe) = child.stderr.take() {
        read_all(pipe, sender, Part::Err);
    }
    let (mut stdout, mut stderr) = (vec![], vec![]);
    let warn = |bytes: Vec<u8>, stderr: &mut Vec<u8>| match hear {
        Some(hear) => hear(String::from_utf8_lossy(&bytes).into_owned()),
        None => stderr.extend(bytes),
    };
    let mut open = 2;
    while open > 0 {
        if stop.load(Ordering::Relaxed) || stdout.len() + stderr.len() > MOST {
            end(&mut child);
            return Ok(None);
        }
        match parts.recv_timeout(Duration::from_millis(100)) {
            Ok(Part::Out(bytes)) => stdout.extend(bytes),
            Ok(Part::Err(bytes)) => warn(bytes, &mut stderr),
            Ok(Part::Closed) => open -= 1,
            Err(RecvTimeoutError::Timeout) => {
                // Something that Git has started can keep the pipes, such
                // as a process that watches files.
                if child.try_wait()?.is_some() {
                    while let Ok(part) = parts.recv_timeout(Duration::from_millis(200)) {
                        match part {
                            Part::Out(bytes) => stdout.extend(bytes),
                            Part::Err(bytes) => warn(bytes, &mut stderr),
                            Part::Closed => {}
                        }
                    }
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait()?;
    Ok(Some(Output {
        status,
        stdout,
        stderr,
    }))
}

/// The same as `Command::output`, but somebody can stop it.
pub(super) fn output(mut git: Command, stop: &AtomicBool) -> std::io::Result<Option<Output>> {
    git.stdout(Stdio::piped()).stderr(Stdio::piped());
    follow(git.spawn()?, stop, None)
}

/// The variables that an extension may set, and to what.
fn may_set(name: &str, value: &str) -> bool {
    match name {
        // Any other editor would be a program that nobody has chosen.
        "GIT_EDITOR" => value == "true",
        "GIT_OPTIONAL_LOCKS" => matches!(value, "0" | "1"),
        "GIT_HTTP_USER_AGENT" => true,
        _ => false,
    }
}

impl Tool {
    /// Run Git to its end, or until somebody stops it. With `hear` errors
    /// arrive while it runs, such as the progress of a clone.
    pub fn talk<'a>(
        &self,
        args: &[String],
        env: impl IntoIterator<Item = (&'a String, &'a String)>,
        input: Option<Vec<u8>>,
        stop: &AtomicBool,
        hear: Option<&dyn Fn(String)>,
    ) -> std::io::Result<Option<Said>> {
        let mut git = self.command();
        git.args(args);
        git.envs(env.into_iter().filter(|(name, value)| may_set(name, value)));
        git.stdout(Stdio::piped()).stderr(Stdio::piped());
        if input.is_some() {
            git.stdin(Stdio::piped());
        }
        let mut child = git.spawn()?;
        if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
            // Git can write before it has read all.
            std::thread::spawn(move || stdin.write_all(&input));
        }
        let said = follow(child, stop, hear)?.map(|output| Said {
            code: output.status.code(),
            stdout: output.stdout,
            stderr: output.stderr,
        });
        Ok(said)
    }

    /// The program itself, and its version.
    pub fn program(&self) -> Option<(PathBuf, String)> {
        let said = self.talk(
            &["--version".into()],
            [],
            None,
            &AtomicBool::new(false),
            None,
        );
        let text = String::from_utf8(said.ok()??.stdout).ok()?;
        let version = text.trim().strip_prefix("git version ")?.to_owned();
        Some((program::path()?, version))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::BTreeMap};

    fn args(all: &[&str]) -> Vec<String> {
        all.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn git_reads_and_says_as_much_as_there_is() {
        let (_dir, root, _) = tool::tests::repo();
        let tool = Tool::outside(&root);
        let never = AtomicBool::new(false);
        // Both directions are larger than any pipe.
        let text = "All work and no play makes a long file.\n".repeat(20_000);
        let hash = ["hash-object", "-w", "--stdin"];
        let said = tool.talk(&args(&hash), [], Some(text.clone().into()), &never, None);
        let said = said.unwrap().unwrap();
        assert_eq!(said.code, Some(0));
        let id = String::from_utf8(said.stdout).unwrap();
        let show = args(&["cat-file", "blob", id.trim()]);
        let said = tool.talk(&show, [], None, &never, None).unwrap().unwrap();
        assert!(said.stdout == text.as_bytes() && said.stderr.is_empty());

        let wrong = args(&["cat-file", "blob", "HEAD:missing"]);
        let said = tool.talk(&wrong, [], None, &never, None).unwrap().unwrap();
        assert_eq!(said.code, Some(128));
        assert!(said.stderr.starts_with(b"fatal: "));
        let heard = RefCell::new(String::new());
        let hear = |text: String| *heard.borrow_mut() += &text;
        let said = tool.talk(&wrong, [], None, &never, Some(&hear)).unwrap();
        assert!(said.unwrap().stderr.is_empty() && heard.borrow().starts_with("fatal: "));

        let stop = AtomicBool::new(true);
        assert_eq!(tool.talk(&show, [], None, &stop, None).unwrap(), None);
        let stopped = Tool::outside(&root).stopping(Some(Arc::new(stop)));
        let error = stopped.run(&["cat-file", "blob", id.trim()]).unwrap_err();
        assert_eq!(error.reason, Reason::Stopped);
        let goes_on = Tool::outside(&root).stopping(Some(Default::default()));
        assert_eq!(goes_on.run(&["cat-file", "blob", id.trim()]).unwrap(), text);
        let (path, version) = tool.program().unwrap();
        assert!(path.is_absolute() && path.is_file(), "{path:?}");
        assert!(version.starts_with(|first: char| first.is_ascii_digit()));
    }

    #[test]
    fn only_some_variables_reach_git() {
        let (_dir, root, _) = tool::tests::repo();
        let tool = Tool::outside(&root);
        let ask = args(&["var", "GIT_EDITOR"]);
        let editor = |value: &str| {
            let env = BTreeMap::from([("GIT_EDITOR".to_string(), value.to_string())]);
            let said = tool.talk(&ask, &env, None, &AtomicBool::new(false), None);
            String::from_utf8(said.unwrap().unwrap().stdout).unwrap()
        };
        assert_eq!(editor("true").trim(), "true");
        assert_ne!(editor("other").trim(), "other");
        assert!(may_set("GIT_OPTIONAL_LOCKS", "0") && !may_set("GIT_OPTIONAL_LOCKS", "x"));
        for name in ["GIT_ASKPASS", "GIT_DIR", "GIT_SSH_COMMAND", "PATH"] {
            assert!(!may_set(name, "x"), "{name}");
        }
    }
}
