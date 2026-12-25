//! A window for another computer needs the extension that finds it, and a
//! virtual folder the one that provides it. Every folder has extensions of its
//! own, so a new one takes this extension from where the user has it already.
use super::*;
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashSet},
    time::SystemTime,
};

fn manifest(package: &Path) -> Option<Value> {
    let text = details::text(package, "package.json", details::MANIFEST_LIMIT).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

/// What starts an extension that knows such computers. One can lie behind
/// another, as in `box+a@ssh+b`.
pub fn finds(authority: &str) -> Vec<String> {
    let parts = authority.split('@').flat_map(|part| part.split("%40"));
    let kinds = parts.map(|part| part.split('+').next().unwrap_or_default());
    kinds
        .map(|kind| format!("onResolveRemoteAuthority:{kind}"))
        .collect()
}

/// What starts an extension that provides such folders.
pub fn provides(scheme: &str) -> Vec<String> {
    vec![format!("onFileSystem:{scheme}")]
}

/// Whether an extension starts for one of these.
fn reaches(manifest: &Value, wanted: &[String]) -> bool {
    let events = manifest["activationEvents"]
        .as_array()
        .into_iter()
        .flatten();
    let mut events = events.filter_map(Value::as_str);
    events.any(|event| wanted.iter().any(|wanted| wanted == event))
}

fn id(package: &Path) -> Option<String> {
    let id = package.file_stem()?.to_str()?;
    plan::identity(id).ok()
}

/// The folders with packages: of workspaces, of windows without a folder, of
/// all profiles and of extension profiles.
fn places(root: &Path) -> Vec<PathBuf> {
    let folders = |dir: &Path| {
        let items = fs::read_dir(dir).into_iter().flatten().flatten();
        items
            .filter(|item| item.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|item| item.path())
            .collect::<Vec<_>>()
    };
    let mut all = folders(root);
    all.extend(folders(&root.join("extension-profiles")));
    all
}

/// The packages of a folder that are on and reach the place, with those that
/// they depend on. `seen` spares copies of the same package.
fn found(
    dir: &Path,
    events: &[String],
    seen: &mut HashSet<(String, u64)>,
) -> Option<(SystemTime, Vec<PathBuf>)> {
    let off = enablement::read(dir).ok()?;
    let packages = list(dir).ok()?;
    let mut time = None;
    let mut wanted = BTreeSet::new();
    for package in &packages {
        let (Some(id), Ok(meta)) = (id(package), package.metadata()) else {
            continue;
        };
        if off.contains(&id) || !seen.insert((id.clone(), meta.len())) {
            continue;
        }
        if manifest(package).is_some_and(|manifest| reaches(&manifest, events)) {
            time = time.max(meta.modified().ok());
            wanted.insert(id);
        }
    }
    let mut open: Vec<_> = wanted.iter().cloned().collect();
    while let Some(next) = open.pop() {
        let package = packages
            .iter()
            .find(|package| id(package).as_ref() == Some(&next));
        let Some(support) = package.and_then(|package| support::Support::read(package).ok()) else {
            continue;
        };
        for need in support.needs {
            if wanted.insert(need.clone()) {
                open.push(need);
            }
        }
    }
    let mine = packages.into_iter();
    let mine = mine.filter(|package| id(package).is_some_and(|id| wanted.contains(&id)));
    Some((time?, mine.collect()))
}

/// Bring what one of these events starts into this folder, unless something
/// there does so already. `workspace` lies beside the folders of others.
pub fn bring(dir: &Path, workspace: &Path, events: &[String]) -> Result<Vec<String>> {
    let own = list(dir)?;
    if (own.iter().filter_map(|package| manifest(package)))
        .any(|manifest| reaches(&manifest, events))
    {
        return Ok(vec![]);
    }
    let root = workspace
        .parent()
        .context("Missing private profile directory")?;
    let mut seen = HashSet::new();
    let places = places(root).into_iter().filter(|place| place != dir);
    let all = places.filter_map(|place| found(&place, events, &mut seen));
    let Some((_, packages)) = all.max_by_key(|(time, _)| *time) else {
        return Ok(vec![]);
    };
    fs::create_dir_all(dir)?;
    let _lock = plan::lock(dir)?;
    let mut news = vec![];
    for package in packages {
        let name = package.file_name().context("Missing package name")?;
        let to = dir.join(name);
        if !to.exists() {
            everywhere::copy(&package, &to)?;
            news.extend(id(&package));
        }
    }
    Ok(news)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write as _;

    fn put(dir: &Path, name: &str, more: Value) {
        fs::create_dir_all(dir).unwrap();
        let mut manifest = json!({"publisher": "test", "name": name, "version": "1.0.0",
            "engines": {"vscode": "*"}, "main": "main.js"});
        let all = manifest.as_object_mut().unwrap();
        all.extend(more.as_object().unwrap().clone());
        let file = File::create(dir.join(format!("test.{name}.vsix"))).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("extension/package.json", options).unwrap();
        zip.write_all(manifest.to_string().as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn a_new_folder_takes_what_finds_its_computer() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let (one, new) = (root.join("empty-window"), root.join("new"));
        let finds = |prefix: &str| {
            json!({"activationEvents": [format!("onResolveRemoteAuthority:{prefix}")],
            "extensionDependencies": ["Test.helper"]})
        };
        put(&one, "ssh", finds("ssh-remote"));
        put(&one, "helper", json!({}));
        put(&one, "other", json!({"activationEvents": ["*"]}));
        assert!(bring(&new, &new, &super::finds("wsl+box"))?.is_empty() && !new.exists());
        let ssh = &super::finds("ssh-remote+box")[..];
        let mut ids = bring(&new, &new, ssh)?;
        ids.sort();
        assert_eq!(ids, ["test.helper", "test.ssh"]);
        assert_eq!(list(&new)?.len(), 2);
        assert!(bring(&new, &new, ssh)?.is_empty());

        // What the user has turned off doesn't come along.
        let third = root.join("third");
        for dir in [&one, &new] {
            enablement::change(dir, &Default::default(), "test.ssh", false)?;
        }
        assert!(bring(&third, &third, ssh)?.is_empty());
        let profile = root.join("extension-profiles").join("some");
        put(&profile, "ssh", finds("ssh-remote"));
        let behind = super::finds("box+a@ssh-remote+box");
        assert_eq!(bring(&third, &third, &behind)?, ["test.ssh"]);

        put(
            &one,
            "memory",
            json!({"activationEvents": ["onFileSystem:memfs"]}),
        );
        assert!(bring(&third, &third, &provides("zip"))?.is_empty());
        assert_eq!(bring(&third, &third, &provides("memfs"))?, ["test.memory"]);
        Ok(())
    }
}
