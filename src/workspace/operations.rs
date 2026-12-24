//! Explorer mutations use one leaf name relative to an open parent directory.
//! Never replace a destination or fall back to permanent deletion on its own.
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{create, rename, trash};
#[cfg(windows)]
pub(super) use windows::{create_file, move_between, move_file, remove_staged};
#[cfg(windows)]
pub(crate) use windows::{open_config, validate_open_name};

use anyhow::{Context, Result, ensure};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};
#[cfg(unix)]
use std::{
    ffi::{CStr, CString},
    fs::File,
    io,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    },
    path::Component,
};

fn protected(name: &OsStr) -> bool {
    name.eq_ignore_ascii_case(".git") || super::excluded(name)
}

pub fn validate_name(name: &str) -> Result<()> {
    ensure!(!name.trim().is_empty(), "Enter a file or folder name");
    ensure!(
        !matches!(name, "." | "..")
            && !name.contains(['/', '\\', ':'])
            && !name.chars().any(char::is_control),
        "Enter a single name without path separators or control characters"
    );
    ensure!(
        !protected(name.as_ref()),
        "This name is reserved by the Explorer"
    );
    #[cfg(windows)]
    windows::validate(name)?;
    Ok(())
}

#[cfg(unix)]
fn open_at(parent: &File, name: &CStr, flags: libc::c_int) -> io::Result<File> {
    // SAFETY: both the descriptor and NUL-terminated leaf are live for the call.
    // The mode (subject to umask) is consulted only for O_CREAT.
    let raw = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o666,
        )
    };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openat returned a new descriptor which we now uniquely own.
    Ok(unsafe { File::from_raw_fd(raw) })
}

