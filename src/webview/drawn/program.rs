//! The program that draws pages, and the two pipes to it. Nobody else on this
//! computer can use them, unlike a port. It ends by itself when they close.
use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead as _, BufReader, PipeReader, PipeWriter, Write as _},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

/// Everything that a page of an editor doesn't need, or must not do by itself.
const OPTIONS: [&str; 19] = [
    "--headless=new",
    "--remote-debugging-pipe",
    "--no-first-run",
    "--no-default-browser-check",
    "--no-service-autorun",
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-default-apps",
    "--disable-extensions",
    "--disable-sync",
    "--disable-breakpad",
    // Pages of extensions often talk to a server on this computer.
    "--disable-features=Translate,MediaRouter,OptimizationHints,AutofillServerCommunication,\
        LocalNetworkAccessChecks,LocalNetworkAccessChecksWebSockets,BlockInsecurePrivateNetworkRequests",
    "--metrics-recording-only",
    "--password-store=basic",
    "--autoplay-policy=no-user-gesture-required",
    "--font-render-hinting=none",
    // Pages work on behind others, as they do in tabs of the workbench.
    "--disable-background-timer-throttling",
    "--disable-backgrounding-occluded-windows",
    "--disable-renderer-backgrounding",
];

/// Sends to the browser from any thread.
#[derive(Clone)]
pub(super) struct Wire {
    out: mpsc::Sender<String>,
    last: Arc<AtomicU64>,
}

impl Wire {
    /// The answer has the same number.
    pub fn send(&self, session: Option<&str>, method: &str, params: Value) -> u64 {
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let mut call = serde_json::json!({"id": id, "method": method, "params": params});
        if let Some(session) = session {
            call["sessionId"] = session.into();
        }
        let _ = self.out.send(call.to_string());
        id
    }
}

pub(super) struct Program {
    child: Option<Child>,
    folder: Option<tempfile::TempDir>,
}

