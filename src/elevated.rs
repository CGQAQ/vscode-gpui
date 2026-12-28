//! Files that only an administrator may change. The text goes to a temporary
//! file first. Then the system asks for more rights, and this program starts
//! once more to put the text into its place.
use anyhow::{Context as _, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    ffi::{OsStr, OsString},
    fmt, fs,
    io::{Read as _, Write as _},
    path::Path,
};

const FLAG: &str = "--write-elevated";
/// What the title of a window says if the app may do everything.
pub const MARK: &str = if cfg!(windows) {
    "[Administrator]"
} else {
    "[Superuser]"
};
const MOST: u64 = crate::document::MOST as u64;

/// The user did not give the permission.
#[derive(Debug)]
pub struct Declined;

impl fmt::Display for Declined {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("The permission was not granted")
    }
}

impl std::error::Error for Declined {}

/// Whether the app itself may do what an administrator may.
pub fn is_administrator() -> bool {
    static KNOWN: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        // The titles in checks are the same for everybody.
        !cfg!(feature = "smoke") && has_all_rights()
    });
    *KNOWN
}

#[cfg(windows)]
fn has_all_rights() -> bool {
    unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool()
}

#[cfg(unix)]
fn has_all_rights() -> bool {
    unsafe { libc::geteuid() == 0 }
}

/// What the program with more rights has to do, if this is that program.
pub fn worker(args: &[OsString]) -> Option<Result<()>> {
    let [flag, from, to, digest] = args else {
        return None;
    };
    (flag == FLAG).then(|| put(Path::new(from), Path::new(to), digest))
}

