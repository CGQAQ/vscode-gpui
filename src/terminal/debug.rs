use super::*;
use crate::host::terminals::DebugRequest;

impl Session {
    pub(super) fn is_debug(&self) -> bool {
        self.task && matches!(self.stream, OutputStream::Private)
    }

    fn debug(
        root: &Path,
        program: &Path,
        config: &DebugRequest,
    ) -> anyhow::Result<(Self, async_channel::Receiver<Vec<u8>>)> {
        let mut command = inheriting(CommandBuilder::new(program));
        command.args(config.args.iter().skip(1));
        Self::terminal_env(&mut command);
        for (name, value) in &config.env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            }
        }
        let (mut session, changed) =
            Self::spawn_pty("", root, PtySize::default(), command, OutputStream::Private)?;
        session.task = true;
        Ok((session, changed))
    }
}

impl Terminal {
    // Some PTYs keep the master open after their session leader exits
    // because a descendant inherited stdio. Detect this independently of EOF.
    #[cfg(unix)]
    pub(super) fn monitor_debug_group(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(200))
                    .await;
                let live = this.update(cx, |term, _| {
                    term.session
                        .child
                        .as_ref()
                        .is_some_and(|child| group_running(child.as_ref()))
                });
                if !matches!(live, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn open_debug(
        root: &Path,
        program: &Path,
        config: &DebugRequest,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Entity<Self>> {
        let (session, changed) = Session::debug(root, program, config)?;
        Ok(Self::from_session(None, session, Some(changed), window, cx))
    }
}

#[cfg(unix)]
pub(super) fn group_running(child: &dyn Child) -> bool {
    let Some(pid) = child.process_id() else {
        return false;
    };
    // SAFETY: WNOWAIT observes only our unreaped child. Retain ownership
    // of its PID until any remaining group members have been stopped.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let result = unsafe {
        libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    if result != 0 {
        return std::io::Error::last_os_error().kind() == ErrorKind::Interrupted;
    }
    // SAFETY: waitid initialized the exit status or left si_pid zero.
    if unsafe { info.si_pid() } == 0 {
        return true;
    }
    terminate_group(child);
    false
}

#[cfg(unix)]
pub(super) fn terminate_group(child: &dyn Child) {
    if let Some(pid) = child
        .process_id()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|p| *p > 1)
    {
        // SAFETY: portable-pty creates this private session with setsid()
        // before exec. Session::close owns the unreaped child, so its process
        // group number cannot have been reassigned to an unrelated process.
        unsafe {
            libc::killpg(pid, libc::SIGKILL);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn process(root: &Path, script: &str) -> (Session, async_channel::Receiver<Vec<u8>>) {
        let request = serde_json::from_value(serde_json::json!({
            "cwd":root, "session":"test", "title":"Fixture", "adapter":"fixture", "external":false,
            "args":["/bin/sh", "-c", script, "fixture", "two words", "", "$(printf bad);echo bad", "a\\b"],
            "env":{"TERM_PROGRAM":null,"FIXTURE_DEBUG":"hello $HOME"}
        })).unwrap();
        Session::debug(root, Path::new("/bin/sh"), &request).unwrap()
    }

    fn wait(mut ready: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready() {
            assert!(Instant::now() < deadline, "fixture process timeout");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn direct_pty_preserves_arguments_environment_and_directory_privately() {
        let temp = tempfile::tempdir().unwrap();
        let (mut session, changes) = process(
            temp.path(),
            r#"printf '%s|%s|%s|%s|%s|%s' "$1" "$2" "$3" "$4" "$FIXTURE_DEBUG" "$TERM_PROGRAM" > result; printf 'private-stdout'; exit 17"#,
        );
        wait(|| changes.is_closed());
        while let Ok(chunk) = changes.try_recv() {
            assert!(chunk.is_empty());
        }
        assert!(session.is_debug());
        assert_eq!(
            std::fs::read_to_string(temp.path().join("result")).unwrap(),
            "two words||$(printf bad);echo bad|a\\b|hello $HOME|"
        );
        assert!(
            session
                .parser
                .lock()
                .unwrap()
                .screen()
                .contents()
                .contains("private-stdout")
        );
        let mut child = session.child.take().unwrap();
        assert_eq!(child.wait().unwrap().exit_code(), 17);
    }

    #[test]
    fn exiting_leader_also_stops_descendants_that_ignore_hangup() {
        let temp = tempfile::tempdir().unwrap();
        let (mut session, changes) = process(
            temp.path(),
            "trap '' HUP TERM; /bin/sleep 15 & echo $! > child; read go; exit 0",
        );
        let file = temp.path().join("child");
        wait(|| std::fs::read_to_string(&file).is_ok_and(|s| s.trim().parse::<i32>().is_ok()));
        let pid = std::fs::read_to_string(&file)
            .unwrap()
            .trim()
            .parse::<i32>()
            .unwrap();
        let child = session.child.as_ref().unwrap();
        assert!(group_running(child.as_ref()));
        session.input.send("go\r".to_owned()).unwrap();
        wait(|| !group_running(child.as_ref()));
        let mut leader = session.child.take().unwrap();
        assert_eq!(leader.wait().unwrap().exit_code(), 0);
        wait(|| changes.is_closed());
        // SAFETY: signal zero checks only the disposable fixture descendant.
        wait(|| unsafe {
            libc::kill(pid, 0) == -1
                && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        });
    }

    #[test]
    fn cancelling_private_pty_reaps_the_process_even_if_it_ignores_hangup() {
        let temp = tempfile::tempdir().unwrap();
        let (mut session, changes) = process(
            temp.path(),
            "trap '' HUP TERM; printf 'waiting'; read value",
        );
        wait(|| {
            session
                .parser
                .lock()
                .unwrap()
                .screen()
                .contents()
                .contains("waiting")
        });
        let pid = session.child.as_ref().unwrap().process_id().unwrap() as i32;
        let done = session.close().unwrap();
        wait(|| done.try_recv().is_ok());
        wait(|| changes.is_closed());
        assert!(session.close().is_none());
        // SAFETY: signal zero checks existence of this disposable child.
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH)
        );
    }
}
