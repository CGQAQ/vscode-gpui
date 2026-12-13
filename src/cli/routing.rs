//! Explicit, same-user local text opens. Each listening window owns a fresh
//! socket. There is no command-line forwarding, file marker, shell or HTTP API.
//! Once a request is transmitted the sender must never retry or launch another
//! workbench, including after timeout or a lost acknowledgement.
use super::{Launch, StartupEditor};
use crate::{
    document::Pos,
    workspace::{self, Project},
};
use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt},
        io::AsRawFd,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

const MAX_FRAME: usize = 64 * 1024;
const DEADLINE: Duration = Duration::from_secs(5);
const ACK: u8 = b'A';
const DONE: u8 = b'D';
const VERSION: u8 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    version: u8,
    disabled: bool,
    wait: bool,
    scope: String,
    files: Vec<Target>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    pub path: PathBuf,
    pub position: Option<Pos>,
    stamp: Identity,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Identity {
    device: u64,
    inode: u64,
    length: u64,
    modified: (i64, i64),
}

impl Identity {
    fn read(path: &Path) -> Result<Self> {
        ensure!(
            path.is_absolute()
                && path
                    .to_str()
                    .is_some_and(|s| !s.chars().any(char::is_control))
                && workspace::canonicalize(path)? == path,
            "Expected a canonical local file path"
        );
        let meta = path.symlink_metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= 16 * 1024 * 1024,
            "Reuse requires regular text files no larger than 16 MiB"
        );
        Ok(Self {
            device: meta.dev(),
            inode: meta.ino(),
            length: meta.len(),
            modified: (meta.mtime(), meta.mtime_nsec()),
        })
    }
}

impl Target {
    pub(crate) fn current(&self) -> Result<()> {
        ensure!(
            Identity::read(&self.path)? == self.stamp,
            "File changed while routing"
        );
        Ok(())
    }
}

impl Request {
    fn new(launch: &Launch, wait: bool, scope: String) -> Result<Self> {
        ensure!(
            launch.extensions.is_empty(),
            "Cannot forward extension selections"
        );
        let mut files = Vec::new();
        for editor in &launch.files {
            let StartupEditor::File(path, position) = editor else {
                bail!("Expected text files")
            };
            files.push(Target {
                path: path.clone(),
                position: *position,
                stamp: Identity::read(path)?,
            });
        }
        let request = Self {
            version: VERSION,
            disabled: launch.disable_extensions,
            wait,
            scope,
            files,
        };
        request.validate()?;
        Ok(request)
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == VERSION && (1..=16).contains(&self.files.len()),
            "Expected 1 to 16 files"
        );
        let mut size = 0u64;
        for target in &self.files {
            size = size
                .checked_add(target.stamp.length)
                .context("Invalid file size")?;
            ensure!(
                size <= 32 * 1024 * 1024,
                "Reuse accepts up to 32 MiB per invocation"
            );
            if let Some(p) = target.position {
                ensure!(
                    p.line < u32::MAX as usize && p.character < u32::MAX as usize,
                    "Invalid file position"
                );
            }
        }
        Ok(())
    }
}

// Names disclose neither folder names nor file contents. The server compares
// the live workspace identity again after queueing (including replaced roots).
fn scope(project: &Project) -> String {
    let mut id = Sha256::new();
    if let Some(file) = &project.file {
        id.update(file.as_os_str().as_encoded_bytes());
    }
    for folder in &project.folders {
        id.update([0]);
        id.update(folder.path.as_os_str().as_encoded_bytes());
        id.update([0]);
        id.update(folder.name.as_bytes());
    }
    format!("{:x}", id.finalize())[..24].to_owned()
}

fn candidates(launch: &Launch, explicit: bool) -> Result<Vec<String>> {
    if explicit {
        ensure!(
            launch
                .files
                .iter()
                .all(|f| launch.project.folder(f.path()).is_some()),
            "All files must belong to the requested workspace"
        );
        return Ok(vec![scope(&launch.project)]);
    }
    let first = launch.files.first().context("Missing file")?;
    Ok(first
        .path()
        .ancestors()
        .skip(1)
        .filter(|root| launch.files.iter().all(|f| f.path().starts_with(root)))
        .map(|path| scope(&Project::single(path.to_owned())))
        .collect())
}

fn uid() -> libc::uid_t {
    // SAFETY: geteuid has no preconditions or arguments.
    unsafe { libc::geteuid() }
}

