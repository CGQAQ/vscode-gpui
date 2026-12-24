//! Local sockets in a private per-user directory.
use super::*;
pub(in crate::cli) mod door;
use std::{
    fs,
    io::{self, Read},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt},
        io::AsRawFd,
        net::{UnixListener, UnixStream},
    },
};
pub(in crate::cli) type Stream = UnixStream;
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

pub(super) fn private(dir: &Path) -> Result<()> {
    let meta = dir.symlink_metadata()?;
    ensure!(
        meta.is_dir() && meta.uid() == uid() && meta.mode() & 0o777 == 0o700,
        "Unsafe routing directory ownership or permissions"
    );
    Ok(())
}

fn registry(project: &Project) -> Result<PathBuf> {
    let digest = profile_key(project)?;
    own_folder(&format!("cgp-{}-{}", uid(), &digest[..20]))
}

/// A folder for sockets that only this user can open.
fn own_folder(name: &str) -> Result<PathBuf> {
    // AF_UNIX paths are limited to 104 bytes on macOS. Use a fixed sticky
    // system directory, not TMPDIR supplied by the launching shell.
    let base = workspace::canonicalize("/tmp")?;
    let parent = base.symlink_metadata()?;
    ensure!(
        parent.is_dir() && parent.uid() == 0 && parent.mode() & 0o1000 != 0,
        "Cannot establish a private local routing directory"
    );
    let dir = base.join(name);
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

pub(crate) fn forward(launch: &Launch, explicit: bool, wait: bool) -> Result<Forward> {
    send_to(&registry(&launch.project)?, launch, explicit, wait)
}

pub(super) fn send_to(dir: &Path, launch: &Launch, explicit: bool, wait: bool) -> Result<Forward> {
    private(dir)?;
    let mut request = Request::new(launch, wait, scope(&launch.project))?;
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
        request.scope = scopes[rank].clone();
        return transmit(stream, &request);
    }
    Ok(Forward::Start(lock))
}

pub(super) fn prepare_client(stream: &Stream) -> Result<()> {
    check_peer(stream)?;
    stream.set_write_timeout(Some(DEADLINE))?;
    stream.set_read_timeout(Some(DEADLINE + Duration::from_secs(1)))?;
    Ok(())
}

pub(super) fn read_reply(stream: &mut Stream, wait: bool) -> Result<u8> {
    let mut answer = [0];
    // Do not reconfigure the socket after ACK. On macOS the peer can
    // already have sent DONE and closed, making setsockopt fail with EINVAL
    // even though DONE is buffered. Only an accepted --wait is unbounded.
    loop {
        match stream.read_exact(&mut answer) {
            Ok(()) => break,
            Err(e)
                if wait
                    && matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) =>
            {
                continue;
            }
            Err(e) => {
                return Err(e.into());
            }
        }
    }

    Ok(answer[0])
}

pub(super) fn receive(stream: &mut Stream, expires: Instant) -> Result<Request> {
    check_peer(stream)?;
    stream.set_nonblocking(false)?;
    let request = read_request(|mut buf| {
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
    })?;

    stream.set_nonblocking(true)?;
    Ok(request)
}

pub(super) fn cancelled(mut stream: &Stream) -> bool {
    let mut byte = [0];
    !matches!(stream.read(&mut byte), Err(e) if e.kind()==io::ErrorKind::WouldBlock)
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
        let path = dir.join(endpoint(project, disabled)?);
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
