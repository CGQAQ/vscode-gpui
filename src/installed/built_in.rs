//! The extensions that come with the editor. Others can need them, and nobody
//! has to install them.
use super::*;
use std::{collections::BTreeMap, sync::OnceLock};

/// Folders of the extension host with one extension, or with several.
const SINGLE: [&str; 4] = ["git", "emmet", "markdown", "typescript"];
const SEVERAL: [&str; 3] = ["notebooks", "extensions", "../builtin"];

fn read(dist: &Path) -> BTreeMap<String, String> {
    let several = SEVERAL
        .iter()
        .filter_map(|name| fs::read_dir(dist.join(name)).ok());
    let several = several
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()));
    let all = SINGLE.iter().map(|name| dist.join(name)).chain(several);
    let known = all.filter_map(|dir| {
        let text = fs::read_to_string(dir.join("package.json")).ok()?;
        let manifest: serde_json::Value = serde_json::from_str(&text).ok()?;
        let field = |name: &str| manifest[name].as_str();
        let id = format!("{}.{}", field("publisher")?, field("name")?);
        Some((id.to_ascii_lowercase(), field("version")?.to_owned()))
    });
    known.collect()
}

/// The version of an extension that the editor brings along.
pub fn version(id: &str) -> Option<&'static str> {
    static KNOWN: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| {
        crate::host::dist()
            .map(|dir| read(&dir))
            .unwrap_or_default()
    });
    known.get(&id.to_ascii_lowercase()).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_lie_alone_or_together() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dist = temp.path().join("dist");
        for (dir, name) in [
            ("dist/git", "git"),
            ("dist/extensions/npm", "NPM"),
            ("builtin/css", "css"),
        ] {
            let dir = temp.path().join(dir);
            fs::create_dir_all(&dir)?;
            let text = format!(r#"{{"publisher":"vscode","name":"{name}","version":"10.0.0"}}"#);
            fs::write(dir.join("package.json"), text)?;
        }
        fs::create_dir_all(dist.join("extensions/broken"))?;
        let known = read(&dist);
        assert!(known.keys().eq(["vscode.css", "vscode.git", "vscode.npm"]));
        assert_eq!(known["vscode.git"], "10.0.0");
        assert!(read(temp.path()).is_empty());
        Ok(())
    }
}
