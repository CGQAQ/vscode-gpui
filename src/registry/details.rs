//! Read-only Open VSX details. Never follow URLs embedded in the README.
use super::{API, Listing, METADATA_LIMIT, http, is_version, split};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use url::Url;

pub(super) const MARKDOWN_LIMIT: u64 = 512 * 1024;
pub(crate) const ICON_LIMIT: u64 = 1024 * 1024;

#[cfg(any(test, feature = "smoke"))]
pub(crate) const TEST_PNG: &[u8] =
    b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x04\0\0\0\xb5\x1c\x0c\x02\
    \0\0\0\x0bIDAT\x78\xda\x63\xfc\xff\x1f\0\x03\x03\x02\0\xef\xa2\xa7\x5b\
    \0\0\0\0IEND\xae\x42\x60\x82";

#[derive(Debug)]
pub struct Details {
    pub readme: Option<String>,
    pub license: Option<String>,
    pub repository: Option<String>,
    pub categories: Vec<String>,
    pub dependencies: Vec<String>,
    pub members: Vec<String>,
    pub updated: Option<String>,
    pub rating: Option<f64>,
    pub engines: Option<String>,
    pub pre_release: bool,
    /// Whether the registry has pre-releases of it.
    pub previews: bool,
    pub readme_error: Option<String>,
    pub icon: Option<Vec<u8>>,
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

// Local manifests use strings, while the registry lists namespace/extension
// objects. Never follow a URL from a package relationship.
pub(crate) fn related_ids(values: &Value) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    values
        .as_array()
        .into_iter()
        .flatten()
        .take(256)
        .filter_map(|item| {
            let id = if let Some(id) = item.as_str() {
                id.to_owned()
            } else {
                format!(
                    "{}.{}",
                    item["namespace"].as_str()?,
                    item["extension"].as_str()?
                )
            };
            if id.len() > 200 || split(&id).is_none() || !seen.insert(id.to_ascii_lowercase()) {
                return None;
            }
            Some(id)
        })
        .collect()
}

// Returned for an explicit browser action only. No DNS or HTTP lookup here.
pub(crate) fn https_link(value: &str) -> Option<String> {
    let url = Url::parse(value).ok()?;
    let host = url.domain()?.trim_end_matches('.');
    let (_, tld) = host.rsplit_once('.')?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && !matches!(
            tld,
            "localhost"
                | "local"
                | "internal"
                | "lan"
                | "home"
                | "arpa"
                | "invalid"
                | "test"
                | "example"
        )
        && host.split('.').all(|part| {
            !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        }))
    .then(|| url.into())
}

pub(crate) fn small_png(bytes: &[u8]) -> bool {
    // Check the PNG signature and the mandatory 13-byte IHDR before GPUI decodes it.
    bytes.len() as u64 <= ICON_LIMIT
        && bytes.len() >= 45
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        && bytes.ends_with(b"\0\0\0\0IEND\xae\x42\x60\x82")
        && bytes[16..24]
            .as_chunks::<4>()
            .0
            .iter()
            .all(|dimension| (1..=1024).contains(&u32::from_be_bytes(*dimension)))
}

pub fn fetch(item: &Listing) -> Result<Details> {
    fetch_with(item, http::bytes)
}

pub(super) struct Metadata {
    data: Value,
    files: [String; 2],
}

impl Metadata {
    pub(super) fn load(
        item: &Listing,
        mut get: impl FnMut(&str, u64) -> Result<Option<Vec<u8>>>,
    ) -> Result<Self> {
        let (publisher, name) = split(&item.id).context("Invalid extension ID")?;
        let version = &item.version;
        ensure!(is_version(version), "Invalid extension version");
        let url = format!("{API}/{publisher}/{name}/{version}");
        let bytes =
            get(&url, METADATA_LIMIT)?.context("This version is unavailable on Open VSX")?;
        let data: Value = serde_json::from_slice(&bytes).context("Invalid Open VSX metadata")?;
        let namespace = data["namespace"].as_str().unwrap_or_default();
        let extension = data["name"].as_str().unwrap_or_default();
        ensure!(
            namespace.eq_ignore_ascii_case(publisher)
                && extension.eq_ignore_ascii_case(name)
                && data["version"].as_str() == Some(version),
            "Open VSX returned a different extension or version"
        );

        let target = text(&data["targetPlatform"]).unwrap_or("universal");
        ensure!(
            crate::installed::valid(target),
            "Invalid Open VSX target platform"
        );
        let root = format!("{API}/{namespace}/{extension}");
        let files = [
            format!("{root}/{version}/file/"),
            format!("{root}/{target}/{version}/file/"),
        ];
        Ok(Self { data, files })
    }

