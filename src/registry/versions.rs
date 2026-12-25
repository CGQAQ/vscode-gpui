//! Open VSX v2 returns release metadata in pages. Do not trust or retain
//! the download URLs in the catalogue. Re-resolve the exact chosen artifact.
use super::*;
use semver::Version;
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Deserialize)]
pub(super) struct Engines {
    vscode: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Batch {
    offset: usize,
    total_size: usize,
    extensions: Vec<Candidate>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    namespace: String,
    name: String,
    version: String,
    target_platform: String,
    engines: Option<Engines>,
    #[serde(default)]
    pre_release: bool,
    deprecated: Option<bool>,
    downloadable: Option<bool>,
    timestamp: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub version: Version,
    pub target: &'static str,
    pub pre_release: bool,
    /// When it was published, in seconds since 1970.
    pub published: Option<i64>,
}

impl Choice {
    fn resolve(
        &self,
        item: &Listing,
        fetch: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
    ) -> Result<Release> {
        ensure!(
            self.version.to_string() == item.version,
            "Selection changed"
        );
        let release = resolve_for(item, [self.target], fetch)?;
        ensure!(
            release.entry.pre_release == self.pre_release && compatible(release.engines.as_ref()),
            "The Open VSX release changed or requires a different editor version. Select the version again."
        );
        Ok(release)
    }

    pub fn download(&self, item: &Listing, dir: &Path) -> Result<(installed::Staged, String)> {
        // The user can have chosen it from the list for another computer.
        let own = self.target == platform() || (self.target == "universal" && is_own_system());
        if !own {
            let found = exact(&item.id, &self.version)?.with_context(|| {
                format!(
                    "Open VSX has no {} {} for {}",
                    item.id,
                    self.version,
                    platform()
                )
            })?;
            return found.download_own(item, dir);
        }
        self.download_own(item, dir)
    }

    fn download_own(&self, item: &Listing, dir: &Path) -> Result<(installed::Staged, String)> {
        let release = self.resolve(item, |url| http::bytes(url, METADATA_LIMIT))?;
        download_release(item, dir, release)
    }
}

impl Choice {
    /// Why `extensions.allowed` keeps this version out.
    pub fn refusal(&self, id: &str) -> Option<String> {
        let version = self.version.to_string();
        let mut label = installed::allowed::Label::default();
        label.listed(self.target, self.pre_release);
        let own = installed::allowed::Candidate::new(id, &version, &label);
        policy::current().allowed.refusal(own)
    }

    pub fn is_preview(&self) -> bool {
        self.pre_release || !self.version.pre.is_empty()
    }

    fn listing(&self, id: &str) -> Listing {
        Listing {
            id: id.to_owned(),
            version: self.version.to_string(),
            ..Default::default()
        }
    }

    /// The same for an extension of which only the ID is known.
    pub fn fetch(&self, id: &str, dir: &Path) -> Result<(installed::Staged, String)> {
        self.download(&self.listing(id), dir)
    }

