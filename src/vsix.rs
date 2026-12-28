//! Extract an explicitly selected VSIX for one extension-host session.
//! Keep the returned TempDir alive until the host and its webviews have closed.

use anyhow::{Context, Result, ensure};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};
use tempfile::TempDir;
use zip::ZipArchive;

pub const MAX_ARCHIVE: u64 = 512 * 1024 * 1024;
const MAX_CONTENTS: u64 = 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 65_536;

pub fn extract(path: &Path) -> Result<TempDir> {
    unpack(path, MAX_CONTENTS).with_context(|| format!("Cannot open VSIX {}", path.display()))
}

/// Unpacks an open package into a new folder next to others.
pub fn extract_in(file: File, prefix: &'static str, parent: &Path) -> Result<TempDir> {
    unpack_in(file, MAX_CONTENTS, |builder| {
        builder.prefix(prefix).tempdir_in(parent)
    })
}

fn unpack(path: &Path, remaining: u64) -> Result<TempDir> {
    unpack_in(File::open(path)?, remaining, |builder| {
        builder.prefix("code-gpui-").tempdir()
    })
}

fn unpack_in(
    file: File,
    mut remaining: u64,
    place: impl FnOnce(&mut tempfile::Builder) -> io::Result<TempDir>,
) -> Result<TempDir> {
    ensure!(
        file.metadata()?.len() <= MAX_ARCHIVE,
        "VSIX exceeds 512 MiB"
    );
    let mut archive = ZipArchive::new(file)?;
    ensure!(archive.len() <= MAX_ENTRIES, "Too many VSIX entries");
    ensure!(
        archive.index_for_name("extension/package.json").is_some(),
        "Missing extension/package.json"
    );

    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    builder.permissions(fs::Permissions::from_mode(0o700));
    let dir = place(&mut builder)?;
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        // The other root files describe the VSIX archive itself.
        let Some(name) = entry.name().strip_prefix("extension/") else {
            continue;
        };
        ensure!(!entry.is_symlink(), "VSIX contains symlink {name}");
        if name.is_empty() {
            continue;
        }
        // Validate after stripping the prefix, before joining to our root.
        // ZIP paths use forward slashes even when packaged on Windows.
        let relative = name.strip_suffix('/').unwrap_or(name);
        ensure!(
            !relative.contains(['\\', ':', '\0'])
                && relative
                    .split('/')
                    .all(|part| !matches!(part.trim_end(), "" | "." | "..")),
            "Invalid extension path {name:?}"
        );
        let target = dir.path().join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        let size = entry.size();
        ensure!(size <= remaining, "VSIX contents exceed extraction limit");
        remaining -= size;
        fs::create_dir_all(target.parent().context("Missing parent directory")?)?;
        let mut output = File::create_new(&target)?;
        #[cfg(unix)]
        let executable = entry.unix_mode().is_some_and(|mode| mode & 0o111 != 0);
        // Bound the actual stream too. Declared ZIP sizes are untrusted.
        let copied = io::copy(&mut entry.take(size + 1), &mut output)?;
        ensure!(copied == size, "Invalid VSIX entry size");
        #[cfg(unix)]
        if executable {
            output.set_permissions(fs::Permissions::from_mode(0o700))?;
        }
    }
    ensure!(
        dir.path().join("package.json").is_file(),
        "Missing package.json"
    );
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn archive(extra: &str, symlink: bool) -> NamedTempFile {
        let file = NamedTempFile::new().unwrap();
        let mut zip = ZipWriter::new(file.as_file());
        let options = SimpleFileOptions::default();
        zip.start_file("extension.vsixmanifest", options).unwrap();
        zip.write_all(b"metadata").unwrap();
        zip.start_file("extension/package.json", options).unwrap();
        zip.write_all(b"{}").unwrap();
        if symlink {
            zip.add_symlink(extra, "../outside", options).unwrap();
        } else {
            zip.start_file(extra, options.unix_permissions(0o755))
                .unwrap();
            zip.write_all(b"binary").unwrap();
        }
        zip.finish().unwrap();
        file
    }

    #[test]
    fn unpacks_only_extension_files_with_owner_execute_permission() {
        let file = archive("extension/bin/tool", false);
        let dir = extract(file.path()).unwrap();
        let tool = dir.path().join("bin/tool");
        assert_eq!(fs::read(&tool).unwrap(), b"binary");
        assert_eq!(fs::read(dir.path().join("package.json")).unwrap(), b"{}");
        assert!(!dir.path().join("extension.vsixmanifest").exists());
        #[cfg(unix)]
        assert_eq!(tool.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        assert!(unpack(file.path(), 7).is_err());
    }

    #[test]
    fn rejects_unsafe_paths_and_symlinks() {
        for name in [
            "extension/../outside",
            "extension/a/../../outside",
            "extension//absolute",
            "extension/C:/outside",
            "extension/..\\outside",
        ] {
            assert!(extract(archive(name, false).path()).is_err(), "{name}");
        }
        assert!(extract(archive("extension/link", true).path()).is_err());
    }
}
