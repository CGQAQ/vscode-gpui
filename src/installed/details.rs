//! Inspect local packages without extracting or activating them.
use crate::registry::{Listing, details::Details};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
use zip::ZipArchive;

const MANIFEST_LIMIT: u64 = 4 * 1024 * 1024;
const README_LIMIT: u64 = 512 * 1024;

// Also bound the actual stream, since a ZIP's declared size is untrusted.
fn text(reader: impl Read, size: u64, limit: u64) -> Result<String> {
    ensure!(size <= limit, "File exceeds {} KiB", limit / 1024);
    let mut data = String::new();
    reader.take(size + 1).read_to_string(&mut data)?;
    ensure!(data.len() as u64 == size, "Unexpected file size");
    Ok(data)
}

fn local(path: &Path, limit: u64) -> Result<String> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file(),
        "Expected a regular file inside the extension"
    );
    text(File::open(path)?, meta.len(), limit)
}

fn archived(zip: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<String> {
    let entry = zip.by_name(name)?;
    ensure!(entry.is_file(), "Expected a regular VSIX entry");
    let size = entry.size();
    text(entry, size, limit)
}

fn readme(path: &Path, zip: Option<ZipArchive<File>>) -> Result<Option<String>> {
    if let Some(mut zip) = zip {
        let name = zip
            .file_names()
            .find(|s| s.eq_ignore_ascii_case("extension/README.md"))
            .map(str::to_owned);
        return name
            .map(|name| archived(&mut zip, &name, README_LIMIT))
            .transpose();
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("README.md"))
        {
            return local(&entry.path(), README_LIMIT).map(Some);
        }
    }
    Ok(None)
}

fn inspect(id: &str, path: &Path) -> Result<Option<(Listing, Details)>> {
    let (raw, zip) = if path.is_dir() {
        (local(&path.join("package.json"), MANIFEST_LIMIT)?, None)
    } else {
        let meta = path.metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= crate::vsix::MAX_ARCHIVE,
            "Invalid VSIX"
        );
        let mut zip = ZipArchive::new(File::open(path)?)?;
        (
            archived(&mut zip, "extension/package.json", MANIFEST_LIMIT)?,
            Some(zip),
        )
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
    let field = |key: &str| manifest[key].as_str().filter(|s| !s.trim().is_empty());
    let version = field("version").context("Missing extension version")?;
    let listing = Listing {
        id: id.to_owned(),
        display_name: field("displayName").unwrap_or(name).to_owned(),
        description: field("description").unwrap_or_default().to_owned(),
        version: version.to_owned(),
        downloads: 0,
    };
    let (readme, readme_error) = match readme(path, zip) {
        Ok(value) => (
            value.map(|s| s.trim_start_matches('\u{feff}').to_owned()),
            None,
        ),
        Err(e) => (None, Some(format!("Cannot read local README. {e}"))),
    };
    let repository = field("repository")
        .or_else(|| manifest["repository"]["url"].as_str())
        .and_then(crate::registry::details::https_link);
    let details = Details {
        readme,
        readme_error,
        license: field("license")
            .or_else(|| manifest["license"]["type"].as_str())
            .map(str::to_owned),
        repository,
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
        icon: None,
    };
    Ok(Some((listing, details)))
}

pub fn fetch(id: &str, paths: &[PathBuf]) -> Result<(Listing, Details)> {
    // A stale or corrupt sibling must not prevent opening another extension.
    paths
        .iter()
        .find_map(|path| inspect(id, path).ok().flatten())
        .with_context(|| format!("Cannot find a readable local package for {id}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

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
        zip.write_all(&vec![b'x'; README_LIMIT as usize + 1])?;
        zip.finish()?;
        let (_, packaged) = fetch("test.demo", &[dir.join("missing"), path])?;
        assert_eq!(packaged.license.as_deref(), Some("MIT"));
        assert!(packaged.readme.is_none() && packaged.readme_error.is_some());
        Ok(())
    }
}
