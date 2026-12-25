//! Git as a program on the computer of its folder. The names are those of
//! `std::process`.
use super::{super::repository::program, ahead};
use crate::remote::{
    self,
    git::{self, Runner},
};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    io::{self, ErrorKind, Read, Seek, Write},
    path::{Path, PathBuf},
    process::{ExitStatus, Output},
    sync::{Arc, mpsc},
    time::Duration,
};

/// How long a run that was stopped may take to end.
const END: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Pipe {
    #[default]
    Usual,
    Null,
    Piped,
}

/// What a stream of Git leads to.
pub struct Stdio(Pipe);

impl Stdio {
    pub fn null() -> Self {
        Self(Pipe::Null)
    }

    pub fn piped() -> Self {
        Self(Pipe::Piped)
    }
}

impl Pipe {
    fn here(self) -> std::process::Stdio {
        match self {
            Self::Piped => std::process::Stdio::piped(),
            Self::Null => std::process::Stdio::null(),
            Self::Usual => std::process::Stdio::inherit(),
        }
    }
}

/// One run of Git.
#[derive(Clone, Default)]
pub struct Command {
    args: Vec<OsString>,
    env: Vec<(OsString, Option<OsString>)>,
    folder: Option<PathBuf>,
    input: Option<Vec<u8>>,
    streams: [Pipe; 2],
    most: Option<usize>,
    after: Option<(String, String)>,
}

impl Command {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn arg(&mut self, arg: impl AsRef<OsStr>) -> &mut Self {
        self.args.push(arg.as_ref().into());
        self
    }

    /// A file inside the repository, seen from its top. Git writes these with
    /// slashes on every system.
    pub fn file(&mut self, path: &Path) -> &mut Self {
        #[cfg(windows)]
        if self.there().is_some()
            && let Some(path) = path.to_str()
        {
            return self.arg(path.replace('\\', "/"));
        }
        self.arg(path)
    }