// Pin every ancestor before descending. An intermediate symlink cannot send
// a create or rename outside the workspace, even if swapped in after listing.
#[cfg(unix)]
fn directory(root: &Path, parent: &Path) -> Result<File> {
    ensure!(root.is_absolute(), "Expected an absolute workspace path");
    let relative = parent.strip_prefix(root).context("Outside the workspace")?;
    ensure!(
        !root.canonicalize()?.iter().any(protected),
        "Cannot modify a protected workspace"
    );
    let mut dir = File::options()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(root)?;
    for component in relative.components() {
        let Component::Normal(name) = component else {
            anyhow::bail!("Cannot traverse parent directories");
        };
        ensure!(!protected(name), "Cannot modify a protected directory");
        let name = CString::new(name.as_bytes())?;
        dir = open_at(&dir, &name, libc::O_RDONLY | libc::O_DIRECTORY)
            .context("Cannot open folder. Symbolic links are not followed")?;
    }
    Ok(dir)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn entry(root: &Path, path: &Path) -> Result<(File, CString)> {
    ensure!(path != root, "Cannot modify the workspace root");
    let parent = path.parent().context("Expected a workspace item")?;
    let name = path.file_name().context("Expected a file or folder name")?;
    ensure!(
        parent.join(name).as_os_str() == path.as_os_str(),
        "Invalid item path"
    );
    ensure!(!protected(name), "Cannot modify a protected item");
    Ok((directory(root, parent)?, CString::new(name.as_bytes())?))
}

// Apply the same no-follow traversal as Explorer. A FIFO at the last
// component must not hang the background reader.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn open_config(root: &Path, path: &Path) -> Result<File> {
    let (parent, name) = entry(root, path)?;
    let file = open_at(&parent, &name, libc::O_RDONLY | libc::O_NONBLOCK)?;
    ensure!(file.metadata()?.is_file(), "Expected a regular config file");
    Ok(file)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub(crate) fn open_config(_: &Path, _: &Path) -> Result<std::fs::File> {
    anyhow::bail!("Workspace configuration is unavailable on this platform")
}

#[cfg(unix)]
pub fn create(root: &Path, parent: &Path, name: &str, folder: bool) -> Result<PathBuf> {
    create_with_mode(root, parent, name, folder, 0o777)
}

// Temporary and copied folders are private from the instant they appear.
// Unpublished bytes must never inherit a more permissive destination mode.
pub(super) fn private_folder(root: &Path, parent: &Path, name: &str) -> Result<PathBuf> {
    #[cfg(unix)]
    return create_with_mode(root, parent, name, true, 0o700);
    #[cfg(windows)]
    return create(root, parent, name, true);
}

#[cfg(unix)]
fn create_with_mode(
    root: &Path,
    parent: &Path,
    name: &str,
    folder: bool,
    mode: libc::mode_t,
) -> Result<PathBuf> {
    validate_name(name)?;
    let dir = directory(root, parent)?;
    let leaf = CString::new(name)?;
    if folder {
        // SAFETY: the directory and leaf are valid for the call. mkdirat
        // fails if anything (including a dangling link) occupies the name.
        if unsafe { libc::mkdirat(dir.as_raw_fd(), leaf.as_ptr(), mode) } < 0 {
            return Err(io::Error::last_os_error().into());
        }
    } else {
        open_at(&dir, &leaf, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL)?;
    }
    Ok(parent.join(name))
}

#[cfg(not(any(unix, windows)))]
pub fn create(_: &Path, _: &Path, _: &str, _: bool) -> Result<PathBuf> {
    anyhow::bail!("Explorer creation is unavailable on this platform")
}

#[cfg(unix)]
pub(super) fn create_file(root: &Path, path: &Path) -> Result<File> {
    let (parent, name) = entry(root, path)?;
    Ok(open_at(
        &parent,
        &name,
        libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
    )?)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn rename(root: &Path, path: &Path, name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    let destination = path.with_file_name(name);
    move_file(root, path, &destination)?;
    Ok(destination)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn remove_staged(root: &Path, path: &Path, folder: bool) -> Result<()> {
    let (parent, leaf) = entry(root, path)?;
    let flags = if folder { libc::AT_REMOVEDIR } else { 0 };
    // SAFETY: the pinned directory and NUL-terminated name outlive the call.
    if unsafe { libc::unlinkat(parent.as_raw_fd(), leaf.as_ptr(), flags) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn move_file(root: &Path, path: &Path, destination: &Path) -> Result<()> {
    move_between(root, path, root, destination)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn move_between(
    root: &Path,
    path: &Path,
    target_root: &Path,
    destination: &Path,
) -> Result<()> {
    let (parent, source) = entry(root, path)?;
    let (target, dest) = entry(target_root, destination)?;
    let (from, to) = (parent.as_raw_fd(), target.as_raw_fd());
    // SAFETY: both parent descriptors and leaf names live through the call.
    // The kernel checks for collisions atomically.
    #[cfg(target_os = "macos")]
    let result =
        unsafe { libc::renameatx_np(from, source.as_ptr(), to, dest.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::renameat2(
            from,
            source.as_ptr(),
            to,
            dest.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    // Drives of other computers and other systems can't do both in one step.
    if !matches!(
        error.raw_os_error(),
        Some(libc::EINVAL | libc::ENOSYS | libc::ENOTSUP)
    ) {
        return Err(error.into());
    }
    let mut found = std::mem::MaybeUninit::uninit();
    let flags = libc::AT_SYMLINK_NOFOLLOW;
    // SAFETY: as above, and the result of a found file is not read.
    let is_free = unsafe { libc::fstatat(to, dest.as_ptr(), found.as_mut_ptr(), flags) } != 0
        && io::Error::last_os_error().kind() == io::ErrorKind::NotFound;
    ensure!(is_free, io::Error::from_raw_os_error(libc::EEXIST));
    // SAFETY: as above.
    if unsafe { libc::renameat(from, source.as_ptr(), to, dest.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn rename(_: &Path, _: &Path, _: &str) -> Result<PathBuf> {
    anyhow::bail!("Exclusive rename is unavailable on this platform")
}

/// Workflows throw files into this folder.
#[cfg(feature = "smoke")]
pub static KEEP: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

#[cfg(all(feature = "smoke", any(target_os = "macos", windows)))]
fn keep(path: &Path) -> Option<Result<()>> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let folder = KEEP.get()?;
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name()?.to_string_lossy();
    let to = folder.join(format!("{count}-{name}"));
    let moved = std::fs::create_dir_all(folder).and_then(|()| std::fs::rename(path, to));
    Some(moved.context("Could not keep this item"))
}

#[cfg(target_os = "macos")]
fn trash_target(root: &Path, path: &Path) -> Result<objc2::rc::Retained<objc2_foundation::NSURL>> {
    use objc2_foundation::NSURL;
    use std::os::unix::fs::MetadataExt;

    let (dir, leaf) = entry(root, path)?;
    let item = open_at(&dir, &leaf, libc::O_EVTONLY | libc::O_NONBLOCK)
        .context("Cannot open this item for Trash. Symbolic links are not followed")?;
    let expected = item.metadata()?;
    ensure!(
        expected.is_file() || expected.is_dir(),
        "Expected a regular file or folder"
    );
    // Foundation takes URLs, not descriptors. Bind the URL to the object and
    // verify it still identifies the item opened without following links.
    let url = NSURL::from_path(path, expected.is_dir(), None)
        .and_then(|url| url.fileReferenceURL())
        .context("This volume does not support a file reference for Trash")?;
    let resolved = url
        .filePathURL()
        .and_then(|url| url.to_file_path())
        .context("The item is no longer available")?;
    let actual = resolved.symlink_metadata()?;
    ensure!(
        (actual.dev(), actual.ino()) == (expected.dev(), expected.ino())
            // Foundation may decompose accented characters in a file URL.
            && resolved.canonicalize()? == path.canonicalize()?,
        "The item changed. Refresh the Explorer and try again"
    );
    Ok(url)
}

#[cfg(target_os = "macos")]
pub fn trash(root: &Path, path: &Path) -> Result<()> {
    #[cfg(feature = "smoke")]
    if let Some(kept) = keep(path) {
        return kept;
    }
    objc2::rc::autoreleasepool(|_| {
        let url = trash_target(root, path)?;
        objc2_foundation::NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .map_err(|error| anyhow::anyhow!("Could not move item to Trash. {error}"))
    })
}

/// Each desktop has its own Trash. This program of GNOME's library knows it.
#[cfg(target_os = "linux")]
pub fn trash(root: &Path, path: &Path) -> Result<()> {
    entry(root, path)?;
    let done = std::process::Command::new("gio")
        .args(["trash", "--"])
        .arg(path)
        .stdin(std::process::Stdio::null())
        .output()
        .context("Move to Trash needs the program gio, which is part of GLib")?;
    let why = String::from_utf8_lossy(&done.stderr);
    ensure!(
        done.status.success(),
        "Could not move item to Trash. {}",
        why.trim()
    );
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn trash(_: &Path, _: &Path) -> Result<()> {
    anyhow::bail!("Move to Trash is unavailable on this platform")
}

/// Create the folders above a path that do not exist yet, and add them to a list.
pub(super) fn make_parents(root: &Path, path: &Path, made: &mut Vec<PathBuf>) -> Result<()> {
    let parent = path.parent().context("Missing parent folder")?;
    let mut folder = root.to_owned();
    for part in parent.strip_prefix(root).context("Outside the workspace")? {
        let next = folder.join(part);
        if matches!(next.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
            let name = part.to_str().context("Invalid folder name")?;
            create(root, &folder, name, true)?;
            made.push(next.clone());
        }
        folder = next;
    }
    Ok(())
}

pub(super) fn remove_made(root: &Path, made: &[PathBuf]) {
    for folder in made.iter().rev() {
        let _ = remove_staged(root, folder, true);
    }
}

/// Create the folders above a path that do not exist yet. They go away again
/// if the rest fails.
fn with_parents<T>(root: &Path, path: &Path, run: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let parent = path.parent().context("Missing parent folder")?;
    let mut made = Vec::new();
    let result = make_parents(root, path, &mut made).and_then(|()| run(parent));
    if result.is_err() {
        remove_made(root, &made);
    }
    result
}

fn leaf(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .context("Invalid file name")
}

pub fn create_path(root: &Path, path: &Path, folder: bool) -> Result<PathBuf> {
    with_parents(root, path, |parent| {
        create(root, parent, leaf(path)?, folder)
    })
}

/// Whether both names stand for one file, and differ only in upper and lower
/// case. That depends on the file system.
pub fn only_case(path: &Path, to: &Path) -> bool {
    let folded = |path: &Path| Some(path.file_name()?.to_str()?.to_lowercase());
    path != to
        && path.parent() == to.parent()
        && folded(path) == folded(to)
        && super::canonicalize(to).is_ok_and(|real| real == path)
}

/// The new name can also lead into another folder.
pub fn rename_path(root: &Path, path: &Path, to: &Path) -> Result<PathBuf> {
    // The new name is taken by the file itself, so go there on a detour.
    if cfg!(unix) && only_case(path, to) {
        validate_name(leaf(to)?)?;
        let aside = super::resource::sibling(path)?;
        move_file(root, path, &aside)?;
        if let Err(error) = move_file(root, &aside, to) {
            move_file(root, &aside, path)?;
            return Err(error);
        }
        return Ok(to.to_owned());
    }
    if to.parent() == path.parent() {
        return rename(root, path, leaf(to)?);
    }
    with_parents(root, to, |_| {
        validate_name(leaf(to)?)?;
        move_file(root, path, to)?;
        Ok(to.to_owned())
    })
}

/// Delete for good. Move the item aside first. If another program still uses
/// something in a folder, that fails before anything is lost.
pub fn delete(root: &Path, path: &Path) -> Result<()> {
    let aside = super::resource::sibling(path)?;
    move_file(root, path, &aside)?;
    let result = match aside.symlink_metadata() {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&aside),
        Ok(_) => std::fs::remove_file(&aside),
        Err(error) => Err(error),
    };
    if let Err(error) = result {
        let left = match move_file(root, &aside, path) {
            Ok(()) => path,
            Err(_) => &aside,
        };
        anyhow::bail!(
            "Could not delete everything. Check {}. {error}",
            left.display()
        );
    }
    Ok(())
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux", windows)))]
mod tests {
    use super::*;
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    #[test]
    fn missing_folders_are_created_on_the_way_and_removed_after_a_failure() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = super::super::canonicalize(dir.path())?;
        let file = create_path(&root, &root.join("a/b/c.txt"), false)?;
        assert!(file.is_file());
        create_path(&root, &root.join("a/d/e"), true)?;
        assert!(root.join("a/d/e").is_dir());
        assert!(create_path(&root, &root.join("a/b/c.txt"), false).is_err());
        assert!(create_path(&root, &root.join("a/b/c.txt/x"), false).is_err());
        let moved = rename_path(&root, &file, &root.join("x/y/c.txt"))?;
        assert!(moved.is_file() && !file.exists());
        // A folder cannot move into itself.
        assert!(rename_path(&root, &root.join("a"), &root.join("a/z/a")).is_err());
        assert!(!root.join("a/z").exists() && root.join("a/d/e").is_dir());
        assert!(rename_path(&root, &moved, &root.join("q/.git")).is_err());
        assert!(!root.join("q").exists());
        assert!(create_path(&root, &root.join("../out/file"), false).is_err());
        Ok(())
    }

    #[test]
    fn a_name_can_change_only_its_case() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = super::super::canonicalize(dir.path())?;
        let (lower, upper) = (root.join("name.txt"), root.join("NAME.txt"));
        fs::write(&lower, "x")?;
        if !upper.exists() {
            // Case makes a different file here.
            assert!(!only_case(&lower, &upper));
            return Ok(());
        }
        assert!(only_case(&lower, &upper));
        assert!(!only_case(&lower, &lower));
        rename_path(&root, &lower, &upper)?;
        let names: Vec<_> = root.read_dir()?.map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["NAME.txt"]);
        fs::write(root.join("other"), "x")?;
        assert!(rename_path(&root, &upper, &root.join("OTHER")).is_err());
        Ok(())
    }

    #[test]
    fn deleting_for_good_stays_inside_the_workspace() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let base = super::super::canonicalize(dir.path())?;
        let root = base.join("root");
        fs::create_dir_all(root.join("folder/deep"))?;
        fs::write(root.join("folder/deep/file"), "x")?;
        fs::write(root.join("file"), "x")?;
        fs::write(base.join("outside"), "x")?;
        delete(&root, &root.join("folder"))?;
        delete(&root, &root.join("file"))?;
        assert_eq!(root.read_dir()?.count(), 0);
        for path in [&root, &base.join("outside"), &root.join("missing")] {
            assert!(delete(&root, path).is_err());
        }
        assert!(base.join("outside").exists());
        // A file in use keeps its whole folder on Windows.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            fs::create_dir(root.join("busy"))?;
            fs::write(root.join("busy/a"), "x")?;
            fs::write(root.join("busy/b"), "x")?;
            let open = fs::File::options()
                .read(true)
                .share_mode(1)
                .open(root.join("busy/b"))?;
            assert!(delete(&root, &root.join("busy")).is_err());
            assert_eq!(root.join("busy").read_dir()?.count(), 2);
            drop(open);
        }
        Ok(())
    }

    #[test]
    fn names_must_be_visible_single_leaf_names() {
        for name in [
            "",
            "   ",
            ".",
            "..",
            "/tmp",
            "x/",
            "../x",
            "x/y",
            "x\\y",
            "x:y",
            "x\n",
            "x\0y",
            ".git",
            ".GiT",
            ".svn",
            ".hg",
            ".DS_Store",
        ] {
            assert!(validate_name(name).is_err(), "{name:?}");
        }
        for name in [
            ".gitignore",
            ".github",
            "a..b",
            "README",
            "Hello 日本語 🦀.txt",
        ] {
            assert!(validate_name(name).is_ok(), "{name}");
        }
    }

    #[test]
    fn create_and_rename_preserve_contents_and_reject_collisions() -> Result<()> {
        let project = tempfile::tempdir()?;
        let root = &crate::workspace::canonicalize(project.path())?;
        let dir = create(root, root, "src", true)?;
        let file = create(root, &dir, "file.txt", false)?;
        fs::write(&file, "keep")?;
        for folder in [false, true] {
            assert!(create(root, root, "src", folder).is_err());
            assert!(create(root, &dir, "file.txt", folder).is_err());
        }
        let other = create(root, &dir, "other.txt", false)?;
        assert!(rename(root, &other, "file.txt").is_err());
        assert!(other.is_file());
        let renamed = rename(root, &file, "日本語.txt")?;
        assert!(!file.exists());
        assert_eq!(fs::read_to_string(renamed)?, "keep");
        create(root, root, "taken", true)?;
        assert!(rename(root, &dir, "taken").is_err());
        let moved = rename(root, &dir, "source")?;
        assert_eq!(fs::read_to_string(moved.join("日本語.txt"))?, "keep");
        Ok(())
    }

    #[test]
    fn root_parent_escapes_and_git_metadata_are_off_limits() -> Result<()> {
        let project = tempfile::tempdir()?;
        let root = project.path().join("project");
        let git = root.join("nested/.git");
        fs::create_dir_all(&git)?;
        let file = create(&root, &root, "file", false)?;
        fs::write(git.join("index"), "index")?;
        for parent in [
            project.path().to_owned(),
            root.join(".."),
            root.join("nested/.."),
            git.clone(),
        ] {
            assert!(create(&root, &parent, "new", false).is_err());
        }
        for source in [&root, &git, &git.join("index"), &root.join("nested/.")] {
            assert!(rename(&root, source, "moved").is_err());
        }
        for name in ["../outside", "nested/item", ".GIT"] {
            assert!(rename(&root, &file, name).is_err());
        }
        assert!(file.is_file());
        assert_eq!(fs::read_to_string(git.join("index"))?, "index");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_neither_redirect_operations_nor_allow_overwrite() -> Result<()> {
        let project = tempfile::tempdir()?;
        let root = project.path().join("workspace");
        let outside = project.path().join("outside");
        fs::create_dir(&root)?;
        fs::create_dir(&outside)?;
        fs::write(outside.join("keep"), "data")?;
        symlink(&outside, root.join("alias"))?;
        symlink(outside.join("missing"), root.join("dangling"))?;
        let file = create(&root, &root, "item", false)?;
        assert!(create(&root, &root.join("alias"), "new", true).is_err());
        assert!(rename(&root, &root.join("alias/keep"), "moved").is_err());
        for folder in [false, true] {
            assert!(create(&root, &root, "dangling", folder).is_err());
        }
        assert!(rename(&root, &file, "dangling").is_err());
        assert!(root.join("dangling").is_symlink());
        assert!(file.is_file());
        let link = rename(&root, &root.join("alias"), "renamed")?;
        assert_eq!(fs::read_link(link)?, outside);
        assert_eq!(fs::read_to_string(outside.join("keep"))?, "data");
        assert!(!outside.join("new").exists());
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn trash_preflight_checks_file_references_without_sending_anything_to_trash() -> Result<()> {
        let project = tempfile::tempdir()?;
        let root = project.path();
        let folder = create(root, root, "Folder & spaces", true)?;
        let file = create(root, &folder, "café #1 🦀.txt", false)?;
        let alias = root.join("alias");
        symlink(&file, &alias)?;
        fs::create_dir(root.join(".git"))?;
        objc2::rc::autoreleasepool(|_| -> Result<()> {
            for path in [&file, &folder] {
                let url = trash_target(root, path)?;
                assert!(url.isFileReferenceURL());
                assert_eq!(
                    url.filePathURL()
                        .unwrap()
                        .to_file_path()
                        .unwrap()
                        .canonicalize()?,
                    path.canonicalize()?
                );
            }
            for path in [root, &root.join(".git"), &root.join("missing"), &alias] {
                assert!(trash_target(root, path).is_err(), "{}", path.display());
            }
            Ok(())
        })?;
        assert!(file.is_file());
        assert!(alias.is_symlink());
        Ok(())
    }
}
