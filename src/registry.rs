//! Open VSX REST client. Never use the search result's download URL: that
//! artifact can be for another OS. Resolve the selected version on install.
pub mod changelog;
pub mod details;
pub mod features;
mod http;
pub mod search;
mod signature;
pub(crate) use signature::Proof;
pub mod versions;
#[cfg(feature = "smoke")]
pub(crate) use http::mock_requests;

use crate::{
    installed::{self, allowed::Candidate, policy},
    vsix,
};
use anyhow::{Context as _, Result, bail, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs,
    io::{Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;
use url::Url;

const API: &str = "https://open-vsx.org/api";
const METADATA_LIMIT: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub version: String,
    pub downloads: u64,
    /// The average of the reviews, and how many there are.
    pub rating: Option<f32>,
    pub reviews: u64,
    /// Whether the publisher owns the name on Open VSX.
    pub verified: bool,
    pub pre_release: bool,
    /// Whether the registry named its files, but no signature.
    pub unsigned: bool,
}

impl Listing {
    fn label(&self) -> installed::allowed::Label {
        installed::allowed::Label {
            platform: None,
            pre_release: self.pre_release,
        }
    }

    /// Why this version can't be installed.
    pub fn version_refusal(&self) -> Option<String> {
        let label = self.label();
        let own = Candidate::new(&self.id, &self.version, &label);
        policy::current().allowed.refusal(own)
    }
}

pub struct Page {
    pub items: Vec<Listing>,
    pub next: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    namespace: String,
    name: String,
    version: String,
    display_name: Option<String>,
    description: Option<String>,
    download_count: Option<u64>,
    average_rating: Option<f32>,
    review_count: Option<u64>,
    verified: Option<bool>,
    #[serde(default)]
    pre_release: bool,
    deprecated: Option<bool>,
    downloadable: Option<bool>,
    #[serde(default)]
    files: Named,
}

/// The files that a list of extensions names, which may not be all.
#[derive(Default, Deserialize)]
struct Named {
    sha256: Option<String>,
    signature: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Results {
    extensions: Vec<Entry>,
    total_size: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Release {
    #[serde(flatten)]
    entry: Entry,
    target_platform: String,
    files: Files,
    engines: Option<versions::Engines>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Files {
    download: String,
    sha256: String,
    signature: Option<String>,
    public_key: Option<String>,
}

pub(crate) fn split(id: &str) -> Option<(&str, &str)> {
    id.split_once('.')
        .filter(|(publisher, name)| installed::valid(publisher) && installed::valid(name))
}

fn is_version(version: &str) -> bool {
    version.starts_with(|c: char| c.is_ascii_digit())
        && version.len() <= 128
        && version
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || b".-+".contains(&v))
}

impl Entry {
    fn listing(self) -> Option<Listing> {
        let id = format!("{}.{}", self.namespace, self.name);
        split(&id)?;
        if !is_version(&self.version)
            || self.deprecated == Some(true)
            || self.downloadable == Some(false)
        {
            return None;
        }
        Some(Listing {
            id,
            version: self.version,
            display_name: self
                .display_name
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(self.name),
            description: self.description.unwrap_or_default(),
            downloads: self.download_count.unwrap_or_default(),
            rating: self.average_rating.filter(|r| (0.0..=5.0).contains(r)),
            reviews: self.review_count.unwrap_or_default(),
            verified: self.verified == Some(true),
            pre_release: self.pre_release,
            unsigned: self.files.sha256.is_some() && self.files.signature.is_none(),
        })
    }
}

fn page(data: Results, offset: usize) -> Page {
    // Offsets count raw hits, including entries filtered from our UI.
    let n = data.extensions.len();
    let end = offset.saturating_add(n);
    Page {
        items: data
            .extensions
            .into_iter()
            .filter_map(Entry::listing)
            .collect(),
        next: (n > 0 && end < data.total_size).then_some(end),
    }
}

fn search_url(term: &str, offset: usize) -> Result<Url> {
    let mut url = Url::parse(&format!("{API}/-/search"))?;
    url.query_pairs_mut()
        .append_pair("query", term)
        .append_pair("size", "25")
        .append_pair("offset", &offset.to_string());
    Ok(url)
}

// Never fetch a pasted link or send its tracking parameters to the registry.
fn exact_id(term: &str) -> Result<Option<String>> {
    if term.contains("://") {
        let url = Url::parse(term).context("Invalid extension link")?;
        ensure!(
            url.scheme() == "https"
                && url.host_str() == Some("marketplace.visualstudio.com")
                && url.path().trim_end_matches('/') == "/items",
            "Paste a VS Code Marketplace extension link or a publisher.name ID."
        );
        let mut ids = url.query_pairs().filter(|(key, _)| key == "itemName");
        let (_, id) = ids
            .next()
            .context("Missing itemName in the extension link.")?;
        ensure!(
            ids.next().is_none() && split(&id).is_some(),
            "Invalid extension ID in the link."
        );
        return Ok(Some(id.into_owned()));
    }
    let id = term.strip_prefix("@id:").unwrap_or(term).trim();
    if split(id).is_some() {
        return Ok(Some(id.to_owned()));
    }
    ensure!(
        !term.starts_with("@id:"),
        "Use @id:publisher.name to search by ID."
    );
    Ok(None)
}

fn latest(
    id: &str,
    mut fetch: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<Option<Listing>> {
    let (publisher, name) = split(id).context("Invalid extension ID")?;
    let url = format!("{API}/{publisher}/{name}/latest");
    let entry = fetch(&url)?
        .map(|bytes| serde_json::from_slice::<Entry>(&bytes))
        .transpose()?;
    Ok(entry
        .and_then(Entry::listing)
        .filter(|item| item.id.eq_ignore_ascii_case(id)))
}

/// Whether anybody can install it, maybe on another computer.
pub fn exists(id: &str) -> Result<bool> {
    Ok(latest(id, |url| http::bytes(url, METADATA_LIMIT))?.is_some())
}

pub fn search(term: &str, offset: usize) -> Result<Page> {
    let term = term.trim();
    ensure!(
        !term.is_empty() && term.len() <= 512,
        "Enter a shorter search term."
    );
    // The fuzzy endpoint can rank lookalike IDs ahead of the exact match.
    if let Some(id) = exact_id(term)? {
        let item = latest(&id, |url| http::bytes(url, METADATA_LIMIT))?.with_context(|| {
            format!("{id} is unavailable on Open VSX. The Microsoft Marketplace catalog differs.")
        })?;
        return Ok(Page {
            items: vec![item],
            next: None,
        });
    }
    let data = http::bytes(search_url(term, offset)?.as_str(), METADATA_LIMIT)?
        .context("Open VSX search is unavailable")?;
    Ok(page(
        serde_json::from_slice(&data).context("Invalid search response from Open VSX")?,
        offset,
    ))
}

thread_local! {
    static OTHER: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// The name of a system in the registry. Anything else gets the packages that
/// are for every system.
pub fn system(name: &str) -> &'static str {
    let known = [
        "linux-x64",
        "linux-arm64",
        "linux-armhf",
        "alpine-x64",
        "alpine-arm64",
        "darwin-x64",
        "darwin-arm64",
        "win32-x64",
        "win32-arm64",
    ];
    known
        .into_iter()
        .find(|own| *own == name)
        .unwrap_or("universal")
}

/// Look for packages of another system meanwhile, such as that of a server.
pub fn on_system<T>(system: &'static str, run: impl FnOnce() -> T) -> T {
    struct Back(Option<&'static str>);
    impl Drop for Back {
        fn drop(&mut self) {
            OTHER.set(self.0);
        }
    }
    let _back = Back(OTHER.replace(Some(system)));
    run()
}

/// Whether the packages are for this computer.
fn is_own_system() -> bool {
    OTHER.get().is_none()
}

fn platform() -> &'static str {
    if let Some(system) = OTHER.get() {
        return system;
    }
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "darwin-arm64",
        ("macos", "x86_64") => "darwin-x64",
        ("linux", "aarch64") => "linux-arm64",
        ("linux", "x86_64") => "linux-x64",
        ("windows", "aarch64") => "win32-arm64",
        ("windows", "x86_64") => "win32-x64",
        _ => "universal",
    }
}

fn resolve(item: &Listing, fetch: impl FnMut(&str) -> Result<Option<Vec<u8>>>) -> Result<Release> {
    let native = platform();
    let targets = [Some(native), (native != "universal").then_some("universal")];
    resolve_for(item, targets.into_iter().flatten(), fetch)
}

fn resolve_for(
    item: &Listing,
    targets: impl IntoIterator<Item = &'static str>,
    mut fetch: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<Release> {
    let (publisher, name) = split(&item.id).context("Invalid extension ID")?;
    ensure!(is_version(&item.version), "Invalid extension version");
    for target in targets {
        let url = format!("{API}/{publisher}/{name}/{target}/{}", item.version);
        let Some(bytes) = fetch(&url)? else { continue };
        let release: Release = serde_json::from_slice(&bytes)
            .context("Missing or invalid release metadata from Open VSX")?;
        let entry = &release.entry;
        ensure!(
            release.target_platform == target
                && entry.name.eq_ignore_ascii_case(name)
                && entry.namespace.eq_ignore_ascii_case(publisher)
                && entry.version == item.version,
            "Open VSX returned a different extension, version or platform"
        );
        ensure!(
            entry.downloadable != Some(false) && entry.deprecated != Some(true),
            "This extension is no longer available for installation"
        );
        return Ok(release);
    }
    bail!(
        "No matching Open VSX package for {} {} on {}.",
        item.id,
        item.version,
        platform()
    )
}

fn receive(mut body: impl Read, expected: &[u8], dir: &Path) -> Result<NamedTempFile> {
    let expected = std::str::from_utf8(expected)?.trim();
    ensure!(
        expected.len() == 64 && expected.bytes().all(|v| v.is_ascii_hexdigit()),
        "Invalid Open VSX checksum"
    );
    fs::create_dir_all(dir)?;
    let mut file = NamedTempFile::new_in(dir)?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 65536];
    let mut length = 0u64;
    loop {
        let count = body.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        length += count as u64;
        ensure!(length <= vsix::MAX_ARCHIVE, "Extension exceeds 512 MiB");
        hash.update(&buffer[..count]);
        file.write_all(&buffer[..count])?;
    }
    ensure!(
        expected.eq_ignore_ascii_case(&format!("{:x}", hash.finalize())),
        "The download did not match the Open VSX checksum"
    );
    Ok(file)
}

/// This version, or the newest one that `extensions.allowed` has.
pub fn download_allowed(item: &Listing, dir: &Path) -> Result<(installed::Staged, String)> {
    let Some(reason) = item.version_refusal() else {
        return download(item, dir);
    };
    let found = versions::latest(&item.id, false)?;
    let found =
        found.with_context(|| format!("{} cannot be installed because {reason}.", item.id))?;
    found.fetch(&item.id, dir)
}

pub fn download(item: &Listing, dir: &Path) -> Result<(installed::Staged, String)> {
    let release = resolve(item, |url| http::bytes(url, METADATA_LIMIT))?;
    download_release(item, dir, release)
}

fn download_release(
    item: &Listing,
    dir: &Path,
    release: Release,
) -> Result<(installed::Staged, String)> {
    let files = release.files;
    let digest = http::bytes(&files.sha256, 256)?.context("Missing Open VSX checksum")?;
    let body =
        http::get(&files.download, vsix::MAX_ARCHIVE)?.context("Extension download unavailable")?;
    let file = receive(body, &digest, dir)?;
    let (verification, proof) = match (files.signature, files.public_key) {
        // The user's own decision. The package counts as one without a signature.
        (Some(_), Some(_)) if !policy::current().verify => (
            "The signature was not checked, because extensions.verifySignature is off. Only the SHA-256 checksum was verified.",
            None,
        ),
        (Some(signature), Some(key)) => {
            ensure!(
                key.starts_with("https://open-vsx.org/api/-/public-key/"),
                "Unexpected signing key URL"
            );
            let key = http::bytes(&key, 4096)?.context("Missing Open VSX public key")?;
            let signature = http::bytes(&signature, signature::MAX_SIGZIP)?
                .context("Missing Open VSX signature")?;
            let proof = signature::verify(&key, &signature, file.path())
                .context("The signature of this package is wrong. Somebody may have changed it, so it was not installed")?;
            ("Registry signature and SHA-256 verified.", Some(proof))
        }
        (None, None) => (
            "Unsigned package. Only the SHA-256 checksum was verified.",
            None,
        ),
        _ => bail!("Incomplete signing information from Open VSX"),
    };
    let mut package = inspect_download(item, file)?;
    package.origin = installed::plan::offline::Origin::OpenVsx(proof);
    package.listed(&release.target_platform, release.entry.pre_release);
    let channel = if release.entry.pre_release
        || semver::Version::parse(&item.version).is_ok_and(|v| !v.pre.is_empty())
    {
        ", pre-release"
    } else {
        ""
    };
    Ok((
        package,
        format!(
            "Open VSX ({}{channel}). {verification}",
            release.target_platform
        ),
    ))
}

fn inspect_download(item: &Listing, file: NamedTempFile) -> Result<installed::Staged> {
    let package = installed::inspect(file)?;
    ensure!(
        package.id.eq_ignore_ascii_case(&item.id) && package.version == item.version,
        "The VSIX manifest does not match the selected extension"
    );
    Ok(package)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_of_another_system_are_for_one_task_only() {
        let own = platform();
        assert!(is_own_system());
        on_system(system("alpine-x64"), || {
            assert_eq!(platform(), "alpine-x64");
            assert!(!is_own_system());
            on_system(system("plan9-x64"), || assert_eq!(platform(), "universal"));
            assert_eq!(platform(), "alpine-x64");
            let thread = std::thread::spawn(platform);
            assert_eq!(thread.join().unwrap(), own);
        });
        assert_eq!(platform(), own);
    }

    #[test]
    fn marketplace_links_only_supply_an_exact_open_vsx_id() -> Result<()> {
        let id = "esbenp.prettier-vscode";
        for input in [
            id,
            "@id:esbenp.prettier-vscode",
            "https://marketplace.visualstudio.com/items?itemName=esbenp.prettier-vscode&ref=private#details",
            "https://marketplace.visualstudio.com/items/?itemName=esbenp%2Eprettier-vscode",
        ] {
            assert_eq!(exact_id(input)?.as_deref(), Some(id));
        }
        assert!(exact_id("color theme")?.is_none());
        for input in [
            "https://example.com/items?itemName=pub.name",
            "https://marketplace.visualstudio.com/items?itemName=pub.name&itemName=pub.other",
            "https://marketplace.visualstudio.com/items?itemName=pub.%2Ffile",
            "https://marketplace.visualstudio.com/items",
            "@id:bad/id",
        ] {
            assert!(exact_id(input).is_err());
        }
        Ok(())
    }

    #[test]
    fn queries_escape_operators_and_page_by_server_offset() -> Result<()> {
        let url = search_url("C++ & λ#", 0)?;
        assert_eq!(url.query_pairs().next().unwrap().1, "C++ & λ#");
        let data = serde_json::from_str(
            r#"{"extensions":[
          {"namespace":"pub","name":"deprecated","version":"1","deprecated":true},
          {"namespace":"pub","name":"first","version":"1.2.0","downloadCount":2,
            "averageRating":4.5,"reviewCount":3,"verified":true},
          {"namespace":"pub","name":"../escape","version":"1"}],"totalSize":12}"#,
        )?;
        let result = page(data, 5);
        assert_eq!(result.next, Some(8));
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].id, "pub.first");
        let first = &result.items[0];
        assert_eq!((first.downloads, first.reviews), (2, 3));
        assert!(first.verified && !first.pre_release && first.rating == Some(4.5));
        Ok(())
    }

    #[test]
    fn resolves_exact_artifact_falling_back_only_on_missing_target() -> Result<()> {
        let item = Listing {
            id: "Pub.Example".into(),
            version: "1.2.3".into(),
            display_name: String::new(),
            description: String::new(),
            downloads: 0,
            ..Default::default()
        };
        let bytes = |target: &str, version: &str| {
            serde_json::to_vec(&serde_json::json!({
                "namespace":"pub","name":"example","version":version,"targetPlatform":target,
                "files":{"download":"url","sha256":"hash"}
            }))
            .unwrap()
        };
        let mut calls = vec![];
        let result = resolve(&item, |url| {
            calls.push(url.to_owned());
            Ok(url
                .ends_with("/universal/1.2.3")
                .then(|| bytes("universal", "1.2.3")))
        })?;
        assert_eq!(result.target_platform, "universal");
        assert!(calls[0].ends_with(&format!("/{}/1.2.3", platform())));
        assert_eq!(
            resolve(&item, |_| Ok(Some(bytes(platform(), "1.2.3"))))?.target_platform,
            platform()
        );
        assert!(resolve(&item, |_| Ok(Some(bytes(platform(), "1.2.4")))).is_err());
        assert!(resolve(&item, |_| Ok(Some(bytes("wrong-platform", "1.2.3")))).is_err());
        assert!(resolve(&item, |_| Ok(None)).is_err());
        Ok(())
    }

    #[test]
    fn manifest_must_match_the_selected_id_and_version() -> Result<()> {
        use zip::{ZipWriter, write::SimpleFileOptions};
        let profile = tempfile::tempdir()?;
        let entry: Entry =
            serde_json::from_str(r#"{"namespace":"Pub","name":"example","version":"1.0.0"}"#)?;
        let item = entry.listing().unwrap();
        for (publisher, name, version, expected) in [
            ("pub", "Example", "1.0.0", true),
            ("other", "example", "1.0.0", false),
            ("pub", "other", "1.0.0", false),
            ("pub", "example", "2.0.0", false),
        ] {
            let mut file = NamedTempFile::new_in(profile.path())?;
            let mut zip = ZipWriter::new(file.as_file_mut());
            zip.start_file("extension/package.json", SimpleFileOptions::default())?;
            serde_json::to_writer(
                &mut zip,
                &serde_json::json!({
                    "publisher":publisher,"name":name,"version":version,"engines":{"vscode":"*"}
                }),
            )?;
            zip.finish()?;
            assert_eq!(inspect_download(&item, file).is_ok(), expected);
        }
        assert_eq!(fs::read_dir(profile.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn changed_downloads_do_not_leave_installed_files() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let digest = format!("{:x}", Sha256::digest(b"program"));
        let file = receive(&b"program"[..], digest.as_bytes(), profile.path())?;
        assert_eq!(fs::read(file.path())?, b"program");
        drop(file);
        assert!(receive(&b"tampered"[..], digest.as_bytes(), profile.path()).is_err());
        assert!(receive(std::io::empty(), b"bad hash", profile.path()).is_err());
        assert_eq!(fs::read_dir(profile.path())?.count(), 0);
        Ok(())
    }

    #[test]
    #[ignore = "uses the public Open VSX registry"]
    fn live_open_vsx() -> Result<()> {
        let results = search("dracula", 0)?;
        assert!(!results.items.is_empty());
        let result = search(
            "https://marketplace.visualstudio.com/items?itemName=dracula-theme.theme-dracula",
            0,
        )?;
        let item = &result.items[0];
        let profile = tempfile::tempdir()?;
        let (package, verification) = download(item, profile.path())?;
        assert_eq!(package.id, "dracula-theme.theme-dracula");
        assert!(verification.contains("signature and SHA-256 verified"));
        assert!(installed::list(profile.path())?.is_empty());
        println!("{} {} · {}", package.id, package.version, verification);
        let installed = package.install()?;
        let notes = changelog::fetch(item)?;
        let packaged = installed::changelog::fetch(item, &installed)?;
        if let Some(notes) = notes {
            assert_eq!(packaged.as_deref(), Some(notes.as_str()));
            println!(
                "Open VSX and VSIX changelogs match ({} bytes).",
                notes.len()
            );
        }
        assert_eq!(installed::list(profile.path())?, [installed]);
        Ok(())
    }
}
