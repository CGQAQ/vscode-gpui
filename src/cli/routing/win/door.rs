//! The pipe between a helper that Git has started and its window. Only
//! programs of the same user and logon get through.
use super::*;
use std::os::windows::io::AsHandle;
use windows::Win32::System::Pipes::PIPE_WAIT;

pub(crate) struct Door {
    name: String,
    user: String,
    pipe: File,
}

/// Opens the pipe from this side, so that nobody waits for a helper any more.
pub(crate) struct Bell(String);

impl Bell {
    pub fn ring(&self) {
        let _ = File::open(format!(r"\\.\pipe\{}", self.0));
    }
}

fn made(name: &str, user: &str, first: bool) -> Result<File> {
    let pipe = create(name, user, first)?;
    // SAFETY: the handle is a live pipe. Its thread may wait for a helper.
    unsafe {
        SetNamedPipeHandleState(handle(&pipe), Some(&PIPE_WAIT), None, None)?;
    }
    Ok(pipe)
}

impl Door {
    /// Nobody may be able to guess `id`, and nothing else may use it.
    pub fn open(id: &str) -> Result<Self> {
        let user = Principal::current()?.user;
        let name = format!("cgp-git-{id}");
        let pipe = made(&name, &user, true)?;
        Ok(Self { name, user, pipe })
    }

    pub fn address(&self) -> String {
        self.name.clone()
    }

    pub fn bell(&self) -> Bell {
        Bell(self.name.clone())
    }

    /// Wait for the next one that wants in.
    pub fn next(&mut self) -> Result<Option<Stream>> {
        // SAFETY: the handle is synchronous and lives through the call.
        let came = match unsafe { ConnectNamedPipe(handle(&self.pipe), None) } {
            Ok(()) => true,
            Err(e) => e.code() == ERROR_PIPE_CONNECTED.to_hresult(),
        };
        // It goes on to exist all the time, or helpers would not find it.
        let next = retry(DEADLINE, || true, || made(&self.name, &self.user, false))?;
        let client = std::mem::replace(&mut self.pipe, next);
        Ok((came && check_peer(&client, true).is_ok()).then_some(client))
    }
}

/// The way into the window with this address.
pub(crate) fn enter(address: &str) -> Result<Stream> {
    let stream = open(address)?.context("The window is closed.")?;
    check_peer(&stream, false)?;
    Ok(stream)
}

/// Without a time it waits until the other side goes.
pub(crate) fn read(stream: &mut Stream, buf: &mut [u8], until: Option<Instant>) -> Result<()> {
    read_until(stream, buf, until)
}

/// Whether the program at the other end of this output has gone.
pub(crate) fn is_unread(output: &impl AsHandle) -> bool {
    let output = output.as_handle().try_clone_to_owned().map(File::from);
    // Writing nothing still fails for a pipe that nobody reads.
    output.is_ok_and(|mut output| output.write(&[]).is_err())
}

/// Whether the helper has gone. It says nothing after its question.
pub(crate) fn is_gone(stream: &Stream) -> bool {
    cancelled(stream)
}
