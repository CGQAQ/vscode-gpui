//! A waiting invocation is the short-lived CLI client. Its GUI receives one
//! challenge on stdin and writes one completion to stdout. Both are anonymous
//! OS pipes. No socket, user-supplied marker path, shell or inherited token.
use anyhow::{Context as _, Result, ensure};
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    env,
    ffi::OsString,
    io::{self, IsTerminal, Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
};

pub const WORKER: &str = "--internal-wait-window";
type Nonce = [u8; 32];

pub struct Client {
    pub child: Child,
    nonce: Nonce,
}

impl Client {
    /// The `input` is a file that this process fills.
    pub fn spawn(args: &[OsString], input: Option<&PathBuf>) -> Result<Self> {
        let mut command = Command::new(env::current_exe()?);
        super::stdin::announce(input, &mut command);
        command.stderr(Stdio::null());
        Self::start(command, args)
    }

    #[cfg(feature = "smoke")]
    pub fn fixture(args: &[OsString], data: &std::path::Path) -> Result<Self> {
        let mut command = Command::new(env::current_exe()?);
        command.env("CODE_GPUI_DATA_DIR", data);
        Self::start(command, args)
    }

    fn start(mut command: Command, args: &[OsString]) -> Result<Self> {
        let mut nonce = Nonce::default();
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| anyhow::anyhow!("Cannot initialize --wait"))?;
        // The workbench can outlive its launcher and must not keep a caller's
        // redirected descriptors open, or receive its next foreground SIGINT.
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0);
        }
        let mut child = command
            .arg(WORKER)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("Cannot start the --wait window")?;
        child.stdin.as_mut().unwrap().write_all(&nonce)?;
        Ok(Self { child, nonce })
    }

    pub fn receive(&mut self) -> Result<()> {
        receive(&self.nonce, self.child.stdout.take().unwrap())
    }
}

fn receive(nonce: &Nonce, mut reader: impl Read) -> Result<()> {
    let mut frame = [0; 33];
    reader
        .read_exact(&mut frame)
        .context("The --wait window exited before closing the requested editors")?;
    ensure!(frame[..32] == *nonce, "Invalid --wait window response");
    ensure!(frame[32] != 2, "The --wait merge did not complete");
    ensure!(
        frame[32] == 1,
        "The --wait window could not open all requested editors"
    );
    Ok(())
}

pub struct Reply(Option<Nonce>);

impl Reply {
    pub fn connect() -> Result<Self> {
        ensure!(
            !io::stdin().is_terminal() && !io::stdout().is_terminal(),
            "Expected a --wait launcher"
        );
        let mut nonce = Nonce::default();
        io::stdin()
            .read_exact(&mut nonce)
            .context("Missing --wait launcher")?;
        Ok(Self(Some(nonce)))
    }

    pub fn complete(mut self) {
        self.send(1);
    }

    pub fn cancel_merge(mut self) {
        self.send(2);
    }

    fn send(&mut self, status: u8) {
        let Some(nonce) = self.0.take() else {
            return;
        };
        let mut output = io::stdout().lock();
        // A cancelled shell invocation must never close the workbench.
        let _ = output
            .write_all(&nonce)
            .and_then(|()| output.write_all(&[status]))
            .and_then(|()| output.flush());
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        // A failed window creation, editor load or incomplete startup cannot
        // be mistaken for a successful edit, even when other windows survive.
        self.send(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_complete_success_for_the_callers_challenge_releases_the_client() {
        let nonce = [7; 32];
        let mut ok = nonce.to_vec();
        ok.push(1);
        assert!(receive(&nonce, ok.as_slice()).is_ok());
        assert!(receive(&[8; 32], ok.as_slice()).is_err());
        for size in 0..ok.len() {
            assert!(receive(&nonce, &ok[..size]).is_err());
        }
        ok[32] = 2;
        assert!(
            receive(&nonce, ok.as_slice())
                .unwrap_err()
                .to_string()
                .contains("merge did not complete")
        );
        for status in [0, 2, 255] {
            ok[32] = status;
            assert!(receive(&nonce, ok.as_slice()).is_err());
        }
    }
}
