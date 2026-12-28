//! New versions of the app, from its releases on GitHub. Only tasks in the
//! background call this, and nothing here runs what it has downloaded.
mod package;
pub use package::{Kept, Progress, fetch};

use crate::{installed::policy, proxies};
use semver::Version;
use serde::Deserialize;
use std::{
    fmt,
    io::{ErrorKind, Read},
    time::Duration,
};
use ureq::{Body, http::Response};
use url::Url;

/// The newest release. GitHub leaves out drafts and early versions here.
const LATEST: &str = "https://api.github.com/repos/CGQAQ/vscode-gpui/releases/latest";
/// All of them for a browser.
pub const LIST: &str = "https://github.com/CGQAQ/vscode-gpui/releases";
/// The newest one for a browser.
pub const PAGE: &str = "https://github.com/CGQAQ/vscode-gpui/releases/latest";
/// The checksums of all files of a release, as `sha256sum` writes them.
const SUMS: &str = "SHA256SUMS.txt";
const MAX_ANSWER: u64 = 4 * 1024 * 1024;
const MAX_SUMS: u64 = 64 * 1024;
const MAX_PACKAGE: u64 = 2 * 1024 * 1024 * 1024;

/// Where the releases are.
#[derive(Clone, Debug)]
pub struct Source {
    latest: Url,
    /// A server on this computer that stands in for GitHub in a check.
    local: bool,
}

impl Default for Source {
    fn default() -> Self {
        Self {
            latest: LATEST.parse().expect("a valid address"),
            local: false,
        }
    }
}

impl Source {
    #[cfg(any(test, feature = "smoke"))]
    pub fn local(port: u16) -> Self {
        Self {
            latest: (format!("http://127.0.0.1:{port}/latest").parse()).expect("a valid address"),
            local: true,
        }
    }

    /// GitHub sends downloads on to its storage, and nowhere else.
    fn allows(&self, url: &Url) -> bool {
        if self.local {
            return url.origin() == self.latest.origin();
        }
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && matches!(
                url.host_str(),
                Some(
                    "api.github.com"
                        | "github.com"
                        | "objects.githubusercontent.com"
                        | "release-assets.githubusercontent.com"
                )
            )
    }

    fn get(&self, url: &Url) -> Result<Response<Body>, Problem> {
        let agent = ureq::Agent::config_builder()
            .user_agent(concat!("Code-GPUI/", env!("CARGO_PKG_VERSION")))
            .https_only(!self.local)
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .build();
        let agent = proxies::client(agent);
        let mut url = url.clone();
        for _ in 0..=4 {
            if !self.allows(&url) {
                return Err(Problem::Unclear);
            }
            let choice = &policy::current().proxies;
            let response = proxies::send(&url, choice, |proxy, tls| {
                let request = agent
                    .get(url.as_str())
                    .header("Accept", "application/octet-stream, application/json");
                let request = request.config().proxy(proxy).tls_config(tls);
                request.build().call()
            });
            let response = response.map_err(|_| Problem::Offline)?;
            match response.status().as_u16() {
                200 => return Ok(response),
                301 | 302 | 303 | 307 | 308 => {
                    let next = response.headers().get("location");
                    let next = next.and_then(|next| next.to_str().ok());
                    url = next
                        .and_then(|next| url.join(next).ok())
                        .ok_or(Problem::Unclear)?;
                }
                404 => return Err(Problem::Missing),
                403 | 429 => return Err(Problem::Busy),
                code => return Err(Problem::Answer(code)),
            }
        }
        Err(Problem::Unclear)
    }

    fn text(&self, url: &Url, max: u64) -> Result<String, Problem> {
        let body = self.get(url)?.into_body();
        let mut bytes = vec![];
        (body.into_reader().take(max + 1).read_to_end(&mut bytes)).map_err(|_| Problem::Broken)?;
        if bytes.len() as u64 > max {
            return Err(Problem::Unclear);
        }
        String::from_utf8(bytes).map_err(|_| Problem::Unclear)
    }
}

/// Why there is no new version, or why it could not be used.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// The repository is private, or has no release yet.
    NoReleases,
    /// A file of the release is gone.
    Missing,
    Busy,
    Offline,
    Answer(u16),
    /// The answer makes no sense.
    Unclear,
    /// The connection dropped in the middle.
    Broken,
    NoSum,
    WrongSum,
    Full,
    Disk(String),
    /// Another program changed the file after its download.
    Changed,
    /// The user or a setting stopped it.
    Stopped,
}