impl Drop for Program {
    /// It closes its files first, and then its folder goes away.
    fn drop(&mut self) {
        let (child, folder) = (self.child.take(), self.folder.take());
        thread::spawn(move || {
            if let Some(mut child) = child {
                for _ in 0..60 {
                    if !matches!(child.try_wait(), Ok(None)) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                let _ = child.kill();
                let _ = child.wait();
            }
            drop(folder);
        });
    }
}

/// Settings of the browser that have no option: the scripts of documents.
fn prefer(folder: &Path) -> Result<()> {
    let mut sites = json!({});
    sites[format!("{}:443,*", super::PAPER)] = json!({"setting": 2});
    let scripts = json!({"exceptions": {"javascript": sites}});
    let folder = folder.join("Default");
    fs::create_dir(&folder)?;
    let text = json!({"profile": {"content_settings": scripts}}).to_string();
    Ok(fs::write(folder.join("Preferences"), text)?)
}

/// The messages come in their order. The receiver closes when the browser ends.
pub(super) fn start(
    browser: &Path,
    scale: f32,
) -> Result<(Program, Wire, async_channel::Receiver<Value>)> {
    let folder = tempfile::TempDir::with_prefix("code-gpui-pages-")?;
    prefer(folder.path())?;
    let mut command = Command::new(browser);
    command
        .args(OPTIONS)
        .arg(format!("--force-device-scale-factor={scale}"))
        .arg(format!("--user-data-dir={}", folder.path().display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let (child, into, from) =
        spawn(&mut command).with_context(|| format!("Cannot start {}", browser.display()))?;
    let (out, to_send) = mpsc::channel::<String>();
    let (heard, hears) = async_channel::unbounded();
    thread::Builder::new()
        .name("pages: write".into())
        .spawn(move || write(into, &to_send))?;
    thread::Builder::new()
        .name("pages: read".into())
        .spawn(move || read(from, &heard))?;
    let program = Program {
        child: Some(child),
        folder: Some(folder),
    };
    let last = Arc::default();
    Ok((program, Wire { out, last }, hears))
}

fn write(mut into: PipeWriter, to_send: &mpsc::Receiver<String>) {
    for text in to_send {
        let mut bytes = text.into_bytes();
        bytes.push(0);
        if into.write_all(&bytes).is_err() {
            break;
        }
    }
}

fn read(from: PipeReader, heard: &async_channel::Sender<Value>) {
    let mut from = BufReader::with_capacity(256 * 1024, from);
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match from.read_until(0, &mut bytes) {
            Ok(1..) if bytes.pop() == Some(0) => {}
            _ => break,
        }
        if let Ok(message) = serde_json::from_slice(&bytes)
            && heard.send_blocking(message).is_err()
        {
            break;
        }
    }
}

/// The browser reads from file 3, and writes to file 4.
#[cfg(unix)]
fn spawn(command: &mut Command) -> std::io::Result<(Child, PipeWriter, PipeReader)> {
    use std::os::{fd::AsRawFd, unix::process::CommandExt};
    let (theirs, into) = std::io::pipe()?;
    let (from, answers) = std::io::pipe()?;
    let ends = [theirs.as_raw_fd(), answers.as_raw_fd()];
    let place = move || {
        let checked = |file: i32| match file {
            -1 => Err(std::io::Error::last_os_error()),
            file => Ok(file),
        };
        // One of them can have the number that the other one needs.
        // SAFETY: These calls are allowed between fork and exec, and both
        // files are open until then.
        unsafe {
            let first = checked(libc::fcntl(ends[0], libc::F_DUPFD_CLOEXEC, 10))?;
            let second = checked(libc::fcntl(ends[1], libc::F_DUPFD_CLOEXEC, 10))?;
            checked(libc::dup2(first, 3))?;
            checked(libc::dup2(second, 4))?;
        }
        Ok(())
    };
    // SAFETY: As above, and it takes no memory and no locks.
    let child = unsafe { command.pre_exec(place) }.spawn()?;
    Ok((child, into, from))
}

/// Here the browser has to know the numbers of its two ends.
#[cfg(windows)]
fn spawn(command: &mut Command) -> std::io::Result<(Child, PipeWriter, PipeReader)> {
    use ::windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
    use std::os::windows::io::AsRawHandle;
    let (theirs, into) = std::io::pipe()?;
    let (from, answers) = std::io::pipe()?;
    let ends = [theirs.as_raw_handle(), answers.as_raw_handle()];
    for end in ends {
        // SAFETY: Both are open.
        unsafe { SetHandleInformation(HANDLE(end), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
            .map_err(std::io::Error::other)?;
    }
    let [first, second] = ends.map(|end| end as usize);
    command.arg(format!("--remote-debugging-io-pipes={first},{second}"));
    Ok((command.spawn()?, into, from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn messages_end_with_a_zero() {
        let (from, mut into) = std::io::pipe().unwrap();
        let (heard, hears) = async_channel::unbounded();
        let reads = thread::spawn(move || read(from, &heard));
        into.write_all(b"{\"id\":1}\0{\"te").unwrap();
        into.write_all("xt\":\"ü\"}\0no\0{\"half\":".as_bytes())
            .unwrap();
        drop(into);
        reads.join().unwrap();
        let all: Vec<Value> = std::iter::from_fn(|| hears.try_recv().ok()).collect();
        assert_eq!(
            all,
            [
                serde_json::json!({"id": 1}),
                serde_json::json!({"text": "ü"})
            ]
        );
        assert!(hears.is_closed());

        let (from, into) = std::io::pipe().unwrap();
        let (out, to_send) = mpsc::channel();
        let wire = Wire {
            out,
            last: Arc::default(),
        };
        assert_eq!(wire.send(None, "A.b", serde_json::json!({})), 1);
        assert_eq!(
            wire.clone()
                .send(Some("S"), "C.d", serde_json::json!({"e": 1})),
            2
        );
        drop(wire);
        write(into, &to_send);
        let text = std::io::read_to_string(from).unwrap();
        let first = r#"{"id":1,"method":"A.b","params":{}}"#;
        let second = r#"{"id":2,"method":"C.d","params":{"e":1},"sessionId":"S"}"#;
        assert_eq!(text, format!("{first}\0{second}\0"));
    }
}