    /// Whether the registry has a signature for it. This doesn't check it.
    pub fn is_signed(&self, id: &str) -> Result<bool> {
        let release = self.resolve(&self.listing(id), |url| http::bytes(url, METADATA_LIMIT))?;
        Ok(release.files.signature.is_some() && release.files.public_key.is_some())
    }
}

// Updates follow stable releases, unless the user switched an extension to
// its pre-releases. Any compatible version can be chosen in the picker.
pub fn update(
    id: &str,
    current: &Version,
    previews: bool,
    dir: &Path,
) -> Result<Option<(installed::Staged, String)>> {
    let fetch = |url: &str| http::bytes(url, METADATA_LIMIT);
    let found = look(id, current, previews, fetch)?.0;
    found.map(|choice| choice.fetch(id, dir)).transpose()
}

/// The newest version for this editor, whatever is installed.
pub fn latest(id: &str, previews: bool) -> Result<Option<Choice>> {
    let fetch = |url: &str| http::bytes(url, METADATA_LIMIT);
    let allowed = &policy::current().allowed;
    allowed.check(installed::allowed::Candidate::any(id))?;
    // Every other version is newer than the lowest one.
    let lowest = Version::parse("0.0.0-0")?;
    Ok(look(id, &lowest, previews, fetch)?.0)
}

/// One version, if this editor can use it.
pub fn exact(id: &str, version: &Version) -> Result<Option<Choice>> {
    let found = exact_with(id, version, |url| http::bytes(url, METADATA_LIMIT))?;
    if let Some(reason) = found.as_ref().and_then(|choice| choice.refusal(id)) {
        bail!("{id} cannot be installed because {reason}.");
    }
    Ok(found)
}

fn exact_with(
    id: &str,
    version: &Version,
    mut fetch: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<Option<Choice>> {
    let mut catalog = Catalog::new();
    for _ in 0..16 {
        catalog.load_with(id, &mut fetch)?;
        let found = catalog.items.iter().find(|own| own.version == *version);
        if found.is_some() || !catalog.more() {
            return Ok(found.cloned());
        }
    }
    bail!("Too many versions of {id}. Choose this one on its page.")
}

/// What the registry says about an extension that is installed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct News {
    /// The version that an update would install.
    pub update: Option<Choice>,
    pub deprecated: bool,
    /// Whether there is a pre-release among the newest versions.
    pub previews: bool,
    /// Whether the registry has any version of it for this computer.
    pub known: bool,
}

/// Look for a newer version without downloading it.
pub fn newest(id: &str, current: &Version, previews: bool) -> Result<News> {
    let fetch = |url: &str| http::bytes(url, METADATA_LIMIT);
    let (update, news) = look(id, current, previews, fetch)?;
    Ok(News { update, ..news })
}

/// The newest release after this version, and what else the registry says.
fn look(
    id: &str,
    current: &Version,
    previews: bool,
    mut fetch: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<(Option<Choice>, News)> {
    // The registry lists the most recent releases first. Search each
    // platform independently so a run of native previews cannot hide
    // a newer stable native build behind an old universal package.
    let mut best: Option<Choice> = None;
    let mut news = News::default();
    let allowed = &policy::current().allowed;
    // Then nobody has to look at the older ones.
    let none = (allowed.refusal(installed::allowed::Candidate::any(id))).is_some();
    for (target, offset) in Catalog::new().next {
        let mut releases = Catalog {
            items: Vec::new(),
            next: vec![(target, offset)],
            deprecated: false,
            known: false,
        };
        for page in 0..16 {
            releases.load_with(id, &mut fetch)?;
            news.deprecated |= releases.deprecated;
            news.known |= releases.known;
            news.previews |= releases.items.iter().any(Choice::is_preview);
            let mut fits = releases.items.iter();
            if none {
                break;
            }
            let fits = fits
                .find(|choice| (previews || !choice.is_preview()) && choice.refusal(id).is_none());
            if let Some(choice) = fits {
                if choice.version.cmp_precedence(current).is_gt()
                    && best
                        .as_ref()
                        .is_none_or(|item| choice.version.cmp_precedence(&item.version).is_gt())
                {
                    best = Some(choice.clone());
                }
                break;
            }
            if !releases.more() {
                break;
            }
            ensure!(
                page < 15,
                "Too many preview or incompatible releases of {id}. Check this extension separately."
            );
            releases.items.clear();
        }
    }
    Ok((best, news))
}

pub struct Catalog {
    pub items: Vec<Choice>,
    // Each target has its own result count. Offset tracks raw server
    // entries, even when some releases fail compatibility checks.
    next: Vec<(&'static str, usize)>,
    pub deprecated: bool,
    /// Whether the registry has any version for this computer.
    known: bool,
}

impl Catalog {
    pub fn new() -> Self {
        let mut next = vec![(platform(), 0)];
        if platform() != "universal" {
            next.push(("universal", 0));
        }
        Self {
            items: Vec::new(),
            next,
            deprecated: false,
            known: false,
        }
    }

    pub fn more(&self) -> bool {
        !self.next.is_empty()
    }

    pub fn load(&mut self, id: &str) -> Result<()> {
        self.load_with(id, |url| http::bytes(url, METADATA_LIMIT))
    }

    fn load_with(
        &mut self,
        id: &str,
        mut fetch: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
    ) -> Result<()> {
        let (publisher, name) = split(id).context("Invalid extension ID")?;
        let mut items = BTreeMap::new();
        let mut next = Vec::new();
        for &(target, offset) in &self.next {
            let mut url = Url::parse(&format!("{API}/v2/-/query"))?;
            url.query_pairs_mut()
                .append_pair("extensionId", id)
                .append_pair("includeAllVersions", "true")
                .append_pair("targetPlatform", target)
                .append_pair("size", "100")
                .append_pair("offset", &offset.to_string());
            let Some(bytes) = fetch(url.as_str())? else {
                continue;
            };
            let batch: Batch =
                serde_json::from_slice(&bytes).context("Invalid Open VSX version list")?;
            ensure!(batch.offset == offset, "Unexpected Open VSX version page");
            let end = offset.saturating_add(batch.extensions.len());
            self.known |= batch.total_size > 0;
            if end > offset && end < batch.total_size {
                next.push((target, end));
            }
            for entry in batch.extensions {
                ensure!(
                    entry.namespace.eq_ignore_ascii_case(publisher)
                        && entry.name.eq_ignore_ascii_case(name),
                    "Open VSX returned a different extension"
                );
                self.deprecated |= entry.deprecated == Some(true);
                if entry.target_platform != target
                    || entry.deprecated == Some(true)
                    || entry.downloadable == Some(false)
                    || !is_version(&entry.version)
                    || !compatible(entry.engines.as_ref())
                {
                    continue;
                }
                let Ok(version) = Version::parse(&entry.version) else {
                    continue;
                };
                // Prefer the native release whenever the same version exists
                // on both endpoints, even across different result pages.
                let published = entry.timestamp.as_deref().and_then(|text| {
                    let date = text.parse::<jiff::Timestamp>().ok()?;
                    Some(date.as_second())
                });
                items.entry(version.clone()).or_insert(Choice {
                    version,
                    target,
                    pre_release: entry.pre_release,
                    published,
                });
            }
        }
        for item in self.items.drain(..) {
            if item.target != "universal" {
                items.insert(item.version.clone(), item);
            } else {
                items.entry(item.version.clone()).or_insert(item);
            }
        }
        self.items = items.into_values().rev().collect();
        self.next = next;
        Ok(())
    }
}

/// The version of VS Code that extensions see.
pub(crate) fn editor() -> &'static Version {
    static HOST: OnceLock<Version> = OnceLock::new();
    HOST.get_or_init(|| {
        let pin = include_str!("../../host/code-oss.mjs")
            .lines()
            .find_map(|line| line.strip_prefix("export const version = '"))
            .and_then(|line| line.strip_suffix("';"))
            .expect("Missing Code - OSS version pin");
        Version::parse(pin).expect("Invalid Code - OSS version pin")
    })
}

// Mirror Code - OSS extensionValidator.isEngineValid as called by the
// extension host (without a product date). These are not npm ranges.
// The host still validates the actual VSIX manifest before publication.
fn compatible(engines: Option<&Engines>) -> bool {
    engines.and_then(|e| e.vscode.as_deref()).is_some_and(fits)
}

/// Whether this editor can run an extension that is made for these versions.
pub(crate) fn fits(engine: &str) -> bool {
    if engine == "*" {
        return true;
    }
    let host = editor();
    let requirement = engine.trim();
    let minimum = requirement.starts_with(">=");
    let caret = requirement.starts_with('^');
    let value = requirement
        .strip_prefix(">=")
        .or_else(|| requirement.strip_prefix('^'))
        .unwrap_or(requirement);
    let version = value.split('-').next().unwrap_or_default();
    let mut pieces = version.split('.');
    let mut base = [0u64; 3];
    let mut exact = [true; 3];
    for i in 0..3 {
        match pieces.next() {
            Some("x") => exact[i] = false,
            Some(text) if text.bytes().all(|b| b.is_ascii_digit()) => {
                let Ok(number) = text.parse() else {
                    return false;
                };
                base[i] = number;
            }
            _ => return false,
        }
    }
    if pieces.next().is_some() || !exact[0] || (base[0] == 0 && !exact[1]) {
        return false;
    }
    let current = [host.major, host.minor, host.patch];
    if minimum {
        return current >= base;
    }
    if caret {
        if base[0] != 0 {
            exact[1] = false;
        }
        exact[2] = false;
    }
    if host.major == 1 && base[0] == 0 && !exact[2] {
        return true;
    }
    for i in 0..3 {
        if current[i] != base[i] {
            return current[i] > base[i] && !exact[i];
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn find_update(
        id: &str,
        current: &Version,
        fetch: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
    ) -> Result<Option<Choice>> {
        look(id, current, false, fetch).map(|found| found.0)
    }

    fn entry(version: &str, platform: &str) -> Value {
        json!({
            "namespace": "Pub", "name": "Tool", "version": version,
            "targetPlatform": platform, "engines":{"vscode":"^1.80.0"},
            "files":{"download":"https://untrusted.invalid/demo","sha256":"hash"}
        })
    }

    #[test]
    fn stable_updates_skip_incompatible_previews_and_use_native_tie_breaking() -> Result<()> {
        let fetch = |url: &str| {
            let url = Url::parse(url)?;
            let params = url.query_pairs().collect::<BTreeMap<_, _>>();
            let target = params["targetPlatform"].as_ref();
            let batch = if params["offset"] == "0" {
                let mut preview = entry("6.0.0", target);
                preview["preRelease"] = json!(true);
                let mut future = entry("5.0.0", target);
                future["engines"]["vscode"] = json!("^2.0.0");
                json!({"offset":0,"totalSize":4,"extensions":[preview,future,entry("4.0.0-beta.1",target)]})
            } else {
                assert_eq!(params["offset"], "3");
                json!({"offset":3,"totalSize":4,"extensions":[entry("3.0.0",target)]})
            };
            Ok(Some(serde_json::to_vec(&batch)?))
        };
        let choice = find_update("pub.tool", &Version::parse("2.0.0")?, fetch)?.unwrap();
        assert_eq!(choice.version.to_string(), "3.0.0");
        assert_eq!(choice.target, platform());
        for version in ["3.0.0", "3.0.0+local", "4.0.0-pre.1"] {
            assert!(find_update("pub.tool", &Version::parse(version)?, fetch)?.is_none());
        }
        let old = Version::parse("1.0.0")?;
        assert!(find_update("pub.tool", &old, |_| Ok(None))?.is_none());
        let (update, news) = look("pub.tool", &old, false, |url| {
            let native = !url.contains("targetPlatform=universal");
            let mut entry = entry("2.0.0", if native { platform() } else { "universal" });
            entry["deprecated"] = json!(true);
            let batch = json!({"offset":0,"totalSize":1,"extensions":[entry]});
            Ok(Some(serde_json::to_vec(&batch)?))
        })?;
        assert!(update.is_none() && news.deprecated && !news.previews);
        // Somebody who wants pre-releases gets the newest one that fits.
        let (update, news) = look("pub.tool", &old, true, fetch)?;
        assert_eq!(update.unwrap().version.to_string(), "6.0.0");
        assert!(news.previews && !news.deprecated);
        // The newest one that the user's list has.
        policy::tests::choose(json!({"extensions.allowed": {"pub.tool": ["6.0.0", "2.0.0"]}}));
        assert!(look("pub.tool", &old, false, fetch)?.0.is_none());
        let update = look("pub.tool", &old, true, fetch)?.0.unwrap();
        assert_eq!(update.version.to_string(), "6.0.0");
        policy::tests::choose(json!({"extensions.allowed": {"pub": "stable"}}));
        let (update, news) = look("pub.tool", &old, true, fetch)?;
        assert_eq!(update.unwrap().version.to_string(), "3.0.0");
        assert!(news.previews);
        policy::tests::choose(json!({"extensions.allowed": {"other": true}}));
        assert!(look("pub.tool", &old, true, fetch)?.0.is_none());
        policy::tests::choose(json!({}));
        let dated = look("pub.tool", &old, false, |url| {
            let mut entry = entry("2.0.0", "universal");
            entry["timestamp"] = json!("2026-01-02T03:04:05.678Z");
            let found = url.contains("targetPlatform=universal");
            let batch = json!({"offset":0,"totalSize":1,"extensions":[entry]});
            Ok(found.then(|| serde_json::to_vec(&batch).unwrap()))
        })?;
        assert_eq!(dated.0.unwrap().published, Some(1_767_323_045));
        assert!(find_update("pub.tool", &old, |_| anyhow::bail!("connection lost")).is_err());
        Ok(())
    }

    #[test]
    fn one_version_can_be_on_a_later_page() -> Result<()> {
        let fetch = |url: &str| {
            let last = url.contains("offset=1");
            let target = match url.contains("targetPlatform=universal") {
                true => "universal",
                false => platform(),
            };
            let list = match last {
                true => vec![entry("1.0.0", target)],
                false => vec![entry("2.0.0", target)],
            };
            let batch = json!({"offset":last as u8, "totalSize":2, "extensions":list});
            Ok(Some(serde_json::to_vec(&batch)?))
        };
        let find = |version: &str| exact_with("pub.tool", &Version::parse(version)?, fetch);
        for version in ["2.0.0", "1.0.0"] {
            let found = find(version)?.unwrap();
            assert_eq!(found.version.to_string(), version);
            assert_eq!(found.target, platform());
        }
        assert!(find("3.0.0")?.is_none());
        Ok(())
    }

    #[test]
    #[ignore = "uses the public Open VSX registry"]
    fn live_open_vsx_versions() -> Result<()> {
        let id = "llvm-vs-code-extensions.vscode-clangd";
        let mut catalog = Catalog::new();
        catalog.load(id)?;
        ensure!(
            catalog.items.len() >= 2,
            "Expected multiple compatible clangd versions"
        );
        let choice = &catalog.items[1];
        let item = Listing {
            id: id.into(),
            version: choice.version.to_string(),
            display_name: String::new(),
            description: String::new(),
            downloads: 0,
            ..Default::default()
        };
        let dir = tempfile::tempdir()?;
        let (staged, verification) = choice.download(&item, dir.path())?;
        assert_eq!(staged.version, item.version);
        assert!(installed::list(dir.path())?.is_empty());
        println!(
            "{id} {} selected from {} versions. {verification}",
            staged.version,
            catalog.items.len()
        );
        Ok(())
    }

    #[test]
    fn pinned_code_oss_engine_syntax_and_bounds() {
        for requirement in [
            "*",
            ">=1.99.0",
            "1.x.x",
            "1.150.x",
            "1.150.0",
            "^1.0.0",
            "^0.9.0",
            "0.1.x",
            "^1.150.0-20260101",
        ] {
            assert!(
                compatible(Some(&Engines {
                    vscode: Some(requirement.into())
                })),
                "{requirement}"
            );
        }
        for requirement in [
            "",
            "x.x.x",
            "0.x.x",
            "^1.151.0",
            "^1.150.1",
            "1.100.0",
            "0.10.0",
            "2.0.0",
            ">=1.151.x",
            "~1.0.0",
            "^1.0.0 || ^2.0.0",
        ] {
            assert!(
                !compatible(Some(&Engines {
                    vscode: Some(requirement.into())
                })),
                "{requirement}"
            );
        }
        assert!(!compatible(None));
    }

    #[test]
    fn versions_page_per_target_and_prefer_native_after_filtering() -> Result<()> {
        let native = "darwin-arm64";
        let mut catalog = Catalog {
            next: vec![(native, 0), ("universal", 0)],
            items: vec![],
            deprecated: false,
            known: false,
        };
        catalog.load_with("pub.tool", |url| {
            let url = Url::parse(url)?;
            assert_eq!(url.path(), "/api/v2/-/query");
            let params = url.query_pairs().collect::<BTreeMap<_,_>>();
            assert_eq!(params["extensionId"], "pub.tool");
            assert_eq!(params["includeAllVersions"], "true");
            assert_eq!(params["offset"], "0");
            let page = if params["targetPlatform"] == native {
                let mut future = entry("5.0.0", native);
                future["engines"]["vscode"] = json!("^2.0.0");
                let mut disabled = entry("6.0.0", native);
                disabled["downloadable"] = json!(false);
                let mut retired = entry("7.0.0", native);
                retired["deprecated"] = json!(true);
                let mut beta = entry("2.0.0", native);
                beta["preRelease"] = json!(true);
                json!({"totalSize":8,"offset":0,"extensions":[
                    future, disabled, retired, beta, entry("1.10.0",native),
                    entry("3.0.0","win32-arm64"),entry("../path",native)
                ]})
            } else {
                json!({"totalSize":3,"offset":0,"extensions":[
                    entry("1.9.0","universal"),entry("1.10.0","universal"),entry("1.5.0","universal")
                ]})
            };
            Ok(Some(serde_json::to_vec(&page)?))
        })?;
        assert_eq!(catalog.next, [(native, 7)]);
        assert!(catalog.items[0].pre_release);
        assert_eq!(
            catalog
                .items
                .iter()
                .map(|c| c.version.to_string())
                .collect::<Vec<_>>(),
            ["2.0.0", "1.10.0", "1.9.0", "1.5.0"]
        );
        assert_eq!(catalog.items[1].target, native);
        assert_eq!(catalog.items[2].target, "universal");
        catalog.load_with("pub.tool", |url| {
            assert!(url.ends_with("&offset=7"));
            Ok(Some(serde_json::to_vec(
                &json!({"totalSize":8,"offset":7,"extensions":[entry("1.9.0", native)]}),
            )?))
        })?;
        assert!(!catalog.more());
        assert_eq!(catalog.items[2].target, native);
        assert_eq!(catalog.items.len(), 4);
        Ok(())
    }

    #[test]
    fn no_cross_extension_results_or_repeated_pages() {
        let mut catalog = Catalog::new();
        for batch in [
            json!({"totalSize":1,"offset":0,"extensions":[entry("1.0.0","universal")]}),
            json!({"totalSize":13,"offset":12,"extensions":[]}),
        ] {
            assert!(
                catalog
                    .load_with("pub.other", |_| Ok(Some(serde_json::to_vec(&batch)?)))
                    .is_err()
            );
        }
        assert!(catalog.load_with("bad./escape", |_| panic!()).is_err());
    }

    #[test]
    fn exact_choice_is_resolved_again_without_target_or_channel_substitution() -> Result<()> {
        let choice = Choice {
            version: Version::parse("1.9.0")?,
            target: "universal",
            pre_release: false,
            published: None,
        };
        let release = entry("1.9.0", "universal");
        let item = serde_json::from_value::<Entry>(release.clone())?
            .listing()
            .unwrap();
        choice.resolve(&item, |url| {
            assert_eq!(url, "https://open-vsx.org/api/Pub/Tool/universal/1.9.0");
            Ok(Some(serde_json::to_vec(&release)?))
        })?;
        for (field, value) in [
            ("targetPlatform", json!("darwin-arm64")),
            ("version", json!("1.9.1")),
            ("preRelease", json!(true)),
            ("engines", json!({"vscode":"^2.0.0"})),
        ] {
            let mut changed = release.clone();
            changed[field] = value;
            assert!(
                choice
                    .resolve(&item, |_| Ok(Some(serde_json::to_vec(&changed)?)))
                    .is_err()
            );
        }
        assert!(choice.resolve(&item, |_| Ok(None)).is_err());
        Ok(())
    }
}