    pub fn args(&mut self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> &mut Self {
        for arg in args {
            self.arg(arg);
        }
        self
    }

    pub fn env(&mut self, name: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> &mut Self {
        let value = Some(value.as_ref().into());
        self.env.push((name.as_ref().into(), value));
        self
    }

    pub fn envs(
        &mut self,
        env: impl IntoIterator<Item = (impl AsRef<OsStr>, impl AsRef<OsStr>)>,
    ) -> &mut Self {
        for (name, value) in env {
            self.env(name, value);
        }
        self
    }

    pub fn env_remove(&mut self, name: impl AsRef<OsStr>) -> &mut Self {
        self.env.push((name.as_ref().into(), None));
        self
    }

    pub fn current_dir(&mut self, folder: impl AsRef<Path>) -> &mut Self {
        self.folder = Some(folder.as_ref().into());
        self
    }

    /// Everything that Git can read, which is nothing without this. Other
    /// processes can't read it, as they could with an argument.
    pub fn input(&mut self, bytes: &[u8]) -> &mut Self {
        self.input = Some(bytes.into());
        self
    }

    pub fn stdout(&mut self, stream: Stdio) -> &mut Self {
        self.streams[0] = stream.0;
        self
    }

    pub fn stderr(&mut self, stream: Stdio) -> &mut Self {
        self.streams[1] = stream.0;
        self
    }

    /// Whoever reads more than this has no use for it. Then it needs not to
    /// come from another computer.
    pub fn most(&mut self, bytes: usize) -> &mut Self {
        self.most = Some(bytes);
        self
    }

    /// This run is only right as long as `other` says the same as it did now.
    /// See `ahead`.
    pub fn only_after(&mut self, other: &Self, said: &[u8]) -> &mut Self {
        if let Some(key) = other.key() {
            self.after = Some((key, format!("{:x}", Sha256::digest(said))));
        }
        self
    }

    fn there(&self) -> Option<&Path> {
        self.folder.as_deref().filter(|folder| remote::is(folder))
    }

    /// The message for the other computer. A path is a field of its own,
    /// because only that side knows how it is written.
    fn question(&self) -> io::Result<Value> {
        let folder = self.folder.as_deref().unwrap_or(Path::new(""));
        let cwd = remote::there(folder).ok_or(ErrorKind::InvalidInput)?;
        let authority = remote::authority(folder);
        let args = self.args.iter().map(|arg| argument(arg, authority));
        let mut env: BTreeMap<&str, Option<Value>> = BTreeMap::new();
        for (name, value) in &self.env {
            let name = name.to_str().ok_or(ErrorKind::InvalidInput)?;
            let value = value.as_ref().map(|value| argument(value, authority));
            env.insert(name, value.transpose()?);
        }
        // Nothing of Git comes from the environment over there anyway.
        env.retain(|name, value| value.is_some() || !name.starts_with("GIT_"));
        let mut question = Map::new();
        question.insert("cwd".into(), cwd.into());
        question.insert("args".into(), args.collect::<io::Result<Vec<_>>>()?.into());
        question.insert("env".into(), json!(env));
        if let Some(most) = self.most {
            question.insert("most".into(), most.into());
        }
        if let Some(input) = &self.input {
            question.insert("input".into(), BASE64_STANDARD.encode(input).into());
        }
        if self.streams == [Pipe::Null, Pipe::Piped] {
            // Somebody follows it.
            question.insert("live".into(), true.into());
        }
        Ok(question.into())
    }

    fn key(&self) -> Option<String> {
        self.there()?;
        Some(self.question().ok()?.to_string())
    }

    /// For a program of this computer.
    pub fn here(&self) -> io::Result<std::process::Command> {
        if self.there().is_some() {
            return Err(ErrorKind::Unsupported.into());
        }
        let mut git = std::process::Command::new(program::name());
        git.args(&self.args).envs(crate::shell_env::vars());
        for (name, value) in &self.env {
            match value {
                Some(value) => git.env(name, value),
                None => git.env_remove(name),
            };
        }
        if let Some(folder) = &self.folder {
            git.current_dir(folder);
        }
        let [stdout, stderr] = self.streams;
        git.stdin(std::process::Stdio::null())
            .stdout(stdout.here())
            .stderr(stderr.here());
        if let Some(input) = &self.input {
            let mut file = tempfile::tempfile()?;
            file.write_all(input)?;
            file.rewind()?;
            git.stdin(file);
        }
        Ok(git)
    }

    pub fn spawn(&mut self) -> io::Result<Child> {
        if self.there().is_some() {
            return self.spawn_there();
        }
        let mut child = self.here()?.spawn()?;
        Ok(Child {
            stdout: child.stdout.take().map(|pipe| Box::new(pipe) as _),
            stderr: child.stderr.take().map(|pipe| Box::new(pipe) as _),
            side: Side::Here(child),
        })
    }

    fn spawn_there(&self) -> io::Result<Child> {
        let folder = self.folder.as_deref().unwrap_or(Path::new(""));
        let question = self.question()?;
        let (runner, run, reads) = ahead::run(folder, question, self.after.clone())?;
        let [stdout, stderr] = self.streams;
        let authority = runner.authority.clone();
        let reader = |parts| Reader {
            authority: authority.clone(),
            reads,
            parts,
            rest: vec![],
            at: 0,
        };
        let (out, err) = (reader(run.out), reader(run.err));
        let is_wanted = |pipe| pipe == Pipe::Piped;
        Ok(Child {
            stdout: is_wanted(stdout).then(|| Box::new(out) as _),
            stderr: is_wanted(stderr).then(|| Box::new(err) as _),
            side: Side::There(There {
                id: run.id,
                runner,
                reads,
                end: run.end,
                status: None,
                stopped: false,
            }),
        })
    }

    pub fn output(&mut self) -> io::Result<Output> {
        for stream in &mut self.streams {
            if *stream == Pipe::Usual {
                *stream = Pipe::Piped;
            }
        }
        let mut child = self.spawn()?;
        let (mut stdout, mut stderr) = (vec![], vec![]);
        let pipe = child.stderr.take();
        std::thread::scope(|scope| {
            // Both can be larger than a pipe.
            let other = pipe.map(|mut pipe| {
                let stderr = &mut stderr;
                scope.spawn(move || pipe.read_to_end(stderr).map(drop))
            });
            let read = match &mut child.stdout {
                Some(pipe) => pipe.read_to_end(&mut stdout).map(drop),
                None => Ok(()),
            };
            let other = other.map_or(Ok(()), |other| other.join().unwrap_or(Ok(())));
            read.and(other)
        })?;
        let status = child.wait()?;
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    }
}

/// An argument as the other computer gets it.
fn argument(arg: &OsStr, authority: Option<&str>) -> io::Result<Value> {
    let text = arg.to_str().ok_or(ErrorKind::InvalidInput)?;
    let Some(at) = text.find('\0') else {
        return Ok(text.into());
    };
    let (before, path) = text.split_at(at);
    let path = Path::new(path);
    // One of a third computer means nothing there.
    let there = remote::there(path).filter(|_| remote::authority(path) == authority);
    let there = there.ok_or(ErrorKind::InvalidInput)?;
    Ok(match before {
        "" => json!({"path": there}),
        before => json!({"before": before, "path": there}),
    })
}

enum Side {
    Here(std::process::Child),
    There(There),
}

struct There {
    id: u64,
    runner: Arc<Runner>,
    reads: bool,
    end: mpsc::Receiver<io::Result<Option<git::End>>>,
    status: Option<ExitStatus>,
    stopped: bool,
}

/// A Git that runs.
pub struct Child {
    pub stdout: Option<Box<dyn Read + Send>>,
    pub stderr: Option<Box<dyn Read + Send>>,
    side: Side,
}

impl Child {
    /// The process of this computer, if it is one.
    pub fn here(&mut self) -> Option<&mut std::process::Child> {
        match &mut self.side {
            Side::Here(child) => Some(child),
            Side::There(_) => None,
        }
    }

    pub fn kill(&mut self) -> io::Result<()> {
        match &mut self.side {
            Side::Here(child) => child.kill(),
            Side::There(there) => {
                if there.status.is_none() && !std::mem::replace(&mut there.stopped, true) {
                    there.runner.stop(there.id);
                }
                Ok(())
            }
        }
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        let there = match &mut self.side {
            Side::Here(child) => return child.wait(),
            Side::There(there) => there,
        };
        if let Some(status) = there.status {
            return Ok(status);
        }
        let ended = if there.stopped {
            let ended = there.end.recv_timeout(END);
            ended.map_err(|_| io::Error::from(ErrorKind::TimedOut))?
        } else {
            git::wait(&there.runner.authority, there.reads, &there.end)?
        };
        there.settle(ended)
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let there = match &mut self.side {
            Side::Here(child) => return child.try_wait(),
            Side::There(there) => there,
        };
        if there.status.is_some() {
            return Ok(there.status);
        }
        match there.end.try_recv() {
            Ok(ended) => there.settle(ended).map(Some),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => Err(ErrorKind::NotConnected.into()),
        }
    }
}

impl There {
    fn settle(&mut self, ended: io::Result<Option<git::End>>) -> io::Result<ExitStatus> {
        let end = ended?.ok_or(ErrorKind::Interrupted)?;
        let status = status(end.code);
        self.status = Some(status);
        Ok(status)
    }
}

/// Without a code, a signal has ended it.
fn status(code: Option<i32>) -> ExitStatus {
    #[cfg(windows)]
    {
        use std::os::windows::process::ExitStatusExt;
        ExitStatus::from_raw(code.unwrap_or(1) as u32)
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        ExitStatus::from_raw(code.map_or(libc::SIGTERM, |code| (code & 0xff) << 8))
    }
}

/// What a run says, as it arrives.
struct Reader {
    authority: String,
    reads: bool,
    parts: mpsc::Receiver<Vec<u8>>,
    rest: Vec<u8>,
    at: usize,
}

impl Read for Reader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        while self.at == self.rest.len() {
            match git::wait(&self.authority, self.reads, &self.parts) {
                Ok(part) => (self.rest, self.at) = (part, 0),
                // The end of the run tells whether the connection was lost.
                Err(error) if error.kind() == ErrorKind::NotConnected => return Ok(0),
                Err(error) => return Err(error),
            }
        }
        let count = (&self.rest[self.at..]).read(buffer)?;
        self.at += count;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_computer_gets_its_own_paths() {
        let at = |text: &str| remote::path("test+git", text).unwrap();
        let mut git = Command::new();
        git.current_dir(at("/work"))
            .env_remove("GIT_DIR")
            .env("LC_ALL", "C")
            .env("GIT_INDEX_FILE", at("/work/.git/index.lock"))
            .env("GIT_EDITOR", "x")
            .env_remove("GIT_EDITOR")
            .args(["add", "--"])
            .arg(at("/work/a b.txt"))
            .arg(format!("--git-dir={}", at("/work/.git").display()));
        let question = git.question().unwrap();
        let args = json!(["add", "--", {"path": "/work/a b.txt"},
            {"before": "--git-dir=", "path": "/work/.git"}]);
        let env = json!({"GIT_INDEX_FILE": {"path": "/work/.git/index.lock"}, "LC_ALL": "C"});
        assert_eq!(question, json!({"cwd": "/work", "args": args, "env": env}));
        let mut git = Command::new();
        git.current_dir(at("/work")).file(&Path::new("a").join("b"));
        assert_eq!(git.question().unwrap()["args"], json!(["a/b"]));
        // Neither a file of a third computer nor one of this one.
        git.arg(remote::path("test+other", "/work").unwrap());
        assert!(git.question().is_err());
        assert!(git.key().is_none());
        let error = git.output().unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
        let mut git = Command::new();
        let error = git.current_dir(at("/work")).output().unwrap_err();
        assert_eq!(error.kind(), ErrorKind::NotConnected);
        assert!(error.to_string().contains("test+git"), "{error}");
    }

    #[test]
    fn a_code_is_the_same_on_both_sides() {
        assert!(status(Some(0)).success());
        assert_eq!(status(Some(128)).code(), Some(128));
        assert!(!status(None).success());
    }
}
