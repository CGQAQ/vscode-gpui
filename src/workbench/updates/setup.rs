//! How this copy of the app came onto the computer, and how a new one takes
//! its place.
use crate::releases::Kept;
use std::{
    io,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    /// The setup program put it into a folder of the user, and can do so
    /// again.
    Setup,
    /// A bundle that the user replaces with one from a disk image.
    Bundle,
    /// Somebody built or unpacked it. Only its owner can replace it.
    Loose,
}

impl Origin {
    pub fn find() -> Self {
        let program = std::env::current_exe().unwrap_or_default();
        if cfg!(target_os = "macos") {
            return match bundle(&program) {
                true => Self::Bundle,
                false => Self::Loose,
            };
        }
        // The program is in the folder `bin` of its own folder.
        let folder = program.parent().and_then(Path::parent);
        let known = folder.is_some_and(|folder| {
            folder.join("code-gpui-bundle.json").is_file()
                && installed().is_some_and(|installed| same(&installed, folder))
        });
        match known {
            true => Self::Setup,
            false => Self::Loose,
        }
    }
}

fn bundle(program: &Path) -> bool {
    let mut parents = program.ancestors().skip(1);
    let ends = |path: Option<&Path>, name: &str| path.is_some_and(|path| path.ends_with(name));
    ends(parents.next(), "MacOS")
        && ends(parents.next(), "Contents")
        && (parents.next()).is_some_and(|app| app.extension().is_some_and(|end| end == "app"))
}

fn same(a: &Path, b: &Path) -> bool {
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    real(a).is_some_and(|a| Some(a) == real(b))
}

/// When this program was made. The setup program keeps the date.
pub fn built() -> Option<SystemTime> {
    let program = std::env::current_exe().ok()?;
    program.metadata().ok()?.modified().ok()
}

/// Where the setup program has put the app, by the name of
/// `scripts/windows-setup.iss`.
#[cfg(windows)]
fn installed() -> Option<PathBuf> {
    use ::windows::{Win32::System::Registry as reg, core::w};
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: The size is the one of the buffer, in bytes.
    let found = unsafe {
        reg::RegGetValueW(
            reg::HKEY_CURRENT_USER,
            w!(
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{7B1C7C0E-6A0B-4E0B-9C55-2C1E5B7A9D41}_is1"
            ),
            w!("InstallLocation"),
            reg::RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    let end = text.iter().position(|letter| *letter == 0)?;
    let path = found.is_ok().then(|| String::from_utf16(&text[..end]))?;
    path.ok().filter(|path| !path.is_empty()).map(Into::into)
}

#[cfg(not(windows))]
fn installed() -> Option<PathBuf> {
    None
}

/// Whether Windows runs this as an administrator. The setup is for one user,
/// who may be another one then.
#[cfg(windows)]
pub fn is_administrator() -> bool {
    // SAFETY: It only looks at this process.
    unsafe { ::windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool()
}

#[cfg(not(windows))]
pub fn is_administrator() -> bool {
    false
}

/// How many other processes run this program, for example for a command that
/// waits until a file is closed. The setup program could not replace it.
#[cfg(windows)]
pub fn others() -> io::Result<usize> {
    use ::windows::{
        Win32::{
            Foundation::HANDLE,
            System::{
                Diagnostics::ToolHelp::{
                    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                    TH32CS_SNAPPROCESS,
                },
                Threading::{
                    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                    QueryFullProcessImageNameW,
                },
            },
        },
        core::PWSTR,
    };
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};

    let own = std::env::current_exe()?;
    let name: Vec<u16> = (own.file_name().unwrap_or_default().to_string_lossy())
        .encode_utf16()
        .collect();
    let program = |id: u32| -> Option<PathBuf> {
        let mut text = vec![0u16; 1024];
        let mut length = text.len() as u32;
        // SAFETY: The new handle belongs to nothing else, and the length is
        // the one of the buffer.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
            let process = OwnedHandle::from_raw_handle(process.0);
            QueryFullProcessImageNameW(
                HANDLE(process.as_raw_handle()),
                PROCESS_NAME_WIN32,
                PWSTR(text.as_mut_ptr()),
                &mut length,
            )
            .ok()?;
        }
        String::from_utf16(&text[..length as usize])
            .ok()
            .map(Into::into)
    };
    let mut count = 0;
    // SAFETY: The new handle belongs to nothing else, and the structure knows
    // its size.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let all = OwnedHandle::from_raw_handle(all.0);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Process32FirstW(HANDLE(all.as_raw_handle()), &mut entry);
        while found.is_ok() {
            let file = &entry.szExeFile;
            let end = file.iter().position(|letter| *letter == 0);
            let id = entry.th32ProcessID;
            if file[..end.unwrap_or(file.len())] == name[..]
                && id != std::process::id()
                && program(id).is_some_and(|program| same(&program, &own))
            {
                count += 1;
            }
            found = Process32NextW(HANDLE(all.as_raw_handle()), &mut entry);
        }
    }
    Ok(count)
}

#[cfg(not(windows))]
pub fn others() -> io::Result<usize> {
    Ok(0)
}

/// What the setup program is told. It works without questions, waits until
/// the app is gone, and starts the new one.
#[cfg(windows)]
fn arguments(waits: &str) -> [String; 4] {
    [
        "/SILENT".into(),
        "/NORESTART".into(),
        "/UPDATE=1".into(),
        format!("/WAITFOR={waits}"),
    ]
}

/// Starts the setup program. This process has to end next.
#[cfg(windows)]
pub fn start(package: &Kept) -> io::Result<()> {
    use ::windows::{Win32::System::Threading::CreateMutexW, core::HSTRING};
    let name = format!("CodeGPUI.Update.{}", std::process::id());
    // SAFETY: The name lives longer than the call. Windows takes the handle
    // back when this process is over, which is what the setup waits for.
    unsafe { CreateMutexW(None, false, &HSTRING::from(&name))? };
    std::process::Command::new(package.path())
        .args(arguments(&name))
        .spawn()?;
    Ok(())
}

/// Shows what is in the disk image.
#[cfg(target_os = "macos")]
pub fn start(package: &Kept) -> io::Result<()> {
    let done = std::process::Command::new("/usr/bin/open")
        .arg(package.path())
        .status()?;
    match done.success() {
        true => Ok(()),
        false => Err(io::Error::other(format!("open ended with {done}."))),
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn start(_: &Kept) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bundle_has_its_program_deep_inside() {
        assert!(bundle(Path::new(
            "/Applications/Code GPUI.app/Contents/MacOS/code-gpui"
        )));
        assert!(!bundle(Path::new("/src/target/debug/code-gpui")));
        assert!(!bundle(Path::new("/src/Contents/MacOS/code-gpui")));
    }

    #[test]
    fn a_build_from_the_sources_is_loose() {
        assert_eq!(Origin::find(), Origin::Loose);
        assert!(built().unwrap() <= SystemTime::now());
        assert!(others().is_ok());
    }

    /// The script reads these names.
    #[cfg(windows)]
    #[test]
    fn the_setup_program_knows_the_arguments() {
        let script = include_str!("../../../scripts/windows-setup.iss");
        assert!(script.contains("{param:update|0}"));
        assert!(script.contains("{param:waitfor|}"));
        assert_eq!(arguments("a")[2..], ["/UPDATE=1", "/WAITFOR=a"]);
        assert!(script.contains("AppId={{7B1C7C0E-6A0B-4E0B-9C55-2C1E5B7A9D41}"));
    }
}
