//! Only explicitly installed VSIX copies in Code GPUI's own profile persist.
//! A project cannot opt itself in by supplying a .vscode directory.
pub mod allowed;
mod behind_links;
pub mod built_in;
pub mod changelog;
pub mod channels;
pub mod details;
pub mod enablement;
pub mod everywhere;
pub mod features;
pub mod plan;
pub mod policy;
pub mod profiles;
pub mod reaching;
pub mod support;
pub mod unpacked;

use crate::vsix;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub struct Staged {
    file: NamedTempFile,
    pub id: String,
    pub version: String,
    /// The versions of VS Code that it is made for.
    pub(crate) engine: String,
    dependencies: Vec<String>,
    members: serde_json::Value,
    /// Whether it has code of its own.
    runs: bool,
    label: allowed::Label,
    pub(crate) origin: plan::offline::Origin,
}

#[derive(Deserialize)]
struct Manifest {
    publisher: String,
    name: String,
    version: String,
    engines: Engines,
    #[serde(default, rename = "extensionDependencies")]
    dependencies: Vec<String>,
    #[serde(default, rename = "extensionPack")]
    members: serde_json::Value,
    #[serde(default)]
    main: serde_json::Value,
    #[serde(default)]
    browser: serde_json::Value,
}

impl Manifest {
    fn runs(&self) -> bool {
        self.main.is_string() || self.browser.is_string()
    }
}

#[derive(Deserialize)]
struct Engines {
    vscode: String,
}

pub(crate) fn valid(part: &str) -> bool {
    !part.is_empty()
        && part
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}

/// Another folder at the same place has another name here.
fn identity(root: &Path) -> Result<String> {
    let mut key = Sha256::new();
    // Nobody here can tell whether it is still the same folder.
    if let Some(address) = crate::remote::uri(root) {
        key.update(address);
        return Ok(format!("{:x}", key.finalize()));
    }
    key.update(root.canonicalize()?.as_os_str().as_encoded_bytes());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = root.metadata()?;
        key.update(meta.dev().to_le_bytes());
        key.update(meta.ino().to_le_bytes());
    }
    #[cfg(windows)]
    {
        // A different directory at the same path must not inherit trust.
        let info = winapi_util::file::information(winapi_util::Handle::from_path_any(root)?)?;
        key.update(info.volume_serial_number().to_le_bytes());
        key.update(info.file_index().to_le_bytes());
    }
    Ok(format!("{:x}", key.finalize()))
}

fn directory(root: &Path, profile: &Path) -> Result<PathBuf> {
    Ok(packages(profile).join(identity(root)?))
}

/// The place of a folder next to that of another one.
pub fn beside(known: &Path, root: &Path) -> Result<PathBuf> {
    Ok(known.with_file_name(identity(root)?))
}

/// `--extensions-dir` takes the packages elsewhere.
fn packages(profile: &Path) -> PathBuf {
    std::env::var_os(crate::cli::EXTENSIONS).map_or_else(|| profile.join("installed"), Into::into)
}

/// The one profile that every window without a folder uses.
pub fn without_folder() -> Result<PathBuf> {
    Ok(packages(&data()?).join("empty-window"))
}