fn check_peer(stream: &UnixStream) -> Result<()> {
    #[cfg(target_os = "macos")]
    let peer = {
        let mut user = 0;
        let mut group = 0;
        // SAFETY: the Unix stream and the two output pointers live through the call.
        if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut user, &mut group) } != 0 {
            return Err(io::Error::last_os_error().into());
        }
        user
    };
    #[cfg(target_os = "linux")]
    let peer = {
        let mut cred = libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut len = std::mem::size_of_val(&cred) as libc::socklen_t;
        // SAFETY: cred is writable for len bytes, and stream owns the descriptor.
        let rc = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut cred).cast(),
                &mut len,
            )
        };
        ensure!(
            rc == 0 && len as usize == std::mem::size_of_val(&cred),
            "Cannot identify routing peer"
        );
        cred.uid
    };
    ensure!(peer == uid(), "Routing requires the same local user");
    Ok(())
}

fn private(dir: &Path) -> Result<()> {
    let meta = dir.symlink_metadata()?;
    ensure!(
        meta.is_dir() && meta.uid() == uid() && meta.mode() & 0o777 == 0o700,
        "Unsafe routing directory ownership or permissions"
    );
    Ok(())
}

fn registry(project: &Project) -> Result<PathBuf> {
    let profile = project.profile()?;
    let data = profile
        .parent()
        .and_then(Path::parent)
        .context("Missing data profile")?;
    let data = workspace::canonicalize(data).or_else(|_| std::path::absolute(data))?;
    let digest = format!("{:x}", Sha256::digest(data.as_os_str().as_encoded_bytes()));
    // AF_UNIX paths are limited to 104 bytes on macOS. Use a fixed sticky
    // system directory, not TMPDIR supplied by the launching shell.
    let base = workspace::canonicalize("/tmp")?;
    let parent = base.symlink_metadata()?;
    ensure!(
        parent.is_dir() && parent.uid() == 0 && parent.mode() & 0o1000 != 0,
        "Cannot establish a private local routing directory"
    );
    let dir = base.join(format!("cgp-{}-{}", uid(), &digest[..20]));
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    private(&dir)?;
    Ok(dir)
}

fn socket(path: &Path) -> Result<u64> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.file_type().is_socket() && meta.uid() == uid() && meta.mode() & 0o777 == 0o600,
        "Invalid routing socket"
    );
    Ok(meta.ino())
}

pub(crate) enum Forward {
    Handled,
    Start(File),
}

pub(crate) fn forward(launch: &Launch, explicit: bool, wait: bool) -> Result<Forward> {
    send_to(&registry(&launch.project)?, launch, explicit, wait)
}

fn send_to(dir: &Path, launch: &Launch, explicit: bool, wait: bool) -> Result<Forward> {
    private(dir)?;
    let scopes = candidates(launch, explicit)?;
    let lock = File::open(dir)?;
    lock.try_lock()
        .context("Another window is starting. Try --reuse-window again shortly.")?;
    let mut matches = Vec::new();
    for entry in dir.read_dir()? {
        let entry = entry?;
        let filename = entry.file_name();
        let Some((id, suffix)) = filename.to_str().and_then(|name| name.split_once('.')) else {
            continue;
        };
        let Some(rank) = scopes.iter().position(|scope| scope == id) else {
            continue;
        };
        let mode = if launch.disable_extensions {
            "off."
        } else {
            "on."
        };
        let Some(meta) = entry.path().symlink_metadata().ok() else {
            continue;
        };
        matches.push((
            rank,
            !suffix.starts_with(mode),
            std::cmp::Reverse(meta.modified()?),
            entry.path(),
        ));
    }
    matches.sort();
    for (rank, incompatible, _, path) in matches {
        let inode = socket(&path)?;
        let stream = match UnixStream::connect(&path) {
            Ok(stream) => stream,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                ) =>
            {
                // An exited process can leave its socket behind. No bytes
                // were sent. Never remove a replacement or a regular file.
                if socket(&path).ok() == Some(inode) {
                    let _ = fs::remove_file(&path);
                }
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        ensure!(
            !incompatible,
            "The workspace uses different extension options. Match --disable-extensions or use --new-window."
        );
        drop(lock);
        let request = Request::new(launch, wait, scopes[rank].clone())?;
        return transmit(stream, &request);
    }
    Ok(Forward::Start(lock))
}

fn transmit(mut stream: UnixStream, request: &Request) -> Result<Forward> {
    check_peer(&stream)?;
    let bytes = serde_json::to_vec(request)?;
    ensure!(bytes.len() <= MAX_FRAME, "File request too large");
    stream.set_write_timeout(Some(DEADLINE))?;
    stream.set_read_timeout(Some(DEADLINE + Duration::from_secs(1)))?;
    stream.write_all(&(bytes.len() as u32).to_be_bytes())?;
    stream.write_all(&bytes)?;
    let mut answer = [0];
    stream
        .read_exact(&mut answer)
        .context("The recipient did not acknowledge the file request")?;
    ensure!(
        answer[0] == ACK,
        "The recipient declined the file request. Check workspace, files, and extension options."
    );
    // Do not reconfigure the socket after ACK. On macOS the peer can
    // already have sent DONE and closed, making setsockopt fail with EINVAL
    // even though DONE is buffered. Only an accepted --wait is unbounded.
    loop {
        match stream.read_exact(&mut answer) {
            Ok(()) => break,
            Err(e)
                if request.wait
                    && matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) =>
            {
                continue;
            }
            Err(e) => {
                return Err(e).context("The recipient closed before completing the file request");
            }
        }
    }
    ensure!(answer[0] == DONE, "The file request was cancelled");
    Ok(Forward::Handled)
}

