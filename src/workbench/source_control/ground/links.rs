//! Links to folders, and copies that keep links as they are. Only for files on
//! this computer, see `files` for the others.
use std::{fs, io, path::Path};

/// Make a link that leads to a folder.
#[cfg(unix)]
pub(super) fn to_folder(folder: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(folder, at)
}

/// On Windows only some people may make symbolic links, and everybody may make
/// junctions. They need a whole path on this computer.
#[cfg(windows)]
pub(super) fn to_folder(folder: &Path, at: &Path) -> io::Result<()> {
    use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT},
        System::IO::DeviceIoControl,
    };
    const SET_REPARSE_POINT: u32 = 0x0009_00A4;
    const MOUNT_POINT: u32 = 0xA000_0003;
    let folder = std::path::absolute(folder)?;
    let whole: Vec<u16> = folder.as_os_str().encode_wide().collect();
    let long: Vec<u16> = r"\\?\".encode_utf16().collect();
    let name = whole.strip_prefix(&long[..]).unwrap_or(&whole);
    if name.get(1) != Some(&u16::from(b':')) {
        let text = "A link can only lead to a folder on a drive of this computer.";
        return Err(io::Error::new(io::ErrorKind::Unsupported, text));
    }
    let too_long = || io::Error::from(io::ErrorKind::InvalidFilename);
    let size = |units: usize| u16::try_from(units * 2).map_err(|_| too_long());
    let inner: Vec<u16> = r"\??\".encode_utf16().chain(name.iter().copied()).collect();
    // Two names, both with a zero at the end: the real one and one to show.
    let names = size(inner.len() + name.len() + 2)?;
    let head = [
        names.checked_add(8).ok_or_else(too_long)?,
        0,
        0,
        size(inner.len())?,
        size(inner.len() + 1)?,
        size(name.len())?,
    ];
    let words = head.into_iter().chain(inner).chain([0]);
    let words = words.chain(name.iter().copied()).chain([0]);
    let mut data = MOUNT_POINT.to_le_bytes().to_vec();
    data.extend(words.flat_map(u16::to_le_bytes));

    fs::create_dir(at)?;
    let link = || {
        let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
        let mut new = fs::OpenOptions::new();
        let new = new.write(true).custom_flags(flags.0).open(at)?;
        // SAFETY: The handle and the bytes live until the call is over.
        unsafe {
            DeviceIoControl(
                HANDLE(new.as_raw_handle()),
                SET_REPARSE_POINT,
                Some(data.as_ptr().cast()),
                data.len() as u32,
                None,
                0,
                Some(&mut 0),
                None,
            )
        }
        .map_err(io::Error::from)
    };
    let done = link();
    if done.is_err() {
        // It is still empty.
        let _ = fs::remove_dir(at);
    }
    done
}

/// The same link in another place. What it says stays as it is.
fn again(from: &Path, to: &Path) -> io::Result<()> {
    let target = fs::read_link(from)?;
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, to);
    #[cfg(windows)]
    {
        use std::os::windows::fs::{FileTypeExt, symlink_dir, symlink_file};
        let is_folder = fs::symlink_metadata(from)?.file_type().is_symlink_dir();
        match is_folder {
            true if target.is_absolute() => to_folder(&target, to),
            true => symlink_dir(target, to),
            false => symlink_file(target, to),
        }
    }
}

/// Copy a file, a link or a folder with all that is in it.
pub(super) fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.is_symlink() {
        return again(from, to);
    }
    if meta.is_file() {
        return fs::copy(from, to).map(drop);
    }
    if !meta.is_dir() {
        // Reading from it could take forever.
        return Err(io::ErrorKind::Unsupported.into());
    }
    if to.starts_with(from) {
        let text = "A folder can't be copied into itself.";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, text));
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        copy(&entry.path(), &to.join(entry.file_name()))?;
    }
    #[cfg(unix)]
    fs::set_permissions(to, meta.permissions())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_leads_to_its_folder_and_a_copy_keeps_it() {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::workspace::canonicalize(dir.path()).unwrap();
        let [real, link, copied] = ["the real one", "link", "copy"].map(|name| base.join(name));
        fs::create_dir_all(real.join("sub")).unwrap();
        fs::write(real.join("sub/a.txt"), "one").unwrap();
        to_folder(&real, &link).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(link.join("sub/a.txt")).unwrap(), "one");
        assert_eq!(crate::workspace::canonicalize(&link).unwrap(), real);
        // Something is there already.
        assert!(to_folder(&real, &link).is_err());

        to_folder(&real, &real.join("sub/around")).unwrap();
        copy(&real, &copied).unwrap();
        assert_eq!(fs::read_to_string(copied.join("sub/a.txt")).unwrap(), "one");
        let around = copied.join("sub/around");
        assert!(fs::symlink_metadata(&around).unwrap().is_symlink());
        assert_eq!(crate::workspace::canonicalize(&around).unwrap(), real);
        assert!(copy(&real, &real.join("sub/inside")).is_err());
        assert!(!real.join("sub/inside").exists());

        // Removing a link leaves the folder alone.
        fs::remove_dir_all(&copied).unwrap();
        assert!(real.join("sub/a.txt").exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_link_never_leads_to_a_folder_of_the_network() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("link");
        let error = to_folder(Path::new(r"\\server\share"), &at).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        assert!(!at.exists());
    }
}
