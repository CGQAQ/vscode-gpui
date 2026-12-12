//! Reading suggestions from disk never initiates a registry lookup.
use crate::{
    jsonc, registry,
    workspace::{Project, operations},
};
use serde_json::Value;
use std::{collections::HashSet, io::Read, path::Path};

const MAX_FOLDERS: usize = 128;
const MAX_FOLDER_BYTES: u64 = 128 * 1024;
const MAX_WORKSPACE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_IDS: usize = 4096;

fn read(root: &Path, path: &Path, limit: u64) -> Option<Value> {
    let file = operations::open_config(root, path).ok()?;
    if file.metadata().ok()?.len() > limit {
        return None;
    }
    let mut text = String::new();
    if file.take(limit + 1).read_to_string(&mut text).ok()? as u64 > limit {
        return None;
    }
    jsonc::jsonc(&text).ok()
}

fn ids<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = String> + 'a {
    value[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|id| id.len() <= 200 && registry::split(id).is_some())
        .map(str::to_ascii_lowercase)
}

pub(super) fn load(project: &Project) -> Vec<String> {
    let saved = project.file.as_deref().and_then(|path| {
        let mut data = read(path.parent()?, path, MAX_WORKSPACE_BYTES)?;
        Some(data.get_mut("extensions")?.take())
    });
    let folders = project
        .folders
        .iter()
        .take(MAX_FOLDERS)
        .filter_map(|folder| {
            read(
                &folder.path,
                &folder.path.join(".vscode/extensions.json"),
                MAX_FOLDER_BYTES,
            )
        });
    let mut seen = HashSet::new();
    let mut unwanted = HashSet::new();
    let mut recommendations = Vec::new();
    for source in saved.into_iter().chain(folders) {
        // A later folder can veto a recommendation from an earlier source.
        for id in ids(&source, "unwantedRecommendations") {
            unwanted.insert(id);
            if unwanted.len() > MAX_IDS {
                return Vec::new();
            }
        }
        for id in ids(&source, "recommendations") {
            if seen.len() < MAX_IDS && seen.insert(id.clone()) {
                recommendations.push(id);
            }
        }
    }
    recommendations.retain(|id| !unwanted.contains(id));
    recommendations
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;
    use std::fs;

    #[test]
    fn saved_and_folder_recommendations_preserve_order_and_apply_global_exclusions() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let file = root.join("example.code-workspace");
        fs::write(
            &file,
            r#"{
            "folders": [{"path":"a"},{"path":"b"}],
            "extensions": {
                "recommendations": ["Local.First", "local.skipped", "other.second"],
                "unwantedRecommendations": ["local.UNWANTED"]
            }
        }"#,
        )?;
        fs::create_dir_all(root.join("a/.vscode"))?;
        fs::create_dir_all(root.join("b/.vscode"))?;
        fs::write(
            root.join("a/.vscode/extensions.json"),
            r#"{
            // Invalid entries do not hide valid siblings.
            "recommendations": [null, " LOCAL.first ", "Local.unwanted", "http://host/file", "x.y.z", "Good.ext", "@id:a.b", "../out",],
        }"#,
        )?;
        fs::write(
            root.join("b/.vscode/extensions.json"),
            r#"{
            "recommendations": ["GOOD.EXT","other.last"],
            "unwantedRecommendations": ["LOCAL.skipped", "other.second"]
        }"#,
        )?;
        assert_eq!(
            load(&Project::open(vec![file])?),
            ["local.first", "good.ext", "other.last"]
        );
        assert_eq!(
            load(&Project::open(vec![root.join("a"), root.join("b")])?),
            ["local.first", "local.unwanted", "good.ext", "other.last"]
        );
        Ok(())
    }

    #[test]
    fn bad_sources_are_skipped_and_next_read_picks_up_changes() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let project = Project::open(vec![root.to_owned()])?;
        let folder = root.join(".vscode");
        fs::create_dir_all(&folder)?;
        let file = folder.join("extensions.json");
        let good = r#"{"recommendations":["local.works"]}"#;
        for content in [
            "{bad",
            r#"{"recommendations":"wrong.type"}"#,
            &format!("{good}{}", " ".repeat(MAX_FOLDER_BYTES as usize)),
        ] {
            fs::write(&file, content)?;
            assert!(load(&project).is_empty());
        }
        fs::write(&file, good)?;
        assert_eq!(load(&project), ["local.works"]);
        Ok(())
    }

    #[test]
    fn excess_exclusions_cannot_leak_an_unwanted_recommendation() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join(".vscode");
        fs::create_dir_all(&folder)?;
        let unwanted = (0..=MAX_IDS)
            .map(|i| format!("local.ext{i}"))
            .collect::<Vec<_>>();
        fs::write(
            folder.join("extensions.json"),
            serde_json::to_vec(&serde_json::json!({
                "recommendations": [unwanted.last()],
                "unwantedRecommendations": unwanted
            }))?,
        )?;
        assert!(load(&Project::open(vec![tmp.path().to_owned()])?).is_empty());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn ignores_linked_parent_or_leaf() -> Result<()> {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        for dir in ["a", "b/.vscode", "outside"] {
            fs::create_dir_all(root.join(dir))?;
        }
        let outside = root.join("outside");
        let file = outside.join("extensions.json");
        fs::write(&file, r#"{"recommendations":["outside.ext"]}"#)?;
        symlink(outside, root.join("a/.vscode"))?;
        symlink(file, root.join("b/.vscode/extensions.json"))?;
        assert!(load(&Project::open(vec![root.join("a"), root.join("b")])?).is_empty());
        Ok(())
    }
}
