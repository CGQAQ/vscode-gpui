use super::{Path, PathBuf, Result, ensure, validate_name};
use crate::long_path::{simplified, unlimited};
use anyhow::Context;
use std::{
    fs::{self, File},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Prefix},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION},
        Storage::FileSystem::{
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_SHARE_READ, FILE_SHARE_WRITE, MOVE_FILE_FLAGS, MoveFileExW,
        },
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::Shell::{
            BHID_Transfer, FOLDERID_RecycleBinFolder, IShellItem, ITransferSource, KF_FLAG_DEFAULT,
            SHCreateItemFromParsingName, SHGetKnownFolderItem, TSF_NORMAL,
        },
    },
    core::HSTRING,
};

pub(super) fn validate(name: &str) -> Result<()> {
    validate_open_name(name)?;
    ensure!(
        ![".svn", ".hg", ".DS_Store", "$Recycle.Bin"]
            .iter()
            .any(|s| name.eq_ignore_ascii_case(s)),
        "This name is reserved or invalid on Windows"
    );
    Ok(())
}

// Read-only opens (for example .git/COMMIT_EDITMSG) don't mutate an
// Explorer entry. They still have to reject DOS devices and streams.
pub(crate) fn validate_open_name(name: &str) -> Result<()> {
    // DOS device names also apply with extensions, spaces before a dot, and
    // the superscript digit variants recognized by Windows.
    let stem = name
        .split('.')
        .next()
        .unwrap()
        .trim_end()
        .to_ascii_uppercase();
    let numbered = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    ensure!(
        !name.contains(':')
            && !name.chars().any(char::is_control)
            && !name.ends_with([' ', '.'])
            && !name.contains(['<', '>', '"', '|', '?', '*'])
            && !matches!(
                stem.as_str(),
                "AUX" | "PRN" | "CON" | "NUL" | "CONIN$" | "CONOUT$"
            )
            && !numbered.is_some_and(|n| n.chars().count() == 1 && "123456789¹²³".contains(n)),
        "This name is reserved or invalid on Windows"
    );
    Ok(())
}

fn pin(path: &Path) -> Result<File> {
    // Keep the directory open without delete sharing. Reject
    // junctions as well as symlinks, without dereferencing either one.
    let handle = File::options()
        .read(true)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(path)?;
    let meta = handle.metadata()?;
    ensure!(
        meta.is_dir() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0,
        "Cannot modify a linked directory"
    );
    Ok(handle)
}

fn directory(root: &Path, parent: &Path) -> Result<Vec<File>> {
    ensure!(root.is_absolute(), "Expected an absolute workspace path");
    let relative = parent.strip_prefix(root).context("Outside the workspace")?;
    let mut dir = root.to_owned();
    let mut handles = vec![pin(root)?];
    for component in relative.components() {
        let Component::Normal(name) = component else {
            anyhow::bail!("Cannot traverse parent directories");
        };
        dir.push(name);
        handles.push(pin(&dir)?);
    }
    // Compare canonical names to reject aliases such as an 8.3 spelling
    // of a protected directory, even when it predates the workspace root.
    let actual = parent.canonicalize()?;
    ensure!(
        simplified(&actual) == simplified(parent),
        "Directory changed. Refresh the Explorer."
    );
    for part in actual.components() {
        if let Component::Normal(name) = part {
            validate_name(name.to_str().context("Invalid directory name")?)?;
        }
    }
    Ok(handles)
}

// Path equality ignores trailing separators and dots. Compare the spelling,
// but treat both separators alike: `root.join(".vscode/tasks.json")` is valid.
fn same_spelling(a: &Path, b: &Path) -> bool {
    let units = |path: &Path| -> Vec<u16> {
        path.as_os_str()
            .encode_wide()
            .map(|c| {
                if c == u16::from(b'/') {
                    u16::from(b'\\')
                } else {
                    c
                }
            })
            .collect()
    };
    units(a) == units(b)
}

fn entry(root: &Path, path: &Path) -> Result<Vec<File>> {
    ensure!(root != path, "Cannot modify the workspace root");
    let parent = path.parent().context("Expected a workspace item")?;
    let name = path.file_name().context("Expected a file or folder name")?;
    ensure!(same_spelling(&parent.join(name), path), "Invalid item path");
    validate_name(name.to_str().context("Invalid item name")?)?;
    let handles = directory(root, parent)?;
    let meta = path.symlink_metadata()?;
    ensure!(
        (meta.is_file() || meta.is_dir())
            && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
            && simplified(&path.canonicalize()?) == simplified(path),
        "Expected a regular file or folder without links"
    );
    Ok(handles)
}

pub(crate) fn open_config(root: &Path, path: &Path) -> Result<File> {
    let _handles = entry(root, path)?;
    let file = File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0,
        "Expected a regular config file"
    );
    Ok(file)
}