fn digest(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Others can write to the temporary file, so check that it has the text that
/// the user saw. The file itself stays the same one, with its owner and its
/// permissions.
fn put(from: &Path, to: &Path, expected: &OsStr) -> Result<()> {
    let mut bytes = vec![];
    let file = fs::File::open(from).context("The text to save is missing")?;
    file.take(MOST + 1).read_to_end(&mut bytes)?;
    ensure!(
        expected == digest(&bytes).as_str(),
        "The text to save has changed"
    );
    let meta = fs::metadata(to).context("The file to save is missing")?;
    ensure!(
        to.is_absolute() && meta.is_file(),
        "Only a file can be saved"
    );
    let locked = meta.permissions().readonly();
    if locked {
        crate::document::unlock(to)?;
    }
    let written = overwrite(to, &bytes);
    if locked {
        fs::set_permissions(to, meta.permissions())?;
    }
    written.context("Could not write the file")
}

fn overwrite(to: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = fs::OpenOptions::new().write(true).truncate(true).open(to)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Replaces the contents of a file. This waits for the user, so call it in the
/// background.
pub fn write(to: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = tempfile::Builder::new().prefix("code-gpui-").tempfile()?;
    file.write_all(bytes)?;
    // Another program can't read it on Windows while it is open for writing.
    let from = file.into_temp_path();
    let args = [
        FLAG.into(),
        from.as_os_str().to_owned(),
        to.as_os_str().to_owned(),
        digest(bytes).into(),
    ];
    let program = std::env::current_exe()?;
    #[cfg(feature = "smoke")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--smoke-test")
    {
        // Nobody could answer the question of the system.
        let done = std::process::Command::new(program).args(args).status()?;
        ensure!(done.success(), "Could not write the file");
        return Ok(());
    }
    let worked = run(&program, &args)?;
    ensure!(worked, "Could not write the file with more rights");
    Ok(())
}

/// A command line that programs split into the same words again.
#[cfg(any(windows, test))]
fn line(args: &[OsString]) -> OsString {
    let mut line = OsString::new();
    for (ix, arg) in args.iter().enumerate() {
        if ix > 0 {
            line.push(" ");
        }
        line.push("\"");
        line.push(arg);
        // The last backslash would escape the quote.
        if arg.to_string_lossy().ends_with('\\') {
            line.push("\\");
        }
        line.push("\"");
    }
    line
}

#[cfg(windows)]
fn run(program: &Path, args: &[OsString]) -> Result<bool> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows::{
        Win32::{
            Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE},
            System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
            UI::{
                Shell::{
                    SEE_MASK_NO_CONSOLE, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
                    SHELLEXECUTEINFOW, ShellExecuteExW,
                },
                WindowsAndMessaging::SW_HIDE,
            },
        },
        core::{PCWSTR, w},
    };
    let wide = |text: &OsStr| -> Vec<u16> { text.encode_wide().chain([0]).collect() };
    let (program, line) = (wide(program.as_os_str()), wide(&line(args)));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_NO_CONSOLE,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(line.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    struct Owned(HANDLE);
    impl Drop for Owned {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
    // SAFETY: The strings outlive the call, and the size is that of the struct.
    if let Err(error) = unsafe { ShellExecuteExW(&mut info) } {
        return Err(if error.code() == ERROR_CANCELLED.to_hresult() {
            Declined.into()
        } else {
            error.into()
        });
    }
    let process = Owned(info.hProcess);
    let mut code = 1;
    // SAFETY: The handle belongs to this function and is still open.
    unsafe {
        WaitForSingleObject(process.0, INFINITE);
        GetExitCodeProcess(process.0, &mut code)?;
    }
    Ok(code == 0)
}

/// Runs a few lines for `sh` that need an administrator. They get the paths as
/// `$1`, `$2` and so on. This waits for the user too.
#[cfg(unix)]
pub fn shell(script: &str, paths: &[&Path]) -> Result<()> {
    let mut args = vec!["-c".into(), script.into(), "sh".into()];
    args.extend(paths.iter().map(|path| path.as_os_str().to_owned()));
    ensure!(
        run(Path::new("/bin/sh"), &args)?,
        "The administrator could not do it either"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
fn run(program: &Path, args: &[OsString]) -> Result<bool> {
    // The script gets the words as they are and quotes them itself.
    let mut command = std::process::Command::new("/usr/bin/osascript");
    for line in [
        "on run argv",
        "set told to \"\"",
        "repeat with part in argv",
        "set told to told & quoted form of (part as text) & \" \"",
        "end repeat",
        "do shell script told with administrator privileges",
        "end run",
    ] {
        command.arg("-e").arg(line);
    }
    let done = command.arg("--").arg(program).args(args).output()?;
    // This is the number of "User canceled".
    let declined = String::from_utf8_lossy(&done.stderr).contains("(-128)");
    ensure!(!declined, Declined);
    Ok(done.status.success())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn run(program: &Path, args: &[OsString]) -> Result<bool> {
    let done = std::process::Command::new("pkexec")
        .arg(program)
        .args(args)
        .status()
        .context("Saving with more rights needs pkexec")?;
    // The user closed the dialog, or is not allowed to.
    ensure!(!matches!(done.code(), Some(126 | 127)), Declined);
    Ok(done.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(from: &Path, to: &Path, text: &str) -> Vec<OsString> {
        vec![
            FLAG.into(),
            from.into(),
            to.into(),
            digest(text.as_bytes()).into(),
        ]
    }

    #[test]
    fn the_file_keeps_its_place_and_its_permissions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let [from, to] = ["new.txt", "hosts"].map(|name| dir.path().join(name));
        fs::write(&from, "new")?;
        fs::write(&to, "the old text")?;
        let mut permissions = fs::metadata(&to)?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&to, permissions)?;
        worker(&args(&from, &to, "new")).unwrap()?;
        assert_eq!(fs::read_to_string(&to)?, "new");
        assert!(fs::metadata(&to)?.permissions().readonly());
        crate::document::unlock(&to)?;
        Ok(())
    }

    #[test]
    fn only_the_text_that_the_user_saw_is_written() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let [from, to] = ["new.txt", "hosts"].map(|name| dir.path().join(name));
        fs::write(&from, "something else")?;
        fs::write(&to, "old")?;
        assert!(worker(&args(&from, &to, "new")).unwrap().is_err());
        assert_eq!(fs::read_to_string(&to)?, "old");
        // Nor does it make new files.
        let missing = dir.path().join("missing");
        assert!(
            worker(&args(&from, &missing, "something else"))
                .unwrap()
                .is_err()
        );
        assert!(!missing.exists());
        Ok(())
    }

    #[test]
    fn other_arguments_start_the_editor() {
        assert!(worker(&[]).is_none());
        assert!(worker(&["file.txt".into()]).is_none());
        let four = ["a", "b", "c", "d"].map(OsString::from);
        assert!(worker(&four).is_none());
    }

    #[test]
    fn words_stay_together() {
        let words = [r"C:\a b\c.txt", r"C:\"].map(OsString::from);
        assert_eq!(line(&words), r#""C:\a b\c.txt" "C:\\""#);
    }
}
