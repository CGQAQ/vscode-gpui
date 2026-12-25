//! Git starts this program once more when somebody has to write a message or
//! type a password. That helper only brings the question to the window it
//! belongs to, and the answer back.
use super::routing::{
    Stream,
    door::{self, Bell, Door},
};
use anyhow::{Context as _, Result, ensure};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use std::{
    env,
    ffi::OsString,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const EDITOR: &str = "--git-editor";
const ASKPASS: &str = "--git-askpass";

// What the window tells its helpers. The scripts below use the first one.
const PROGRAM: &str = "CODE_GPUI_GIT_PROGRAM";
const ADDRESS: &str = "CODE_GPUI_GIT_ADDRESS";
const SECRET: &str = "CODE_GPUI_GIT_SECRET";

/// Git gives this to a shell, so it can use the names above.
pub(crate) const GIT_EDITOR: &str = "\"$CODE_GPUI_GIT_PROGRAM\" --git-editor";

const MOST: usize = 32 * 1024;
const PATIENCE: Duration = Duration::from_secs(5);
const ANSWERED: u8 = b'A';
const REFUSED: u8 = b'R';

/// Git and SSH start a program without any arguments of ours. So it has to be
/// a small script, which has no secrets.
fn script(kind: &str) -> String {
    format!(
        "#!/bin/sh\n# Asks in the window that has started Git.\nMSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' exec \"${PROGRAM}\" {ASKPASS} {kind} \"$1\"\n"
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Question {
    /// Let somebody write in this file. The answer has no text.
    Edit { path: PathBuf },
    /// A user name or a password for a server.
    Login { prompt: String },
    /// A passphrase, or whether to trust a server.
    Ssh { prompt: String },
}

impl Question {
    fn read(args: &[OsString]) -> Option<Result<Self>> {
        let text = |ix: usize| args.get(ix).and_then(|arg| arg.to_str());
        let question = match (text(0)?, args.len()) {
            (EDITOR, 2) => std::path::absolute(Path::new(&args[1]))
                .map(|path| Self::Edit { path })
                .context("Git has named no file."),
            (ASKPASS, 3) => {
                let prompt = args[2].to_string_lossy().trim_end().to_owned();
                match text(1) {
                    Some("https") => Ok(Self::Login { prompt }),
                    Some("ssh") => Ok(Self::Ssh { prompt }),
                    _ => Err(anyhow::anyhow!("This is only for Git.")),
                }
            }
            (EDITOR | ASKPASS, _) => Err(anyhow::anyhow!("This is only for Git.")),
            _ => return None,
        };
        Some(question)
    }
}

/// Be the helper, if these arguments say so. The number is the exit code.
pub(crate) fn run(args: &[OsString]) -> Option<i32> {
    let question = Question::read(args)?;
    if args[0] == ASKPASS {
        // The end of Git does not end its helpers everywhere.
        thread::spawn(|| {
            while !door::is_unread(&std::io::stdout()) {
                thread::sleep(Duration::from_millis(500));
            }
            std::process::exit(1);
        });
    }
    let done = question.and_then(|question| {
        let var = |name| env::var(name).context("No window has started this Git.");
        ask(&var(ADDRESS)?, &var(SECRET)?, &question)
    });
    Some(match done {
        Ok(Some(answer)) => {
            let mut output = std::io::stdout().lock();
            let done = if answer.is_empty() && args[0] == EDITOR {
                Ok(())
            } else {
                output
                    .write_all(answer.as_bytes())
                    .and_then(|()| output.write_all(b"\n"))
                    .and_then(|()| output.flush())
            };
            i32::from(done.is_err())
        }
        // Git says what this means for the command.
        Ok(None) => 1,
        Err(error) => {
            eprintln!("Code GPUI: {error:#}");
            1
        }
    })
}

/// Nothing if somebody does not want to answer.
fn ask(address: &str, secret: &str, question: &Question) -> Result<Option<String>> {
    let mut stream = door::enter(address)?;
    let text = serde_json::to_vec(question)?;
    ensure!(text.len() <= MOST, "The question is too long.");
    let mut frame = secret.as_bytes().to_vec();
    frame.extend((text.len() as u32).to_le_bytes());
    frame.extend(text);
    stream.write_all(&frame)?;
    let mut kind = [0];
    door::read(&mut stream, &mut kind, None).context("The window is closed.")?;
    if kind[0] != ANSWERED {
        return Ok(None);
    }
    let text = read_text(&mut stream)?;
    Ok(Some(String::from_utf8(text)?))
}

fn read_text(stream: &mut Stream) -> Result<Vec<u8>> {
    let until = Some(Instant::now() + PATIENCE);
    let mut length = [0; 4];
    door::read(stream, &mut length, until)?;
    let length = u32::from_le_bytes(length) as usize;
    ensure!(length <= MOST, "The text is too long.");
    let mut text = vec![0; length];
    door::read(stream, &mut text, until)?;
    Ok(text)
}

/// Whether both are the same, in a time that tells nothing about the place
/// of the first difference.
fn is_same(one: &[u8], other: &[u8]) -> bool {
    let different = |sum, (a, b): (&u8, &u8)| sum | (a ^ b);
    one.len() == other.len() && one.iter().zip(other).fold(0, different) == 0
}

/// A question that waits for its window.
pub(crate) struct Call {
    pub question: Question,
    pub answer: Answer,
}

impl Call {
    /// A question from another computer, and where its answer arrives.
    pub fn new(question: Question) -> (Self, async_channel::Receiver<String>) {
        let (sender, answer) = async_channel::bounded(1);
        let call = Self {
            question,
            answer: Answer(sender),
        };
        (call, answer)
    }
}

/// Dropping it tells the helper that there is no answer.
pub(crate) struct Answer(async_channel::Sender<String>);

impl Answer {
    pub fn give(self, text: String) {
        let _ = self.0.try_send(text);
    }

    /// Git has gone, and nobody needs the answer any more.
    pub fn is_unwanted(&self) -> bool {
        self.0.is_closed()
    }

    /// Wait for that.
    pub async fn unwanted(&self) {
        self.0.closed().await;
    }
}

/// Where the helpers of one window come to.
pub(crate) struct Reception {
    address: String,
    secret: String,
    bell: Bell,
    closed: Arc<AtomicBool>,
}

fn random() -> Result<String> {
    let mut bytes = [0; 32];
    let filled = SystemRandom::new().fill(&mut bytes);
    filled.map_err(|_| anyhow::anyhow!("No random numbers."))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

impl Reception {
    pub fn open() -> Result<(Self, async_channel::Receiver<Call>)> {
        let secret = random()?;
        let mut door = Door::open(&random()?[..24])?;
        let (sender, calls) = async_channel::unbounded();
        let closed = Arc::new(AtomicBool::new(false));
        let reception = Self {
            address: door.address(),
            secret: secret.clone(),
            bell: door.bell(),
            closed: closed.clone(),
        };
        let listen = move || {
            while let Ok(came) = door.next() {
                if closed.load(Ordering::Relaxed) || sender.is_closed() {
                    break;
                }
                let Some(stream) = came else { continue };
                let (secret, sender) = (secret.clone(), sender.clone());
                let serve = move || {
                    let _ = serve(stream, &secret, &sender);
                };
                let _ = thread::Builder::new()
                    .name("git-helper".into())
                    .spawn(serve);
            }
        };
        thread::Builder::new()
            .name("git-helpers".into())
            .spawn(listen)?;
        Ok((reception, calls))
    }

    /// What Git needs to have in its environment, besides the names of the
    /// helpers.
    pub fn env(&self) -> Result<[(&'static str, String); 3]> {
        let program = env::current_exe()?;
        let program = program.to_str().context("Unusual program path")?;
        #[cfg(windows)]
        let program = program.replace('\\', "/");
        Ok([
            (PROGRAM, program.to_owned()),
            (ADDRESS, self.address.clone()),
            (SECRET, self.secret.clone()),
        ])
    }
}

impl Drop for Reception {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
        self.bell.ring();
    }
}

fn serve(mut stream: Stream, secret: &str, calls: &async_channel::Sender<Call>) -> Result<()> {
    let until = Some(Instant::now() + PATIENCE);
    let mut told = vec![0; secret.len()];
    door::read(&mut stream, &mut told, until)?;
    ensure!(is_same(&told, secret.as_bytes()), "Unknown helper");
    let question = serde_json::from_slice(&read_text(&mut stream)?)?;
    let (call, answers) = Call::new(question);
    calls.send_blocking(call)?;
    loop {
        match answers.try_recv() {
            Ok(text) => {
                let mut frame = vec![ANSWERED];
                frame.extend((text.len() as u32).to_le_bytes());
                frame.extend(text.into_bytes());
                return Ok(stream.write_all(&frame)?);
            }
            Err(async_channel::TryRecvError::Closed) => {
                return Ok(stream.write_all(&[REFUSED])?);
            }
            Err(async_channel::TryRecvError::Empty) if door::is_gone(&stream) => return Ok(()),
            Err(async_channel::TryRecvError::Empty) => thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// The scripts for Git and for SSH, in a folder of the app.
pub(crate) fn scripts(folder: &Path) -> Result<[PathBuf; 2]> {
    std::fs::create_dir_all(folder)?;
    let write = |name: &str, kind: &str| -> Result<PathBuf> {
        let (path, text) = (folder.join(name), script(kind));
        if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
            return Ok(path);
        }
        // Another window can start it right now, so it is never half there.
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(text.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::Permissions::from_mode(0o700);
            file.as_file().set_permissions(mode)?;
        }
        crate::long_path::persist(file, &path)?;
        Ok(path)
    };
    Ok([
        write("askpass.sh", "https")?,
        write("ssh-askpass.sh", "ssh")?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(all: &[&str]) -> Vec<OsString> {
        all.iter().map(OsString::from).collect()
    }

    #[test]
    fn only_the_arguments_of_git_make_a_helper() {
        assert!(Question::read(&args(&[])).is_none());
        assert!(Question::read(&args(&["file.txt", EDITOR])).is_none());
        assert!(Question::read(&args(&[EDITOR])).unwrap().is_err());
        assert!(
            Question::read(&args(&[ASKPASS, "ftp", "x"]))
                .unwrap()
                .is_err()
        );
        let prompt = "Username for 'https://example.invalid': ";
        let read = |all: &[&str]| Question::read(&args(all)).unwrap().unwrap();
        let expected = Question::Login {
            prompt: prompt.trim_end().into(),
        };
        assert_eq!(read(&[ASKPASS, "https", prompt]), expected);
        let Question::Edit { path } = read(&[EDITOR, ".git/COMMIT_EDITMSG"]) else {
            panic!();
        };
        assert!(path.is_absolute() && path.ends_with(".git/COMMIT_EDITMSG"));
    }

    #[test]
    fn questions_come_with_the_secret_and_get_an_answer() {
        let (reception, calls) = Reception::open().unwrap();
        let (address, secret) = (reception.address.clone(), reception.secret.clone());
        let question = Question::Login {
            prompt: "Password".into(),
        };
        let start = |secret: &str| {
            let (address, secret) = (address.clone(), secret.to_owned());
            let question = question.clone();
            thread::spawn(move || ask(&address, &secret, &question))
        };
        // Texts that do not fit into the pipe at once arrive as well.
        let long = "ä".repeat(MOST / 2);
        for answer in ["", "secret word", long.as_str()] {
            let helper = start(&secret);
            let call = calls.recv_blocking().unwrap();
            assert_eq!(call.question, question);
            assert!(!call.answer.is_unwanted());
            call.answer.give(answer.into());
            assert_eq!(helper.join().unwrap().unwrap().as_deref(), Some(answer));
        }
        // Somebody presses Escape.
        let helper = start(&secret);
        drop(calls.recv_blocking().unwrap());
        assert_eq!(helper.join().unwrap().unwrap(), None);

        let wrong = "0".repeat(secret.len());
        assert!(start(&wrong).join().unwrap().is_err());
        assert!(calls.try_recv().is_err());
    }

    #[test]
    fn both_sides_notice_that_the_other_one_has_gone() {
        let (reception, calls) = Reception::open().unwrap();
        let mut stream = door::enter(&reception.address).unwrap();
        let text = serde_json::to_vec(&Question::Ssh { prompt: "?".into() }).unwrap();
        stream.write_all(reception.secret.as_bytes()).unwrap();
        stream
            .write_all(&(text.len() as u32).to_le_bytes())
            .unwrap();
        stream.write_all(&text).unwrap();
        let call = calls.recv_blocking().unwrap();
        assert!(!call.answer.is_unwanted());
        drop(stream);
        for _ in 0..100 {
            if call.answer.is_unwanted() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(call.answer.is_unwanted());

        let (address, secret) = (reception.address.clone(), reception.secret.clone());
        drop(reception);
        for _ in 0..100 {
            if calls.is_closed() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(calls.is_closed());
        assert!(ask(&address, &secret, &Question::Ssh { prompt: "?".into() }).is_err());
    }

    #[test]
    fn a_pipe_tells_when_nobody_reads_it() {
        let (mut reader, writer) = std::io::pipe().unwrap();
        assert!(!door::is_unread(&writer));
        (&writer).write_all(b"x").unwrap();
        assert!(!door::is_unread(&writer));
        std::io::Read::read_exact(&mut reader, &mut [0]).unwrap();
        drop(reader);
        assert!(door::is_unread(&writer));
    }

    #[test]
    fn scripts_have_no_secrets_and_stay_as_they_are() {
        let folder = tempfile::tempdir().unwrap();
        let [login, ssh] = scripts(folder.path()).unwrap();
        let text = std::fs::read_to_string(&login).unwrap();
        assert!(text.starts_with("#!/bin/sh\n"), "{text}");
        assert!(text.ends_with("exec \"$CODE_GPUI_GIT_PROGRAM\" --git-askpass https \"$1\"\n"));
        assert!(!text.contains(SECRET) && !text.contains(ADDRESS));
        let time = |path: &Path| path.metadata().unwrap().modified().unwrap();
        let before = [time(&login), time(&ssh)];
        assert_eq!(
            scripts(folder.path()).unwrap(),
            [login.clone(), ssh.clone()]
        );
        assert_eq!([time(&login), time(&ssh)], before);
        assert_eq!(folder.path().read_dir().unwrap().count(), 2);
    }
}
