//! Inspect local packages without extracting or activating them.
use crate::registry::{
    Listing,
    details::{Details, ICON_LIMIT, related_ids, small_png},
};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
use zip::{ZipArchive, read::HasZipMetadata};

pub(crate) const MANIFEST_LIMIT: u64 = 4 * 1024 * 1024;
pub(super) const MARKDOWN_LIMIT: u64 = 512 * 1024;
pub(crate) const README_IMAGE_SOURCES: usize = 32;
const README_IMAGE_BYTES: u64 = 4 * ICON_LIMIT;
const README_IMAGE_PIXELS: u32 = 4 * 1024 * 1024;
// Windows FILE_ATTRIBUTE_REPARSE_POINT also appears in ZIP DOS attributes.
const REPARSE_POINT: u32 = 0x400;

// Also bound the actual stream, since a ZIP's declared size is untrusted.
fn bytes(reader: impl Read, size: u64, limit: u64) -> Result<Vec<u8>> {
    ensure!(size <= limit, "File exceeds {} KiB", limit / 1024);
    let mut data = Vec::new();
    reader.take(size + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 == size, "Unexpected file size");
    Ok(data)
}

pub(super) fn local(root: &Path, name: &str, limit: u64) -> Result<String> {
    let file = open_asset(root, name)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file(),
        "Expected a regular file inside the extension"
    );
    String::from_utf8(bytes(file, meta.len(), limit)?).context("Invalid UTF-8")
}

fn archive_entry<'a>(
    zip: &'a mut ZipArchive<File>,
    key: &str,
    limit: u64,
) -> Result<zip::read::ZipFile<'a, File>> {
    // ZIPs can omit directories. Explicit ancestors must be real folders,
    // even when a conflicting descendant is also in the archive.
    for (slash, _) in key.match_indices('/') {
        ensure!(
            zip.index_for_name(&key[..slash]).is_none(),
            "Invalid VSIX parent"
        );
        if let Some(i) = zip.index_for_name(&key[..=slash]) {
            let dir = zip.by_index_raw(i)?;
            ensure!(
                dir.is_dir()
                    && !dir.is_symlink()
                    && dir.get_metadata().external_attributes & REPARSE_POINT == 0,
                "Linked VSIX parent"
            );
        }
    }
    let entry = zip.by_name(key)?;
    ensure!(
        entry.is_file()
            && entry.get_metadata().external_attributes & REPARSE_POINT == 0
            && matches!(
                entry.unix_mode().unwrap_or_default() & 0o170000,
                0 | 0o100000
            )
            && entry.compressed_size() <= 2 * limit,
        "Invalid VSIX file"
    );
    Ok(entry)
}