pub(crate) struct Call {
    request: Request,
    reply: Reply,
    expires: Instant,
}

impl Call {
    fn receive(mut stream: UnixStream) -> Result<Self> {
        check_peer(&stream)?;
        // Accepted descriptors can inherit O_NONBLOCK on BSD.
        stream.set_nonblocking(false)?;
        let expires = Instant::now() + DEADLINE;
        let mut read = |mut buf: &mut [u8]| -> Result<()> {
            while !buf.is_empty() {
                let left = expires
                    .checked_duration_since(Instant::now())
                    .context("Request expired")?;
                stream.set_read_timeout(Some(left))?;
                let n = stream.read(buf)?;
                ensure!(n > 0, "Incomplete file request");
                buf = &mut buf[n..];
            }
            Ok(())
        };
        let mut size = [0; 4];
        read(&mut size)?;
        let size = u32::from_be_bytes(size) as usize;
        ensure!(size <= MAX_FRAME, "Invalid request size");
        let mut bytes = vec![0; size];
        read(&mut bytes)?;
        let request: Request = serde_json::from_slice(&bytes)?;
        request.validate()?;
        stream.set_nonblocking(true)?;
        Ok(Self {
            request,
            reply: Reply(Some(stream)),
            expires,
        })
    }

    pub(crate) fn targets(&self, project: &Project, disabled: bool) -> Result<&[Target]> {
        ensure!(
            self.request.scope == scope(project) && disabled == self.request.disabled,
            "Workspace or extension options changed"
        );
        for file in &self.request.files {
            ensure!(
                project.folder(&file.path).is_some(),
                "File is outside the workspace"
            );
            file.current()?;
        }
        Ok(&self.request.files)
    }

    pub(crate) fn claim(mut self) -> Result<(Reply, bool)> {
        ensure!(
            Instant::now() < self.expires && !self.reply.cancelled(),
            "Request cancelled or expired"
        );
        self.reply.0.as_mut().unwrap().write_all(&[ACK])?;
        Ok((self.reply, self.request.wait))
    }
}

pub(crate) struct Reply(Option<UnixStream>);

impl Reply {
    pub(crate) fn cancelled(&self) -> bool {
        let mut byte = [0];
        // The entire request has been read. A zero-length read means a
        // cancelled client; extra payload is never another command.
        !matches!(self.0.as_ref().unwrap().read(&mut byte), Err(e) if e.kind()==io::ErrorKind::WouldBlock)
    }

    pub(crate) fn complete(mut self) {
        if let Some(mut stream) = self.0.take() {
            let _ = stream.write_all(&[DONE]);
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(stream) = &mut self.0 {
            let _ = stream.write_all(b"X");
        }
    }
}

pub(crate) struct Registration {
    path: PathBuf,
    inode: u64,
    sender: async_channel::Sender<Call>,
}

impl Registration {
    pub(crate) fn bind(
        project: &Project,
        disabled: bool,
    ) -> Result<(Self, async_channel::Receiver<Call>)> {
        Self::in_directory(&registry(project)?, project, disabled)
    }

    fn in_directory(
        dir: &Path,
        project: &Project,
        disabled: bool,
    ) -> Result<(Self, async_channel::Receiver<Call>)> {
        private(dir)?;
        let nonce = ring::rand::generate::<[u8; 8]>(&ring::rand::SystemRandom::new())
            .map_err(|_| anyhow::anyhow!("Could not create window endpoint"))?
            .expose();
        let mode = if disabled { "off" } else { "on" };
        let path = dir.join(format!(
            "{}.{mode}.{:016x}",
            scope(project),
            u64::from_be_bytes(nonce)
        ));
        let listener = UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        let (sender, receiver) = async_channel::bounded(8);
        let registration = Self {
            inode: socket(&path)?,
            path,
            sender: sender.clone(),
        };
        std::thread::Builder::new()
            .name("window-opens".into())
            .spawn(move || {
                while !sender.is_closed() {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            if let Ok(call) = Call::receive(stream) {
                                let _ = sender.try_send(call);
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(80))
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
            })?;
        Ok((registration, receiver))
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.sender.close();
        if socket(&self.path).ok() == Some(self.inode) {
            let _ = fs::remove_file(&self.path);
        }
    }
}
