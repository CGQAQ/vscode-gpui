//! `argv.json` has the choices that count before a window is there. The file
//! has the name that it has in VS Code.
use super::*;
use crate::{document, jsonc};
use anyhow::{Context as _, ensure};

pub(super) const LANGUAGE: &str = "locale";
/// Where secrets are on Linux: "basic" is for files.
#[cfg(keyring)]
pub(crate) const PASSWORDS: &str = "password-store";

fn file() -> anyhow::Result<PathBuf> {
    let path = settings::profile()?.join("argv.json");
    ensure!(!path.is_symlink(), "The file is a symbolic link");
    Ok(path)
}

pub(crate) fn choice(name: &str) -> Option<String> {
    let choices = jsonc::read(&file().ok()?, Value::Null).ok()?;
    choices[name].as_str().map(str::to_owned)
}

/// Writes a choice, or takes it away. A new file explains it with the note.
pub(super) fn choose(name: &str, choice: Option<&str>, note: &str) -> anyhow::Result<()> {
    let path = file()?;
    if !path.try_exists()? {
        let Some(choice) = choice else { return Ok(()) };
        std::fs::create_dir_all(path.parent().context("Missing settings folder")?)?;
        let text = format!("{{\n\t// {note}\n\t\"{name}\": {choice:?}\n}}\n");
        document::save(&path, &text, &Default::default(), true)?;
        return Ok(());
    }
    let saved = document::read(&path)?;
    let text = match choice {
        Some(choice) => settings::updated(&saved.text, name, &json!(choice))?,
        None => settings::without(&saved.text, name)?,
    };
    document::save(&path, &text, &saved, false)?;
    Ok(())
}