pub(super) fn archived(zip: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<String> {
    let entry = archive_entry(zip, name, limit)?;
    let size = entry.size();
    String::from_utf8(bytes(entry, size, limit)?).context("Invalid UTF-8")
}

pub(super) fn manifest(path: &Path) -> Result<super::Manifest> {
    let mut zip = package_archive(path)?.context("Expected an installed VSIX")?;
    let raw = archived(&mut zip, "extension/package.json", MANIFEST_LIMIT)?;
    Ok(serde_json::from_str(raw.trim_start_matches('\u{feff}'))?)
}

/// What a package says about itself for a registry. Few files that somebody
/// made by hand have it, and an unpacked extension never does.
pub(super) fn label(package: &Path) -> Result<Option<String>> {
    const LABEL: &str = "extension.vsixmanifest";
    match package_archive(package)? {
        Some(mut zip) if zip.index_for_name(LABEL).is_some() => {
            archived(&mut zip, LABEL, MANIFEST_LIMIT).map(Some)
        }
        _ => Ok(None),
    }
}

/// One text file of a package, which can be unpacked.
pub(crate) fn text(package: &Path, name: &str, limit: u64) -> Result<String> {
    match package_archive(package)? {
        Some(mut zip) => archived(&mut zip, &format!("extension/{name}"), limit),
        None => local(package, name, limit),
    }
}

fn icon_path(value: &str) -> Option<&str> {
    // A manifest path is a literal package-relative name, never a URL.
    let name = value.strip_prefix("./").unwrap_or(value);
    (name.len() <= 1024
        && !name.contains(['\\', ':', '?', '#'])
        && !name.chars().any(char::is_control)
        && name
            .split('/')
            .all(|part| !matches!(part.trim_end(), "" | "." | ".."))
        && Path::new(name).extension()?.eq_ignore_ascii_case("png"))
    .then_some(name)
}

#[cfg(unix)]
fn open_asset(root: &Path, relative: &str) -> Result<File> {
    use std::{
        ffi::CString,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::fs::OpenOptionsExt,
        },
    };
    // Pin each directory so a concurrent replacement cannot redirect a later
    // component. Do not block if the last component turns out to be a FIFO.
    let mut file = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(root)?;
    let mut parts = relative.split('/').peekable();
    while let Some(part) = parts.next() {
        let part = CString::new(part)?;
        let mut flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK;
        if parts.peek().is_some() {
            flags |= libc::O_DIRECTORY;
        }
        // SAFETY: the parent descriptor and NUL-terminated component are live.
        let fd = unsafe { libc::openat(file.as_raw_fd(), part.as_ptr(), flags) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: the successful openat returned a new, uniquely owned descriptor.
        file = unsafe { File::from_raw_fd(fd) };
    }
    Ok(file)
}

#[cfg(not(unix))]
fn open_asset(root: &Path, relative: &str) -> Result<File> {
    // The Windows reader pins ancestors and rejects reparse points, including
    // junctions that would not be detected by an is_symlink check.
    let root = std::path::absolute(root)?;
    for part in relative.split('/') {
        crate::workspace::operations::validate_name(part)?;
    }
    crate::workspace::operations::open_config(&root, &root.join(relative))
}

fn png(reader: impl Read, size: u64, remaining: &mut u64) -> Result<Vec<u8>> {
    // Charge before decoding so malformed entries also consume the budget.
    ensure!(size <= ICON_LIMIT && size <= *remaining, "Oversized PNG");
    *remaining -= size;
    let data = bytes(reader, size, ICON_LIMIT)?;
    ensure!(small_png(&data), "Invalid or oversized PNG");
    Ok(data)
}

fn icon(
    root: &Path,
    zip: Option<&mut ZipArchive<File>>,
    value: &str,
    remaining: &mut u64,
) -> Result<Vec<u8>> {
    let relative = icon_path(value).context("Invalid icon path")?;
    if let Some(zip) = zip {
        let key = format!("extension/{relative}");
        let entry = archive_entry(zip, &key, ICON_LIMIT)?;
        let size = entry.size();
        png(entry, size, remaining)
    } else {
        let file = open_asset(root, relative)?;
        let meta = file.metadata()?;
        ensure!(meta.is_file(), "Expected a regular icon file");
        png(file, meta.len(), remaining)
    }
}

// An unpacked package needs no archive. Reject linked roots before inspecting
// either form, and open the archive itself without following a replacement.
fn package_archive(path: &Path) -> Result<Option<ZipArchive<File>>> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & REPARSE_POINT == 0,
            "Linked extension"
        );
    }
    if meta.is_dir() {
        return Ok(None);
    }
    ensure!(meta.is_file(), "Expected a regular VSIX");
    let path = std::path::absolute(path)?;
    let parent = path.parent().context("Missing VSIX parent")?;
    let file = crate::workspace::operations::open_config(parent, &path)?;
    ensure!(
        file.metadata()?.len() <= crate::vsix::MAX_ARCHIVE,
        "Invalid VSIX"
    );
    Ok(Some(ZipArchive::new(file)?))
}

