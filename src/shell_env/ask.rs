//! The shell starts this program once more, which prints its variables.
use super::{ASKING, FOUND, Vars};
use std::{
    env,
    ffi::{OsStr, OsString},
    hash::{BuildHasher as _, RandomState},
    io::{IsTerminal as _, Read as _, Write as _},
    os::unix::{
        ffi::{OsStrExt as _, OsStringExt as _},
        process::CommandExt as _,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
};

const FLAG: &str = "--print-environment";
/// The files of a shell can leave slow parts out while this is set.
const RESOLVING: &str = "VSCODE_RESOLVING_ENVIRONMENT";
const MOST: u64 = 4 * 1024 * 1024;

/// Prints the variables, if the shell has started this program for that.
pub fn worker(args: &[OsString]) -> Option<std::io::Result<()>> {
    let [flag, mark] = args else {
        return None;
    };
    (flag == FLAG).then(|| {
        let mut out = std::io::stdout().lock();
        out.write_all(&packed(mark.as_bytes(), env::vars_os()))?;
        out.flush()
    })
}

fn packed(mark: &[u8], vars: impl Iterator<Item = (OsString, OsString)>) -> Vec<u8> {
    let mut bytes = [mark, b"\0"].concat();
    for (name, value) in vars {
        for part in [name.as_bytes(), b"=", value.as_bytes(), b"\0"] {
            bytes.extend_from_slice(part);
        }
    }
    bytes.extend_from_slice(mark);
    bytes.push(0);
    bytes
}

/// The files of the shell can print something of their own around it.
fn unpacked(mark: &str, bytes: &[u8]) -> Option<Vars> {
    let mark = [mark.as_bytes(), b"\0"].concat();
    let find = |bytes: &[u8]| bytes.windows(mark.len()).position(|part| part == mark);
    let bytes = &bytes[find(bytes)? + mark.len()..];
    let vars = bytes[..find(bytes)?].split(|byte| *byte == 0);
    let vars = vars.filter_map(|var| {
        // The value can have the same sign.
        let end = var.iter().position(|byte| *byte == b'=')?;
        let text = |bytes: &[u8]| OsString::from_vec(bytes.to_vec());
        Some((text(&var[..end]), text(&var[end + 1..])))
    });
    Some(vars.filter(|(name, _)| !is_own(name)).collect())
}

/// What belongs to that shell alone, or to the session of the user.
fn is_own(name: &OsStr) -> bool {
    let own = ["", "_", "SHLVL", "PWD", "OLDPWD", "XDG_RUNTIME_DIR"];
    name == RESOLVING || own.iter().any(|own| name == *own)
}

fn command(shell: &Path, program: &Path, mark: &str) -> Command {
    let name = shell.file_name().unwrap_or_default().to_string_lossy();
    let program = program.to_string_lossy();
    let escaped = program.replace('\'', r"'\''");
    let (args, start): (&[&str], _) = match name.as_ref() {
        "pwsh" | "pwsh-preview" => (
            &["-Login", "-Command"],
            format!("& '{}'", program.replace('\'', "''")),
        ),
        "nu" => (&["-i", "-l", "-c"], format!("^'{program}'")),
        "csh" | "tcsh" => (&["-ic"], format!("'{escaped}'")),
        _ => (&["-i", "-l", "-c"], format!("'{escaped}'")),
    };
    let mut command = Command::new(shell);
    command.args(args).arg(format!("{start} {FLAG} {mark}"));
    command.env(RESOLVING, "1");
    command
}

/// Ends the shell with all that it has started, also when it still asks
/// something.
struct Shell(Child);

impl Drop for Shell {
    fn drop(&mut self) {
        // SAFETY: Nobody has waited for the child yet, so its number is not
        // used again. It leads a group of its own.
        unsafe { libc::killpg(self.0.id() as libc::pid_t, libc::SIGKILL) };
        let _ = self.0.wait();
    }
}

fn ask(mut command: Command, mark: &str) -> std::io::Result<Vars> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // SAFETY: `setsid` may run between fork and exec. The shell then has no
    // terminal that it could take away from another program.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut shell = Shell(command.spawn()?);
    let out = shell.0.stdout.take().expect("piped");
    let (mut out, mut bytes) = (out.take(MOST), vec![]);
    let mut part = [0; 16 * 1024];
    loop {
        let count = out.read(&mut part)?;
        bytes.extend_from_slice(&part[..count]);
        // Something that the shell has started can keep its output open.
        if let Some(vars) = unpacked(mark, &bytes) {
            return Ok(vars);
        }
        if count == 0 {
            return Err(std::io::Error::other("It did not run a command."));
        }
    }
}

