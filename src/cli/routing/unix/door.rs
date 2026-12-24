//! The socket between a helper that Git has started and its window. Only
//! programs of the same user get through.
use super::*;
use std::os::fd::AsFd;

pub(crate) struct Door {
    path: PathBuf,
    listener: UnixListener,
}

/// Opens the socket from this side, so that nobody waits for a helper any
/// more, and takes it away.
pub(crate) struct Bell(PathBuf);

impl Bell {
    pub fn ring(&self) {
        let _ = UnixStream::connect(&self.0);
        let _ = fs::remove_file(&self.0);
    }
}

/// Windows that have crashed leave their sockets behind.
fn sweep(dir: &Path) {
    for entry in dir.read_dir().into_iter().flatten().flatten() {
        let path = entry.path();
        let is_left = matches!(
            UnixStream::connect(&path),
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused
        );
        if is_left && socket(&path).is_ok() {
            let _ = fs::remove_file(&path);
        }
    }
}

impl Door {
    /// Nobody may be able to guess `id`, and nothing else may use it.
    pub fn open(id: &str) -> Result<Self> {
        let dir = own_folder(&format!("cgp-git-{}", uid()))?;
        sweep(&dir);
        let path = dir.join(id);
        let listener = UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        Ok(Self { path, listener })
    }

    pub fn address(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }

    pub fn bell(&self) -> Bell {
        Bell(self.path.clone())
    }

    /// Wait for the next one that wants in.
    pub fn next(&mut self) -> Result<Option<Stream>> {
        match self.listener.accept() {
            Ok((stream, _)) => Ok(check_peer(&stream).is_ok().then_some(stream)),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}

/// The way into the window with this address.
pub(crate) fn enter(address: &str) -> Result<Stream> {
    let stream = UnixStream::connect(address).context("The window is closed.")?;
    check_peer(&stream)?;
    Ok(stream)
}

/// Without a time it waits until the other side goes.
pub(crate) fn read(stream: &mut Stream, buf: &mut [u8], until: Option<Instant>) -> Result<()> {
    let mut rest = buf;
    while !rest.is_empty() {
        let left = until.map(|until| until.saturating_duration_since(Instant::now()));
        ensure!(left != Some(Duration::ZERO), "Nobody answers.");
        stream.set_read_timeout(left)?;
        match stream.read(rest) {
            Ok(0) => bail!("The other side has gone."),
            Ok(count) => rest = &mut rest[count..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// Whether the program at the other end of this output has gone.
pub(crate) fn is_unread(output: &impl AsFd) -> bool {
    let mut state = libc::pollfd {
        fd: output.as_fd().as_raw_fd(),
        events: 0,
        revents: 0,
    };
    // SAFETY: one live descriptor, and it does not wait.
    let count = unsafe { libc::poll(&mut state, 1, 0) };
    count > 0 && state.revents & (libc::POLLERR | libc::POLLNVAL) != 0
}

/// Whether the helper has gone. It says nothing after its question.
pub(crate) fn is_gone(stream: &Stream) -> bool {
    let nothing = stream.set_nonblocking(true).is_err() || cancelled(stream);
    nothing || stream.set_nonblocking(false).is_err()
}