/// Read only literal package paths. Keep the original Markdown spelling as
/// the lookup key, including a leading "./" and the extension's case.
pub(crate) fn readme_images(
    root_or_vsix: &Path,
    sources: impl IntoIterator<Item = String>,
) -> HashMap<String, Vec<u8>> {
    let mut images = HashMap::new();
    let mut sources = sources
        .into_iter()
        .take(README_IMAGE_SOURCES)
        .filter(|source| icon_path(source).is_some())
        .peekable();
    if sources.peek().is_none() {
        return images;
    }
    let Ok(mut zip) = package_archive(root_or_vsix) else {
        return images;
    };
    let mut remaining = README_IMAGE_BYTES;
    let mut pixels = README_IMAGE_PIXELS;
    for source in sources {
        if let std::collections::hash_map::Entry::Vacant(slot) = images.entry(source)
            && let Ok(bytes) = icon(root_or_vsix, zip.as_mut(), slot.key(), &mut remaining)
        {
            // small_png has validated the IHDR and bounded both dimensions
            // to 1024. A highly compressible file still costs a full bitmap.
            let dims = bytes[16..24].as_chunks::<4>().0;
            let area = u32::from_be_bytes(dims[0]) * u32::from_be_bytes(dims[1]);
            if area <= pixels {
                pixels -= area;
                slot.insert(bytes);
            }
        }
        if remaining == 0 || pixels == 0 {
            break;
        }
    }
    images
}

// Only root-level files matching these literal names are eligible. Prefer
// Markdown when a package supplies multiple variants of the same document.
pub(super) fn package_markdown(
    path: &Path,
    zip: Option<ZipArchive<File>>,
    names: &[&str],
) -> Result<Option<String>> {
    let rank = |name: &str| names.iter().position(|n| n.eq_ignore_ascii_case(name));
    let mut text = if let Some(mut zip) = zip {
        let Some((_, name)) = zip
            .file_names()
            .filter_map(|key| Some((rank(key.strip_prefix("extension/")?)?, key)))
            .min()
            .map(|(priority, key)| (priority, key.to_owned()))
        else {
            return Ok(None);
        };
        archived(&mut zip, &name, MARKDOWN_LIMIT)?
    } else {
        let mut best = None;
        for entry in fs::read_dir(path)? {
            let Ok(name) = entry?.file_name().into_string() else {
                continue;
            };
            if let Some(priority) = rank(&name) {
                let candidate = (priority, name);
                if best.as_ref().is_none_or(|current| &candidate < current) {
                    best = Some(candidate);
                }
            }
        }
        let Some((_, name)) = best else {
            return Ok(None);
        };
        local(path, &name, MARKDOWN_LIMIT)?
    };
    ensure!(!text.contains('\0'), "Binary extension document");
    if text.starts_with('\u{feff}') {
        text.remove(0);
    }
    Ok((!text.trim().is_empty()).then_some(text))
}

pub(super) struct Package {
    pub(super) manifest: Value,
    pub(super) zip: Option<ZipArchive<File>>,
}

pub(super) fn selected_package(id: &str, path: &Path) -> Result<Option<Package>> {
    let mut zip = package_archive(path)?;
    let raw = if let Some(zip) = zip.as_mut() {
        archived(zip, "extension/package.json", MANIFEST_LIMIT)?
    } else {
        local(path, "package.json", MANIFEST_LIMIT)?
    };
    let manifest: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    let publisher = manifest["publisher"]
        .as_str()
        .unwrap_or("undefined_publisher");
    let name = manifest["name"]
        .as_str()
        .context("Missing extension name")?;
    if !format!("{publisher}.{name}").eq_ignore_ascii_case(id) {
        return Ok(None);
    }
    Ok(Some(Package { manifest, zip }))
}