/// Whether this program got its variables from a terminal.
fn has_all() -> bool {
    let term = env::var_os("TERM").unwrap_or_default();
    let is_real = !["", "dumb", "linux"].iter().any(|none| term == *none);
    is_real || std::io::stdout().is_terminal() || std::io::stderr().is_terminal()
}

/// Asks in the background, once and before there is a window.
pub fn start() {
    let Ok(program) = env::current_exe() else {
        return;
    };
    if has_all() {
        return;
    }
    let shell = env::var_os("SHELL").map(PathBuf::from);
    let shell = shell.filter(|path| path.is_absolute());
    let shell = shell.unwrap_or_else(|| "/bin/sh".into());
    let (answered, asking) = async_channel::bounded(1);
    *ASKING.lock().unwrap_or_else(|lock| lock.into_inner()) = Some(asking);
    thread::spawn(move || {
        let mark = format!("env{:016x}", RandomState::new().hash_one(FLAG));
        let vars = ask(command(&shell, &program, &mark), &mark);
        let vars = vars.map_err(|error| format!("{}: {error}", shell.display()));
        let _ = FOUND.set(vars);
        drop(answered);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt as _, time::Instant};

    #[test]
    fn variables_survive_what_a_shell_prints_around_them() {
        let vars = [
            ("PATH", "/a:/b"),
            ("LINES", "one\ntwo"),
            ("OPTIONS", "a=b"),
            ("EMPTY", ""),
            ("PWD", "/"),
            ("_", "x"),
        ];
        let vars = vars.map(|(name, value)| (name.into(), value.into()));
        let mut bytes = b"Welcome! mark env\n".to_vec();
        bytes.extend(packed(b"mark", vars.clone().into_iter()));
        bytes.extend(b"mark\0logout");
        assert_eq!(
            unpacked("mark", &bytes),
            Some(vars[..4].iter().cloned().collect())
        );
        assert_eq!(unpacked("mark", &bytes[..40]), None);
        assert_eq!(unpacked("other", &bytes), None);
    }

    #[test]
    fn only_these_two_words_print_variables() {
        for args in [&[][..], &["--print-environment"], &["a.txt", "b.txt"]] {
            let args: Vec<_> = args.iter().map(OsString::from).collect();
            assert!(worker(&args).is_none(), "{args:?}");
        }
    }

    #[test]
    fn a_shell_tells_what_its_files_set() {
        let dir = tempfile::tempdir().unwrap();
        // The program itself is a test here, so a script takes its place.
        let program = dir.path().join("it's the app");
        let script = "#!/bin/sh\nprintf '%s\\0ADDED=%s\\0ASKED=%s\\0%s\\0' \"$2\" \"$ADDED\" \"$1\" \"$2\"\n";
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let profile = "echo Hello\nexport ADDED=\"two words\"\nsleep 20 &\n";
        fs::write(dir.path().join(".profile"), profile).unwrap();
        let mut shell = command(Path::new("/bin/sh"), &program, "mark");
        shell.env("HOME", dir.path()).env_remove("ENV");
        let begin = Instant::now();
        let vars = ask(shell, "mark").unwrap();
        assert!(begin.elapsed().as_secs() < 15);
        let vars: Vec<_> = vars
            .iter()
            .map(|(name, value)| (name.to_str().unwrap(), value.to_str().unwrap()))
            .collect();
        assert_eq!(vars, [("ADDED", "two words"), ("ASKED", FLAG)]);
    }

    #[test]
    fn a_shell_that_fails_gives_no_variables() {
        let mut silent = Command::new("/bin/sh");
        silent.args(["-c", "echo mark"]);
        assert!(ask(silent, "mark").is_err());
        assert!(ask(Command::new("/missing/shell"), "mark").is_err());
    }
}