pub fn create(root: &Path, parent: &Path, name: &str, folder: bool) -> Result<PathBuf> {
    validate_name(name)?;
    let _handles = directory(root, parent)?;
    let path = parent.join(name);
    if folder {
        fs::create_dir(&path)?;
    } else {
        File::create_new(&path)?;
    }
    Ok(path)
}

pub(in crate::workspace) fn create_file(root: &Path, path: &Path) -> Result<File> {
    let _handles = directory(root, path.parent().context("Missing parent folder")?)?;
    validate_name(
        path.file_name()
            .and_then(|s| s.to_str())
            .context("Invalid file name")?,
    )?;
    Ok(File::create_new(path)?)
}

pub fn rename(root: &Path, path: &Path, name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    let destination = path.with_file_name(name);
    move_file(root, path, &destination)?;
    Ok(destination)
}

pub(in crate::workspace) fn move_file(root: &Path, path: &Path, destination: &Path) -> Result<()> {
    move_between(root, path, root, destination)
}

pub(in crate::workspace) fn move_between(
    root: &Path,
    path: &Path,
    target_root: &Path,
    destination: &Path,
) -> Result<()> {
    let _handles = entry(root, path)?;
    let _target = directory(
        target_root,
        destination.parent().context("Missing parent folder")?,
    )?;
    validate_name(
        destination
            .file_name()
            .and_then(|s| s.to_str())
            .context("Invalid file name")?,
    )?;

    let native = |path| HSTRING::from(&*unlimited(path));
    let (from, to) = (native(path), native(destination));
    let until = Instant::now() + PATIENCE;
    loop {
        // SAFETY: both absolute paths live through the call. Omitting
        // MOVEFILE_REPLACE_EXISTING makes the collision check atomic.
        match unsafe { MoveFileExW(&from, &to, MOVE_FILE_FLAGS(0)) } {
            Err(error) if is_busy(&error) && Instant::now() < until => {
                thread::sleep(Duration::from_millis(10));
            }
            result => return Ok(result?),
        }
    }
}

/// How long to wait for other programs. Virus scanners read new files for a
/// moment, and Windows doesn't move a folder while one of its files is open.
const PATIENCE: Duration = Duration::from_millis(500);

fn is_busy(error: &windows::core::Error) -> bool {
    [ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION]
        .iter()
        .any(|code| error.code() == code.to_hresult())
}

pub(in crate::workspace) fn remove_staged(root: &Path, path: &Path, folder: bool) -> Result<()> {
    let _handles = entry(root, path)?;
    if folder {
        fs::remove_dir(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn recycle(root: &Path, path: &Path) -> Result<()> {
    // The Shell only parses backslashes. Rebuilding would also hide a trailing
    // separator or dot, so check the original spelling first.
    let native: PathBuf = dunce::simplified(path).components().collect();
    ensure!(
        same_spelling(&native, dunce::simplified(path)),
        "Invalid item path"
    );
    let path = native.as_path();
    ensure!(
        matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_))),
        "Recycle Bin requires a local drive path"
    );
    let _handles = entry(dunce::simplified(root), path)?;
    // SAFETY: these Shell objects stay in this worker's COM apartment. Use
    // RecycleItem explicitly so an unavailable bin never triggers RemoveItem.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let source: ITransferSource = item.GetParent()?.BindToHandler(None, &BHID_Transfer)?;
        let bin: IShellItem =
            SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
        source.RecycleItem(&item, &bin, TSF_NORMAL.0 as u32)?;
    }
    Ok(())
}