    fn asset(
        &self,
        link: &str,
        limit: u64,
        mut get: impl FnMut(&str, u64) -> Result<Option<Vec<u8>>>,
    ) -> Result<Vec<u8>> {
        // Only this release's API files. http::bytes validates any CDN redirects.
        let url = Url::parse(link)?;
        let filename = self
            .files
            .iter()
            .find_map(|root| url.as_str().strip_prefix(root))
            .context("Unexpected Open VSX asset URL")?;
        let lower = filename.to_ascii_lowercase();
        ensure!(
            url.query().is_none()
                && url.fragment().is_none()
                && !filename.is_empty()
                && !filename.contains('/')
                && !lower.contains("%2f")
                && !lower.contains("%5c"),
            "Unexpected Open VSX asset URL"
        );
        get(url.as_str(), limit)?.context("Open VSX file unavailable")
    }

    pub(super) fn manifest(
        &self,
        get: impl FnMut(&str, u64) -> Result<Option<Vec<u8>>>,
    ) -> Result<Value> {
        let link = text(&self.data["files"]["manifest"]);
        let link = link.context("Open VSX has no manifest of this version")?;
        let bytes = self.asset(link, METADATA_LIMIT, get)?;
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        let manifest: Value = serde_json::from_slice(bytes).context("Invalid manifest")?;
        let same = |key: &str, own: &str| {
            let own = self.data[own].as_str().unwrap_or_default();
            let name = manifest[key].as_str();
            name.is_some_and(|name| name.eq_ignore_ascii_case(own))
        };
        ensure!(
            same("publisher", "namespace") && same("name", "name"),
            "Open VSX returned the manifest of another extension"
        );
        Ok(manifest)
    }

    pub(super) fn markdown(
        &self,
        key: &str,
        get: impl FnMut(&str, u64) -> Result<Option<Vec<u8>>>,
    ) -> Result<Option<String>> {
        let Some(link) = text(&self.data["files"][key]) else {
            return Ok(None);
        };
        let bytes = self.asset(link, MARKDOWN_LIMIT, get)?;
        ensure!(bytes.len() as u64 <= MARKDOWN_LIMIT, "Oversized {key}");
        let mut md = String::from_utf8(bytes).with_context(|| format!("{key} is not UTF-8"))?;
        ensure!(!md.contains('\0'), "{key} contains binary data");
        if md.starts_with('\u{feff}') {
            md.remove(0);
        }
        Ok((!md.trim().is_empty()).then_some(md))
    }
}

