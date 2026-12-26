//! Files that somebody copied in an Explorer. Editors and other windows find
//! them on the clipboard, and other programs find their paths as a text.
use super::{get, put};
use crate::remote;
use gpui::{App, ClipboardEntry, ClipboardItem};
use std::path::{Path, PathBuf};

const MARK: &str = "code-gpui-files:";

/// The path of a file on this computer, or the address of another one.
fn written(path: &Path) -> Option<String> {
    match remote::is(path) {
        true => remote::uri(path),
        false => path.to_str().map(str::to_owned),
    }
}

fn read(text: String) -> Option<PathBuf> {
    let path = PathBuf::from(&text);
    match path.is_absolute() {
        true => Some(path),
        false => remote::parse(&text),
    }
}

fn item(paths: &[PathBuf]) -> Option<ClipboardItem> {
    let names: Vec<_> = paths
        .iter()
        .map(|path| written(path))
        .collect::<Option<_>>()?;
    let list = serde_json::to_string(&names).ok()?;
    let text = names.join(" ");
    Some(ClipboardItem::new_string_with_metadata(
        text,
        format!("{MARK}{list}"),
    ))
}

pub(in crate::workbench) fn put_files(paths: &[PathBuf], cx: &mut App) {
    if let Some(item) = item(paths) {
        put(item, cx);
    }
}

pub(in crate::workbench) fn files_of(item: &ClipboardItem) -> Vec<PathBuf> {
    let list = item.metadata().and_then(|text| text.strip_prefix(MARK));
    let list = list.and_then(|text| serde_json::from_str::<Vec<String>>(text).ok());
    list.into_iter().flatten().filter_map(read).collect()
}

/// Whether somebody copied files, here or in another program.
pub(in crate::workbench) fn has_files(item: &ClipboardItem) -> bool {
    let is_list = |entry: &ClipboardEntry| matches!(entry, ClipboardEntry::ExternalPaths(_));
    item.entries().iter().any(is_list) || !files_of(item).is_empty()
}

pub(in crate::workbench) fn files(cx: &App) -> Vec<PathBuf> {
    get(cx).map(|item| files_of(&item)).unwrap_or_default()
}

/// Nobody can paste these files any more.
pub(in crate::workbench) fn forget_files(paths: &[PathBuf], cx: &mut App) {
    if !paths.is_empty() && files(cx) == paths {
        put(ClipboardItem::new_string(String::new()), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_files_have_a_text_for_other_programs() {
        let here = std::env::temp_dir().join("a b.txt");
        let there = remote::path("test+box", "/work/c d.txt").unwrap();
        let paths = [here.clone(), there];
        let item = item(&paths).unwrap();
        let text = format!(
            "{} vscode-remote://test%2Bbox/work/c%20d.txt",
            here.display()
        );
        assert_eq!(item.text().unwrap(), text);
        assert_eq!(files_of(&item), paths);
        let other = ClipboardItem::new_string(here.display().to_string());
        assert!(files_of(&other).is_empty());
        let bad = format!("{MARK}[\"relative.txt\", \"https://a.b/c\"]");
        assert!(files_of(&ClipboardItem::new_string_with_metadata("a".into(), bad)).is_empty());
    }
}
