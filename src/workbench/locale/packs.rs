//! Language packs: extensions with the texts of the app in other languages.
use crate::installed::details;
use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

/// The packs of VS Code have about two megabytes.
const TEXTS: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    /// The language, as in `pt-br`.
    pub locale: String,
    /// The language in its own words, or else in English.
    pub name: String,
    /// The extension with it.
    pub id: String,
    package: PathBuf,
    /// The file with the texts of the app, and the one with those for Git.
    texts: String,
    git: Option<String>,
}

/// `de_AT.UTF-8` and `de-AT` are the same language.
pub fn tag(text: &str) -> Option<String> {
    let text = text.split(['.', '@']).next()?.trim().replace('_', "-");
    let mut parts = text.split('-');
    let first = parts.next()?;
    let fits = matches!(first.len(), 2 | 3) && first.chars().all(|c| c.is_ascii_alphabetic());
    let rest = parts
        .all(|part| matches!(part.len(), 1..=8) && part.chars().all(|c| c.is_ascii_alphanumeric()));
    (fits && rest).then(|| text.to_ascii_lowercase())
}

/// The language itself, and then the ones that it is a kind of.
fn kinds(locale: &str) -> impl Iterator<Item = String> {
    let chinese = match locale {
        "zh-hans" | "zh-sg" | "zh-hans-cn" => Some("zh-cn"),
        "zh-hant" | "zh-hk" | "zh-mo" | "zh-hant-tw" => Some("zh-tw"),
        _ => None,
    };
    let own = std::iter::successors(Some(locale), |tag| Some(tag.rsplit_once('-')?.0));
    let all: Vec<_> = own.chain(chinese).map(str::to_owned).collect();
    all.into_iter()
}

/// The pack that has the texts for a language.
pub fn best<'a>(packs: &'a [Pack], locale: &str) -> Option<&'a Pack> {
    kinds(locale).find_map(|kind| packs.iter().find(|pack| pack.locale == kind))
}

fn inside(path: &str) -> Option<&str> {
    let path = path.strip_prefix("./").unwrap_or(path);
    let plain = !path.contains(['\\', ':', '\0'])
        && (path.split('/')).all(|part| !matches!(part.trim_end_matches([' ', '.']), ""));
    plain.then_some(path)
}

fn read(package: &Path) -> Result<Vec<Pack>> {
    let raw = details::text(package, "package.json", details::MANIFEST_LIMIT)?;
    if !raw.contains("\"localizations\"") {
        return Ok(vec![]);
    }
    let manifest: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    let part = |name: &str| manifest[name].as_str().context("Invalid manifest");
    let id = format!("{}.{}", part("publisher")?, part("name")?);
    let languages = manifest["contributes"]["localizations"].as_array();
    let packs = languages.into_iter().flatten().filter_map(|language| {
        let locale = tag(language["languageId"].as_str()?)?;
        let own = language["localizedLanguageName"].as_str();
        let name = own.or(language["languageName"].as_str());
        let name = name.filter(|name| !name.trim().is_empty());
        let parts = language["translations"].as_array()?;
        let file = |id: &str| {
            let part = parts.iter().find(|part| part["id"] == id)?;
            Some(inside(part["path"].as_str()?)?.to_owned())
        };
        Some(Pack {
            name: name.unwrap_or(&locale).to_owned(),
            id: id.clone(),
            package: package.to_owned(),
            texts: file("vscode")?,
            git: file(super::settings::GIT),
            locale,
        })
    });
    Ok(packs.collect())
}

/// The packages that somebody asked about last, and what they have. An open
/// page asks each time that it draws.
static LAST: Mutex<(Vec<PathBuf>, Vec<Pack>)> = Mutex::new((vec![], vec![]));

/// The language that one of these extensions brings.
pub fn language<'a>(
    id: &str,
    packages: impl Iterator<Item = &'a PathBuf> + Clone,
) -> Option<String> {
    let mut last = LAST.lock().unwrap_or_else(|error| error.into_inner());
    if !packages.clone().eq(&last.0) {
        last.1 = (packages.clone())
            .flat_map(|package| read(package).unwrap_or_default())
            .collect();
        last.0 = packages.cloned().collect();
    }
    let mut packs = last.1.iter();
    let pack = packs.find(|pack| pack.id.eq_ignore_ascii_case(id))?;
    Some(pack.locale.clone())
}