pub fn trash(root: &Path, path: &Path) -> Result<()> {
    #[cfg(feature = "smoke")]
    if let Some(kept) = super::keep(path) {
        return kept;
    }
    // The workbench calls from a shared background pool, which may already
    // use a different apartment model. Give the Shell its own STA.
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                // SAFETY: initialization and teardown run on the same fresh thread.
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
                let result = recycle(root, path);
                unsafe { CoUninitialize() };
                result.context("Could not move this item to the Recycle Bin")
            })
            .join()
            .map_err(|_| anyhow::anyhow!("Recycle Bin worker failed"))?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_dos_devices_and_ambiguous_names() {
        for name in [
            "nul.txt",
            "con",
            "com1.exe",
            "LPT³",
            "PRN .log",
            "aux",
            "x.",
            "x ",
            "a?",
            "a*",
            ".SvN",
            "$Recycle.Bin",
        ] {
            assert!(validate_name(name).is_err(), "{name}");
        }
        for name in ["com10", "lpt", "console", "auxiliary.txt", "名.txt"] {
            assert!(validate_name(name).is_ok(), "{name}");
        }
    }

    #[test]
    fn guards_nested_parents_and_rejects_protected_recycle_targets() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = &crate::workspace::canonicalize(temp.path())?;
        let parent = create(root, root, "Parent", true)?;
        let nested = create(root, &parent, "Nested", true)?;
        let file = create(root, &nested, "file", false)?;
        let handles = entry(root, &file)?;
        assert!(fs::rename(&parent, root.join("moved")).is_err());
        drop(handles);
        fs::create_dir(root.join(".git"))?;
        for path in [root, &root.join(".git"), &root.join("missing")] {
            assert!(entry(root, path).is_err());
        }
        assert!(file.is_file());
        // Callers join fixed names such as ".vscode/tasks.json".
        assert!(entry(root, &root.join("Parent/Nested/file")).is_ok());
        assert!(open_config(root, &root.join("Parent/Nested/file")).is_ok());
        for path in [
            "Parent/Nested/",
            "Parent/Nested/.",
            "Parent//Nested",
            "Parent/../Parent",
        ] {
            assert!(entry(root, &root.join(path)).is_err(), "{path}");
        }
        Ok(())
    }

    #[test]
    fn moves_files_with_long_paths_without_replacing_others() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = &crate::workspace::canonicalize(temp.path())?;
        let outer = root.join("d".repeat(120));
        fs::create_dir(&outer)?;
        let dir = super::create(root, &outer, &"e".repeat(120), true)?;
        let file = super::create(root, &dir, "old.txt", false)?;
        assert_eq!(crate::workspace::canonicalize(&file)?, file);
        let name = "n".repeat(60);
        fs::write(&file, "first")?;
        let moved = super::rename(root, &file, &name)?;
        assert!(!file.exists());
        fs::write(&file, "second")?;
        assert!(super::rename(root, &file, &name).is_err());
        assert_eq!(fs::read_to_string(moved)?, "first");
        Ok(())
    }

    #[test]
    fn waits_a_moment_for_programs_that_read_a_folder() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = crate::workspace::canonicalize(temp.path())?;
        let folder = create(&root, &root, "new", true)?;
        let file = create(&root, &folder, "file", false)?;
        let reader = File::open(&file)?;
        assert!(fs::rename(&folder, root.join("old")).is_err());
        let done = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            drop(reader);
        });
        move_file(&root, &folder, &root.join("old"))?;
        done.join().unwrap();
        assert!(root.join("old/file").is_file());
        // It gives up on a program that keeps the file, and on a name that is
        // taken without waiting.
        let reader = File::open(root.join("old/file"))?;
        assert!(move_file(&root, &root.join("old"), &folder).is_err());
        drop(reader);
        create(&root, &root, "new", true)?;
        let start = Instant::now();
        assert!(move_file(&root, &root.join("old"), &folder).is_err());
        assert!(start.elapsed() < PATIENCE);
        Ok(())
    }

    #[test]
    fn refuses_to_traverse_directory_links() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = crate::workspace::canonicalize(temp.path())?;
        let outside = tempfile::tempdir()?;
        let link = root.join("alias");
        if let Err(error) = std::os::windows::fs::symlink_dir(outside.path(), &link) {
            if error.raw_os_error() == Some(1314) {
                // Windows requires Developer Mode or symlink privileges.
                return Ok(());
            }
            return Err(error.into());
        }
        fs::write(outside.path().join("file"), "keep")?;
        assert!(entry(&root, &link).is_err());
        assert!(create(&root, &link, "new", false).is_err());
        assert!(rename(&root, &link.join("file"), "moved").is_err());
        assert!(!outside.path().join("new").exists());
        assert_eq!(fs::read_to_string(outside.path().join("file"))?, "keep");
        Ok(())
    }

    #[test]
    #[ignore = "moves disposable items into the Windows Recycle Bin"]
    fn recycle_disposable_file_and_folder() -> Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{
            Foundation::HANDLE,
            Storage::FileSystem::{FILE_NAME_NORMALIZED, GetFinalPathNameByHandleW},
        };
        let temp = tempfile::tempdir()?;
        let root = &crate::workspace::canonicalize(temp.path())?;
        let file = create(root, root, "Code GPUI test #1 🦀.txt", false)?;
        fs::write(&file, "disposable")?;
        let opened = File::open(&file)?;
        trash(root, &file)?;
        assert!(!file.try_exists()?);
        // Check the exact test file's new location without enumerating the bin.
        let mut name = [0u16; 1024];
        // SAFETY: the handle remains open and name is a writable buffer.
        let n = unsafe {
            GetFinalPathNameByHandleW(
                HANDLE(opened.as_raw_handle()),
                &mut name,
                FILE_NAME_NORMALIZED,
            )
        } as usize;
        assert!(n > 0 && n < name.len());
        assert!(
            String::from_utf16(&name[..n])?
                .to_ascii_lowercase()
                .contains("\\$recycle.bin\\")
        );
        let folder = create(root, root, "Code GPUI test folder", true)?;
        create(root, &folder, "nested.txt", false)?;
        trash(root, &folder)?;
        assert!(!folder.try_exists()?);
        Ok(())
    }
}