fn inspect(id: &str, path: &Path) -> Result<Option<(Listing, Details)>> {
    let Some(Package { manifest, mut zip }) = selected_package(id, path)? else {
        return Ok(None);
    };
    let field = |key: &str| manifest[key].as_str().filter(|s| !s.trim().is_empty());
    let version = field("version").context("Missing extension version")?;
    let listing = Listing {
        id: id.to_owned(),
        display_name: field("displayName")
            .or_else(|| field("name"))
            .context("Missing extension name")?
            .to_owned(),
        description: field("description").unwrap_or_default().to_owned(),
        version: version.to_owned(),
        downloads: 0,
        ..Default::default()
    };
    let mut icon_budget = ICON_LIMIT;
    let icon = field("icon").and_then(|name| icon(path, zip.as_mut(), name, &mut icon_budget).ok());
    let (readme, readme_error) = match package_markdown(path, zip, &["README.md"]) {
        Ok(value) => (value, None),
        Err(e) => (None, Some(format!("Cannot read local README. {e}"))),
    };
    let repository = field("repository")
        .or_else(|| manifest["repository"]["url"].as_str())
        .and_then(crate::registry::details::https_link);
    let details = Details {
        readme,
        readme_error,
        previews: false,
        license: field("license")
            .or_else(|| manifest["license"]["type"].as_str())
            .map(str::to_owned),
        repository,
        dependencies: related_ids(&manifest["extensionDependencies"]),
        members: related_ids(&manifest["extensionPack"]),
        categories: manifest["categories"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        engines: manifest["engines"]["vscode"].as_str().map(str::to_owned),
        pre_release: version.split('+').next().is_some_and(|v| v.contains('-'))
            || manifest["__metadata"]["isPreReleaseVersion"] == true,
        updated: None,
        rating: None,
        icon,
    };
    Ok(Some((listing, details)))
}

pub(crate) fn fetch_with_path(id: &str, paths: &[PathBuf]) -> Result<(Listing, Details, PathBuf)> {
    // A stale or corrupt sibling must not prevent opening another extension.
    paths
        .iter()
        .find_map(|path| {
            let (listing, details) = inspect(id, path).ok()??;
            Some((listing, details, path.clone()))
        })
        .with_context(|| format!("Cannot find a readable local package for {id}"))
}

/// Only the picture of the first package that has this ID.
pub(crate) fn picture(id: &str, paths: &[PathBuf]) -> Option<Vec<u8>> {
    let package = |path: &PathBuf| Some((path.clone(), selected_package(id, path).ok()??));
    let (path, Package { manifest, mut zip }) = paths.iter().find_map(package)?;
    let mut budget = ICON_LIMIT;
    icon(&path, zip.as_mut(), manifest["icon"].as_str()?, &mut budget).ok()
}

#[cfg(test)]
pub fn fetch(id: &str, paths: &[PathBuf]) -> Result<(Listing, Details)> {
    fetch_with_path(id, paths).map(|(listing, details, _)| (listing, details))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::details::TEST_PNG;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    const MANIFEST: &[u8] =
        br#"{"publisher":"test","name":"demo","version":"1.2.3","icon":"./assets/icon.PNG"}"#;

    fn preview_icon(path: &Path) -> Result<Option<Vec<u8>>> {
        let (listing, details) = fetch("test.demo", &[path.into()])?;
        assert_eq!(listing.version, "1.2.3");
        assert_eq!(details.readme.as_deref(), Some("Overview"));
        assert_eq!(picture("test.demo", &[path.into()]), details.icon);
        assert_eq!(picture("test.other", &[path.into()]), None);
        Ok(details.icon)
    }

    #[test]
    fn previews_package_relationships_without_loading_members() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(
            dir.path().join("package.json"),
            serde_json::to_vec(&serde_json::json!({
                "publisher":"test", "name":"pack", "version":"1.0.0",
                "extensionPack":["test.Member","test.member","test.bad.id",42],
                "extensionDependencies":["test.required","https://example.org"]
            }))?,
        )?;
        let (_, info) = fetch("test.pack", &[dir.path().into()])?;
        assert_eq!(info.dependencies, ["test.required"]);
        assert_eq!(info.members, ["test.Member"]);
        Ok(())
    }

    #[test]
    fn accepts_only_literal_relative_png_names() {
        assert_eq!(icon_path("icon.png"), Some("icon.png"));
        assert_eq!(icon_path("./media/a b.PNG"), Some("media/a b.PNG"));
        for invalid in [
            "",
            "../other.png",
            "/absolute.png",
            "a/../other.png",
            r"a\icon.png",
            "a//icon.png",
            "a/./icon.png",
            "x\0.png",
            "C:/icon.png",
            "file:///icon.png",
            "https://example.org/icon.png",
            "logo.svg",
            "image.png?other.png",
        ] {
            assert!(icon_path(invalid).is_none(), "{invalid:?}");
        }
    }

    #[test]
    fn readme_images_keep_literal_sources_and_skip_unsafe_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("extension");
        let assets = root.join("media");
        fs::create_dir_all(&assets)?;
        fs::write(assets.join("demo image.PNG"), TEST_PNG)?;
        fs::write(assets.join("invalid.png"), b"<svg/>")?;
        fs::write(dir.path().join("private.png"), TEST_PNG)?;
        let sources = [
            "./media/demo image.PNG",
            "media/demo image.PNG",
            "./media/demo image.PNG",
            "media/invalid.png",
            "missing.png",
            "../private.png",
            "media/../../private.png",
            "https://example.org/private.png",
            "file:///private.png",
            "linked.png",
            "linked/demo image.PNG",
        ];
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink("../private.png", root.join("linked.png"))?;
            symlink("media", root.join("linked"))?;
            let linked_root = dir.path().join("alias");
            symlink(&root, &linked_root)?;
            assert!(readme_images(&linked_root, sources.map(String::from)).is_empty());
        }
        let images = readme_images(&root, sources.map(String::from));
        assert_eq!(images.len(), 2);
        assert_eq!(images[sources[0]], TEST_PNG);
        assert_eq!(images[sources[1]], TEST_PNG);
        Ok(())
    }

    #[test]
    fn readme_images_bound_attempts_and_charge_malformed_images() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("good.png"), TEST_PNG)?;
        let misses = (0..README_IMAGE_SOURCES).map(|i| format!("missing{i}.png"));
        assert!(readme_images(root, misses.chain(["good.png".into()])).is_empty());
        let mut bad = Vec::new();
        for i in 0..README_IMAGE_BYTES / ICON_LIMIT {
            let name = format!("invalid{i}.png");
            fs::write(root.join(&name), vec![0; ICON_LIMIT as usize])?;
            bad.push(name);
        }
        bad.push("good.png".into());
        assert!(readme_images(root, bad).is_empty());
        Ok(())
    }

    #[test]
    fn readme_images_bound_decoded_pixels_even_for_tiny_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let large = root.join("a.png");
        image::GrayImage::new(1024, 1024).save(&large)?;
        for name in ["b.png", "c.png", "d.png"] {
            fs::copy(&large, root.join(name))?;
        }
        fs::write(root.join("small.png"), TEST_PNG)?;
        fs::write(root.join("last.png"), TEST_PNG)?;
        let sources = ["a.png", "b.png", "c.png", "small.png", "d.png", "last.png"];
        let images = readme_images(root, sources.map(String::from));
        assert_eq!(images.len(), 5);
        assert!(!images.contains_key("d.png"));
        assert_eq!(images["last.png"], TEST_PNG);
        Ok(())
    }

    #[test]
    fn readme_images_use_only_the_selected_archive_and_regular_entries() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("demo.vsix");
        let mut zip = ZipWriter::new(File::create(&path)?);
        let options = SimpleFileOptions::default();
        zip.start_file("extension/package.json", options)?;
        zip.write_all(MANIFEST)?;
        zip.add_symlink("extension/linked", "media", options)?;
        zip.add_symlink("extension/s.png", "media/demo.png", options)?;
        for name in [
            "extension/media/demo.png",
            "extension/linked/demo.png",
            "extension/reparse.png",
            "outside.png",
        ] {
            zip.start_file(name, options)?;
            zip.write_all(TEST_PNG)?;
        }
        zip.finish()?;
        // Simulate a Windows reparse point on any platform. The directory
        // record stores external attributes at offset 38, the name at 46.
        let mut data = fs::read(&path)?;
        let name = b"extension/reparse.png";
        let offset = data.windows(name.len()).rposition(|w| w == name).unwrap() - 46;
        assert_eq!(&data[offset..offset + 4], b"PK\x01\x02");
        data[offset + 39] |= 4;
        fs::write(&path, data)?;

        let (_, _, selected) =
            fetch_with_path("test.demo", &[dir.path().join("stale"), path.clone()])?;
        assert_eq!(selected, path);
        let sources = [
            "./media/demo.png",
            "linked/demo.png",
            "s.png",
            "outside.png",
            "reparse.png",
        ];
        let images = readme_images(&selected, sources.map(String::from));
        assert_eq!(images.len(), 1);
        assert_eq!(images[sources[0]], TEST_PNG);
        #[cfg(unix)]
        {
            let link = dir.path().join("linked.vsix");
            std::os::unix::fs::symlink(&path, &link)?;
            assert!(readme_images(&link, sources.map(String::from)).is_empty());
        }
        Ok(())
    }

    #[test]
    fn folder_icon_failures_do_not_hide_metadata() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("package.json"), MANIFEST)?;
        fs::write(root.join("README.md"), "Overview")?;
        assert!(preview_icon(root)?.is_none());
        let assets = root.join("assets");
        fs::create_dir(&assets)?;
        let icon = assets.join("icon.PNG");
        fs::write(&icon, TEST_PNG)?;
        assert_eq!(preview_icon(root)?.as_deref(), Some(TEST_PNG));
        fs::write(&icon, b"<svg/>")?;
        assert!(preview_icon(root)?.is_none());
        let mut large = TEST_PNG.to_vec();
        large[16..20].copy_from_slice(&1025_u32.to_be_bytes());
        fs::write(&icon, large)?;
        assert!(preview_icon(root)?.is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            fs::write(root.join("real.png"), TEST_PNG)?;
            fs::remove_file(&icon)?;
            symlink("../real.png", &icon)?;
            assert!(preview_icon(root)?.is_none());
            fs::rename(&assets, root.join("original"))?;
            fs::remove_file(root.join("original/icon.PNG"))?;
            fs::write(root.join("original/icon.PNG"), TEST_PNG)?;
            symlink("original", &assets)?;
            assert!(preview_icon(root)?.is_none());
        }
        Ok(())
    }

    #[test]
    fn vsix_icons_require_regular_entries_and_bounded_expansion() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("demo.vsix");
        let preview = |data: &[u8], linked_parent: bool| -> Result<Option<Vec<u8>>> {
            let mut zip = ZipWriter::new(File::create(&path)?);
            let options =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            zip.start_file("extension/package.json", options)?;
            zip.write_all(MANIFEST)?;
            zip.start_file("extension/README.md", options)?;
            zip.write_all(b"Overview")?;
            if linked_parent {
                zip.add_symlink("extension/assets", "../outside", options)?;
            } else {
                zip.add_directory("extension/assets/", options)?;
            }
            zip.start_file("extension/assets/icon.PNG", options)?;
            zip.write_all(data)?;
            zip.finish()?;
            preview_icon(&path)
        };
        assert_eq!(preview(TEST_PNG, false)?.as_deref(), Some(TEST_PNG));
        assert!(preview(TEST_PNG, true)?.is_none());
        assert!(preview(&vec![0; ICON_LIMIT as usize + 1], false)?.is_none());
        let mut stream = TEST_PNG;
        assert!(bytes(&mut stream, 3, ICON_LIMIT).is_err());
        assert_eq!(stream.len(), TEST_PNG.len() - 4);
        Ok(())
    }

    #[test]
    fn reads_local_and_archived_metadata_and_limits_readmes() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("extension");
        let dir = root.as_path();
        fs::create_dir(dir)?;
        let manifest = br#"{"publisher":"Test","name":"demo","version":"1.0.0","engines":{"vscode":"*"},"license":"MIT","categories":["Themes"]}"#;
        fs::write(dir.join("package.json"), manifest)?;
        fs::write(dir.join("ReadMe.md"), "Overview")?;
        let (_, local) = fetch("test.demo", &[dir.into()])?;
        assert_eq!(local.readme.as_deref(), Some("Overview"));
        assert_eq!(local.categories, ["Themes"]);
        #[cfg(unix)]
        {
            let readme = dir.join("ReadMe.md");
            fs::remove_file(&readme)?;
            fs::write(tmp.path().join("README.md"), "outside")?;
            std::os::unix::fs::symlink("../README.md", readme)?;
            let (_, linked) = fetch("test.demo", &[dir.into()])?;
            assert!(linked.readme.is_none() && linked.readme_error.is_some());
        }

        let path = dir.join("demo.vsix");
        let mut zip = ZipWriter::new(File::create(&path)?);
        zip.start_file("extension/package.json", SimpleFileOptions::default())?;
        zip.write_all(manifest)?;
        zip.start_file("extension/readme.MD", SimpleFileOptions::default())?;
        zip.write_all(&vec![b'x'; MARKDOWN_LIMIT as usize + 1])?;
        zip.finish()?;
        let (_, packaged) = fetch("test.demo", &[dir.join("missing"), path])?;
        assert_eq!(packaged.license.as_deref(), Some("MIT"));
        assert!(packaged.readme.is_none() && packaged.readme_error.is_some());
        Ok(())
    }
}