pub fn data() -> Result<PathBuf> {
    std::env::var_os("CODE_GPUI_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|p| p.join(".code-gpui")))
        .context("Missing profile directory")
}

pub fn for_workspace(root: &Path) -> Result<PathBuf> {
    directory(root, &data_for(root)?)
}

/// Small programs that Git starts.
pub fn for_git(root: &Path) -> Result<PathBuf> {
    Ok(data_for(root)?.join("git"))
}

/// What all windows share.
pub fn shared(root: Option<&Path>) -> Result<PathBuf> {
    root.map_or_else(data, data_for)
}

/// Workflows have a folder of their own.
pub(crate) fn data_for(_root: &Path) -> Result<PathBuf> {
    #[cfg(feature = "smoke")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--smoke-test")
        && !crate::remote::is(_root)
    {
        return Ok(_root.with_file_name("smoke-state"));
    }
    data()
}

pub fn list(dir: &Path) -> Result<Vec<PathBuf>> {
    if !dir.try_exists()? {
        return Ok(vec![]);
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_file()
            && path.extension().is_some_and(|value| value == "vsix")
            && let Some((publisher, name)) = path
                .file_stem()
                .and_then(|v| v.to_str())
                .and_then(|s| s.split_once('.'))
            && valid(publisher)
            && valid(name)
        {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

// Copy before showing the consent dialog. A later change to the source
// archive cannot replace the bytes the user was asked to approve.
pub fn stage(source: &Path, dir: &Path) -> Result<Staged> {
    let source = File::open(source)?;
    ensure!(source.metadata()?.is_file(), "Expected a local VSIX file");
    fs::create_dir_all(dir)?;
    let mut file = NamedTempFile::new_in(dir)?;
    let copied = io::copy(&mut source.take(vsix::MAX_ARCHIVE + 1), &mut file)?;
    ensure!(copied <= vsix::MAX_ARCHIVE, "VSIX exceeds 512 MiB");
    inspect(file)
}

pub(super) fn inspect(file: NamedTempFile) -> Result<Staged> {
    file.as_file().sync_all()?;
    let extracted = vsix::extract(file.path())?;
    let path = extracted.path().join("package.json");
    ensure!(
        path.metadata()?.len() <= details::MANIFEST_LIMIT,
        "VSIX manifest exceeds 4 MiB"
    );
    let raw = fs::read_to_string(path)?;
    let manifest: Manifest = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    ensure!(
        valid(&manifest.publisher)
            && valid(&manifest.name)
            && !manifest.engines.vscode.is_empty()
            && !manifest.version.is_empty()
            && !manifest.version.contains(char::is_control),
        "Invalid VSIX identity"
    );
    let id = format!("{}.{}", manifest.publisher, manifest.name).to_ascii_lowercase();
    let label = allowed::Label::read(file.path())?;
    Ok(Staged {
        origin: plan::offline::Origin::Local,
        label,
        file,
        id,
        runs: manifest.runs(),
        version: manifest.version,
        engine: manifest.engines.vscode,
        dependencies: manifest.dependencies,
        members: manifest.members,
    })
}

impl Staged {
    /// What the registry says about it.
    pub fn listed(&mut self, platform: &str, pre_release: bool) {
        self.label.listed(platform, pre_release);
    }

    pub(crate) fn path(&self) -> &Path {
        self.file.path()
    }

    pub(crate) fn manifest(&self) -> Result<serde_json::Value> {
        let text = details::text(self.path(), "package.json", details::MANIFEST_LIMIT)?;
        Ok(serde_json::from_str(text.trim_start_matches('\u{feff}'))?)
    }

    /// Whether the package isn't made for one system only.
    pub(crate) fn fits_all(&self) -> bool {
        let only = self.label.platform.as_deref();
        only.is_none_or(|name| name == "universal")
    }

    fn copy(&self, dir: &Path) -> Result<Self> {
        let mut copy = stage(self.path(), dir)?;
        copy.label = self.label.clone();
        copy.origin = self.origin.clone();
        Ok(copy)
    }

    /// Keep the package as a file that somebody asked for.
    pub fn save(self, path: &Path) -> Result<()> {
        crate::long_path::persist_new(self.file, path)
            .with_context(|| format!("Cannot save {}", path.display()))?;
        Ok(())
    }

    pub fn install(self) -> Result<PathBuf> {
        let path = self.file.path().with_file_name(format!("{}.vsix", self.id));
        crate::long_path::persist_new(self.file, &path)
            .context("Cannot install VSIX. The installed copy may have changed.")?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn sample(path: &Path, name: &str) -> Result<()> {
        let mut zip = ZipWriter::new(File::create(path)?);
        zip.start_file("extension/package.json", SimpleFileOptions::default())?;
        write!(
            zip,
            "{}",
            serde_json::json!({"publisher":"Local","name":name,"version":"1.0.0","engines":{"vscode":"*"}})
        )?;
        zip.finish()?;
        Ok(())
    }

    #[test]
    fn installs_only_the_approved_copy_and_scopes_it_to_one_workspace() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let profile = temp.path().join("profile");
        fs::create_dir(&root)?;
        let dir = directory(&root, &profile)?;
        let source = root.join("demo.vsix");
        sample(&source, "Demo")?;
        let bytes = fs::read(&source)?;
        let candidate = stage(&source, &dir)?;
        assert!(list(&dir)?.is_empty());
        sample(&source, "other")?;
        let installed = candidate.install()?;
        assert_eq!(fs::read(&installed)?, bytes);
        assert_eq!(list(&dir)?.as_slice(), std::slice::from_ref(&installed));
        assert!(stage(&installed, &dir)?.install().is_err());
        fs::rename(&root, temp.path().join("old"))?;
        fs::create_dir(&root)?;
        assert!(list(&directory(&root, &profile)?)?.is_empty());
        Ok(())
    }

    #[test]
    fn rejects_paths_in_extension_names_and_discards_cancelled_installs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("source.vsix");
        sample(&path, "../bad")?;
        assert!(stage(&path, dir.path()).is_err());
        sample(&path, "valid")?;
        drop(stage(&path, dir.path())?);
        assert!(list(dir.path())?.is_empty());
        Ok(())
    }
}