fn fetch_with(
    item: &Listing,
    mut get: impl FnMut(&str, u64) -> Result<Option<Vec<u8>>>,
) -> Result<Details> {
    let release = Metadata::load(item, &mut get)?;
    let data = &release.data;
    let readme = release.markdown("readme", &mut get);
    let (readme, readme_error) = match readme {
        Ok(text) => (text, None),
        Err(error) => (None, Some(error.to_string())),
    };
    let icon = text(&data["files"]["icon"])
        .filter(|link| link.to_ascii_lowercase().ends_with(".png"))
        .and_then(|link| release.asset(link, ICON_LIMIT, get).ok())
        .filter(|bytes| small_png(bytes));
    Ok(Details {
        readme,
        readme_error,
        icon,
        license: text(&data["license"]).map(str::to_owned),
        repository: text(&data["repository"]).and_then(https_link),
        dependencies: related_ids(&data["dependencies"]),
        members: related_ids(&data["bundledExtensions"]),
        categories: data["categories"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(text)
            .map(str::to_owned)
            .collect(),
        updated: text(&data["timestamp"]).map(str::to_owned),
        previews: data["allVersions"]["pre-release"].is_string(),
        rating: data["averageRating"]
            .as_f64()
            .filter(|r| (0.0..=5.0).contains(r)),
        engines: text(&data["engines"]["vscode"]).map(str::to_owned),
        pre_release: data["preRelease"].as_bool().unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const URL: &str = "https://open-vsx.org/api/pub/name/1.2.3";

    fn item() -> Listing {
        Listing {
            id: "pub.name".into(),
            version: "1.2.3".into(),
            display_name: "".into(),
            description: "".into(),
            downloads: 0,
            ..Default::default()
        }
    }

    #[test]
    fn uses_only_exact_version_and_bounded_first_party_assets() -> Result<()> {
        let details = fetch_with(&item(), |url, limit| {
            let data = match limit {
                METADATA_LIMIT => {
                    assert_eq!(url, URL);
                    serde_json::to_vec(&json!({
                        "namespace":"pub", "name":"name", "version":"1.2.3",
                        "repository":"https://github.com/pub/name.git", "engines":{"vscode":"^1.75.0"},
                        "averageRating":5, "categories":["Formatters"], "preRelease":true,
                        "dependencies":[{"namespace":"Sample","extension":"required"}],
                        "bundledExtensions":[
                            {"namespace":"sample","extension":"extra","url":"https://example.org/untrusted"},
                            {"namespace":"Sample","extension":"EXTRA"},
                            {"namespace":"../bad","extension":"extra"}
                        ],
                        "files":{"readme":format!("{URL}/file/readme.md"),"icon":format!("{URL}/file/icon.png"),
                          "changelog":format!("{URL}/file/CHANGELOG.md")}
                    }))?
                }
                MARKDOWN_LIMIT => {
                    assert_eq!(url, format!("{URL}/file/readme.md"));
                    "\u{feff}# Demo".as_bytes().to_vec()
                }
                ICON_LIMIT => {
                    assert_eq!(url, format!("{URL}/file/icon.png"));
                    TEST_PNG.to_vec()
                }
                _ => panic!("unexpected request"),
            };
            Ok(Some(data))
        })?;
        assert_eq!(details.readme.as_deref(), Some("# Demo"));
        assert_eq!(details.icon.as_deref(), Some(TEST_PNG));
        assert_eq!(details.rating, Some(5.));
        assert_eq!(details.categories, ["Formatters"]);
        assert_eq!(details.members, ["sample.extra"]);
        assert_eq!(details.dependencies, ["Sample.required"]);
        assert_eq!(details.engines.as_deref(), Some("^1.75.0"));
        assert!(details.pre_release && details.repository.is_some());
        Ok(())
    }

    #[test]
    fn rejects_wrong_identity_but_tolerates_missing_or_unsafe_assets() -> Result<()> {
        let load = |data: &Value| {
            fetch_with(&item(), |url, _| {
                assert_eq!(url, URL);
                Ok(Some(serde_json::to_vec(data)?))
            })
        };
        let mut data = json!({"namespace":"Pub","name":"Name","version":"1.2.3"});
        let details = load(&data)?;
        assert!(details.readme.is_none() && details.readme_error.is_none());
        assert!(details.categories.is_empty() && !details.pre_release);
        data["files"] =
            json!({"readme":"https://example.org/readme.md","icon":format!("{URL}/file/icon.svg")});
        let details = load(&data)?;
        assert!(details.readme_error.is_some() && details.icon.is_none());
        for key in ["namespace", "name", "version"] {
            let mut mismatch = data.clone();
            mismatch[key] = json!("different");
            assert!(load(&mismatch).is_err());
        }
        Ok(())
    }

    #[test]
    fn filters_unsafe_links_and_excessive_image_dimensions() {
        for url in [
            "file:///etc",
            "http://example.org",
            "https://name@github.com",
            "https://localhost",
            "https://127.0.0.1",
            "https://[::1]",
            "https://git.local",
        ] {
            assert!(https_link(url).is_none());
        }
        for (index, dimension) in [(16, 0_u32), (20, 1025)] {
            let mut bytes = TEST_PNG.to_vec();
            bytes[index..index + 4].copy_from_slice(&dimension.to_be_bytes());
            assert!(!small_png(&bytes));
        }
    }
}