impl Problem {
    fn write(error: &std::io::Error) -> Self {
        match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::Full,
            _ => Self::Disk(error.to_string()),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoReleases => "GitHub shows no public release of Code GPUI.",
            Self::Missing => {
                "The release on GitHub has lost a file that belongs to it. Please try again later."
            }
            Self::Busy => {
                "GitHub has had too many requests from this network. Please try again later."
            }
            Self::Offline => "GitHub could not be reached. Check the connection and try again.",
            Self::Answer(code) => return write!(f, "GitHub answered with the error {code}."),
            Self::Unclear => "GitHub sent an answer that does not describe a release.",
            Self::Broken => "The connection broke during the download. Please try again.",
            Self::NoSum => {
                "The release has no checksum for this file, so it was not used. Please report this."
            }
            Self::WrongSum => {
                "The download does not match its checksum, so it was deleted. Please try again."
            }
            Self::Full => "The disk is full. Make some room and download the update again.",
            Self::Disk(error) => {
                return write!(f, "The update could not be written to the disk. {error}");
            }
            Self::Changed => {
                "Something changed the downloaded update, so it was not started. Please download it again."
            }
            Self::Stopped => "The update was cancelled.",
        })
    }
}

impl std::error::Error for Problem {}

/// The file that a system needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub name: String,
    url: Url,
    pub size: u64,
    /// Where the checksums are.
    sums: Url,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    /// What a browser shows about it.
    pub page: String,
    /// Markdown.
    pub notes: String,
    pub published: Option<jiff::Timestamp>,
    /// Not every system has one.
    pub package: Option<Package>,
}

#[derive(Deserialize)]
struct Answer {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    body: Option<String>,
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
}

/// What `scripts/package-setup.mjs` and `scripts/package-macos.mjs` call it.
pub fn package_name(version: &Version) -> Option<String> {
    let end = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "windows-x64-setup.exe",
        ("macos", "aarch64") => "macos-arm64.dmg",
        _ => return None,
    };
    Some(format!("CodeGPUI-{version}-{end}"))
}

fn read(answer: &str, current: &Version, source: &Source) -> Result<Option<Release>, Problem> {
    let answer: Answer = serde_json::from_str(answer).map_err(|_| Problem::Unclear)?;
    let version = answer.tag_name.strip_prefix('v').map(Version::parse);
    let Some(Ok(version)) = version else {
        return Err(Problem::Unclear);
    };
    // The same version again, and never an older or an early one.
    if answer.draft || answer.prerelease || !version.pre.is_empty() || version <= *current {
        return Ok(None);
    }
    let asset = |name: &str| {
        let asset = answer.assets.iter().find(|asset| asset.name == name)?;
        let url = Url::parse(&asset.browser_download_url).ok()?;
        source.allows(&url).then_some((url, asset.size))
    };
    let sums = asset(SUMS);
    let package = package_name(&version)
        .and_then(|name| asset(&name).map(|(url, size)| (name, url, size)))
        .filter(|(.., size)| (1..=MAX_PACKAGE).contains(size))
        .map(|(name, url, size)| {
            Ok(Package {
                name,
                url,
                size,
                sums: sums.ok_or(Problem::NoSum)?.0,
            })
        })
        .transpose()?;
    // A browser goes to a page of this repository only.
    let page = answer.html_url;
    let page = (page.strip_prefix(LIST))
        .is_some_and(|rest| rest.starts_with('/'))
        .then_some(page);
    Ok(Some(Release {
        version,
        page: page.unwrap_or_else(|| PAGE.into()),
        notes: answer.body.unwrap_or_default().replace("\r\n", "\n"),
        published: answer.published_at.and_then(|at| at.parse().ok()),
        package,
    }))
}

/// The newest release if it is newer than this version.
pub fn newer(source: &Source, current: &Version) -> Result<Option<Release>, Problem> {
    let answer = source
        .text(&source.latest, MAX_ANSWER)
        .map_err(|problem| match problem {
            Problem::Missing => Problem::NoReleases,
            problem => problem,
        })?;
    read(&answer, current, source)
}

pub fn current() -> Version {
    env!("CARGO_PKG_VERSION").parse().expect("a valid version")
}

#[cfg(any(test, feature = "smoke"))]
pub mod fake;
#[cfg(test)]
mod tests;
