//! Signals for the program that runs in a terminal. Windows has none.
use super::*;

/// Those that people send, and what they mean.
pub const SIGNALS: [(&str, &str); 9] = [
    ("SIGINT", "Interrupt process (Ctrl+C)"),
    ("SIGTERM", "Terminate process gracefully"),
    ("SIGKILL", "Force kill process"),
    ("SIGSTOP", "Stop process"),
    ("SIGCONT", "Continue process"),
    ("SIGHUP", "Hangup"),
    ("SIGQUIT", "Quit process"),
    ("SIGUSR1", "User-defined signal 1"),
    ("SIGUSR2", "User-defined signal 2"),
];

#[cfg(unix)]
fn number(name: &str) -> Option<libc::c_int> {
    let number = match name.trim() {
        "SIGINT" => libc::SIGINT,
        "SIGTERM" => libc::SIGTERM,
        "SIGKILL" => libc::SIGKILL,
        "SIGSTOP" => libc::SIGSTOP,
        "SIGCONT" => libc::SIGCONT,
        "SIGHUP" => libc::SIGHUP,
        "SIGQUIT" => libc::SIGQUIT,
        "SIGUSR1" => libc::SIGUSR1,
        "SIGUSR2" => libc::SIGUSR2,
        "SIGABRT" => libc::SIGABRT,
        "SIGALRM" => libc::SIGALRM,
        "SIGCHLD" => libc::SIGCHLD,
        "SIGPIPE" => libc::SIGPIPE,
        "SIGTRAP" => libc::SIGTRAP,
        "SIGTSTP" => libc::SIGTSTP,
        "SIGTTIN" => libc::SIGTTIN,
        "SIGTTOU" => libc::SIGTTOU,
        "SIGURG" => libc::SIGURG,
        "SIGWINCH" => libc::SIGWINCH,
        _ => return None,
    };
    Some(number)
}

impl Terminal {
    /// Send a signal to the program that this terminal started.
    pub fn send_signal(&mut self, name: &str) -> anyhow::Result<()> {
        if let Some(there) = self.session.there() {
            return there.far.signal(name.trim());
        }
        self.signal_here(name)
    }

    #[cfg(unix)]
    fn signal_here(&mut self, name: &str) -> anyhow::Result<()> {
        let number = number(name).ok_or_else(|| anyhow::anyhow!("Unknown signal: {name}"))?;
        let Some(child) = self.session.child.as_mut() else {
            anyhow::bail!("Nothing runs in this terminal.");
        };
        // Another program can have the number of one that ended.
        anyhow::ensure!(
            matches!(child.try_wait(), Ok(None)),
            "Nothing runs in this terminal."
        );
        let pid = child.process_id().and_then(|pid| i32::try_from(pid).ok());
        let pid = pid.filter(|pid| *pid > 1);
        let pid = pid.ok_or_else(|| anyhow::anyhow!("Nothing runs in this terminal."))?;
        // SAFETY: the child was not reaped, so the number is still its own.
        if unsafe { libc::kill(pid, number) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(())
    }

    #[cfg(not(unix))]
    fn signal_here(&mut self, _: &str) -> anyhow::Result<()> {
        anyhow::bail!("Windows has no signals.")
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn all_signals_of_the_list_exist() {
        assert!(SIGNALS.iter().all(|(name, _)| number(name).is_some()));
        assert_eq!(number(" SIGTERM "), Some(15));
        assert_eq!(number("SIGNOTHING"), None);
        assert_eq!(number("9"), None);
    }
}