/// The packs among extensions. The first one of a language counts.
pub fn find<'a>(packages: impl Iterator<Item = &'a PathBuf>) -> Vec<Pack> {
    let mut packs: Vec<Pack> = vec![];
    for pack in packages.flat_map(|package| read(package).unwrap_or_default()) {
        if !packs.iter().any(|known| known.locale == pack.locale) {
            packs.push(pack);
        }
    }
    packs
}

impl Pack {
    /// Where the texts of the app are. The extension host reads them too.
    pub fn file(&self) -> PathBuf {
        self.package.join(&self.texts)
    }

    /// The texts of the app by module and name.
    pub fn contents(&self) -> Result<Value> {
        let contents = self.read(&self.texts)?;
        ensure!(contents.is_object(), "The language pack has no texts");
        Ok(contents)
    }

    /// What the Git extension of VS Code has in its manifest, by name.
    pub fn of_git(&self) -> Value {
        let file = self.git.as_ref();
        let contents = file.and_then(|file| self.read(file).ok());
        contents.map_or(Value::Null, |mut contents| contents["package"].take())
    }

    fn read(&self, file: &str) -> Result<Value> {
        let raw = details::text(&self.package, file, TEXTS)?;
        let mut texts: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
        Ok(texts["contents"].take())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pack(root: &Path, languages: Value) -> PathBuf {
        std::fs::create_dir_all(root.join("texts")).unwrap();
        let manifest = json!({
            "publisher": "test", "name": "words", "version": "1.0.0",
            "contributes": { "localizations": languages },
        });
        std::fs::write(root.join("package.json"), manifest.to_string()).unwrap();
        let texts = json!({ "contents": { "vs/menu": { "file": "Datei" } } });
        std::fs::write(root.join("texts/main.i18n.json"), texts.to_string()).unwrap();
        root.to_owned()
    }

    #[test]
    fn languages_have_one_way_to_be_written() {
        assert_eq!(tag("de_AT.UTF-8").as_deref(), Some("de-at"));
        assert_eq!(tag("zh-Hans").as_deref(), Some("zh-hans"));
        for wrong in ["", "C", "C.UTF-8", "POSIX", "d", "de-", "de-/x"] {
            assert_eq!(tag(wrong), None, "{wrong}");
        }
        let all: Vec<_> = kinds("zh-hant-tw").collect();
        assert_eq!(all, ["zh-hant-tw", "zh-hant", "zh", "zh-tw"]);
    }

    #[test]
    fn packs_of_a_package_are_found_and_read() {
        let root = tempfile::tempdir().unwrap();
        let texts = json!([{ "id": "vscode", "path": "./texts/main.i18n.json" }]);
        let paths = [
            pack(
                &root.path().join("one"),
                json!([
                    { "languageId": "de", "languageName": "German",
                      "localizedLanguageName": "Deutsch", "translations": texts },
                    { "languageId": "fr", "languageName": "French", "translations": texts },
                    { "languageId": "it", "translations": [{ "id": "vscode", "path": "../a.json" }] },
                    { "languageId": "es", "translations": [{ "id": "vscode.git", "path": "a.json" }] },
                ]),
            ),
            pack(
                &root.path().join("two"),
                json!([{ "languageId": "de", "translations": texts }]),
            ),
            root.path().join("missing"),
        ];
        let packs = find(paths.iter());
        let names: Vec<_> = packs.iter().map(|pack| pack.name.as_str()).collect();
        assert_eq!(names, ["Deutsch", "French"]);
        assert_eq!(packs[0].id, "test.words");
        assert_eq!(best(&packs, "de-at"), Some(&packs[0]));
        assert_eq!(best(&packs, "it"), None);
        assert_eq!(packs[0].contents().unwrap()["vs/menu"]["file"], "Datei");
    }
}
