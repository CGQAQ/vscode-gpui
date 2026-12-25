//! Settings for the texts of cells in notebooks. VS Code has its own values
//! for some of them, and `notebook.editorOptionsCustomizations` comes before
//! all others.
use super::*;
use std::sync::LazyLock;

const OWN: &str = "notebook.editorOptionsCustomizations";
/// No file has such a path.
const MARK: &str = "cell:";

/// What cells always have, unless the setting for them says something else.
static FIXED: LazyLock<Value> = LazyLock::new(|| {
    json!({
        "editor.scrollBeyondLastLine": false,
        "editor.scrollbar.vertical": "auto",
        "editor.scrollbar.horizontal": "auto",
        "editor.scrollbar.verticalScrollbarSize": 14,
        "editor.scrollbar.horizontalScrollbarSize": 12,
        "editor.scrollbar.scrollByPage": false,
        "editor.scrollbar.ignoreHorizontalScrollbarInContentHeight": false,
        "editor.renderLineHighlightOnlyWhenFocus": true,
        "editor.lineNumbersMinChars": 3,
        "editor.minimap.enabled": false,
        "editor.folding": true,
    })
});

/// Where to look for the settings of a cell in this notebook. It has the form
/// of a path, so that a text in a cell is asked for like any other.
pub(in crate::workbench) fn place(book: Option<&Path>) -> PathBuf {
    let mut place = std::ffi::OsString::from(MARK);
    place.push(book.unwrap_or(Path::new("")));
    place.into()
}

/// The notebook of such a place, if it is one.
pub(super) fn book(place: &Path) -> Option<Option<&Path>> {
    let book = place.to_str()?.strip_prefix(MARK)?;
    Some((!book.is_empty()).then_some(Path::new(book)))
}

/// The value for cells in the last file that has one.
pub(super) fn own<'a>(layers: &[Option<&'a Value>], key: &str) -> Option<&'a Value> {
    if !key.starts_with("editor.") {
        return None;
    }
    let mut layers = layers.iter().rev().flatten();
    let own = layers.find_map(|layer| layer.get(OWN)?.get(key));
    own.or_else(|| FIXED.get(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_have_settings_of_their_own() {
        let folder = std::env::temp_dir().join("cells");
        let user = json!({
            "editor.fontSize": 15,
            "editor.wordWrap": "on",
            "editor.lineNumbersMinChars": 5,
            "notebook.editorOptionsCustomizations": {
                "editor.fontSize": 20, "editor.cursorStyle": "block", "files.eol": "\r\n",
            },
        });
        let workspace = json!({
            "notebook.editorOptionsCustomizations": { "editor.fontSize": 21 },
        });
        let own = json!({ "editor.wordWrap": "off", "[python]": { "editor.fontSize": 9 } });
        let settings = Settings {
            user,
            workspace,
            folders: vec![(folder.clone(), own)],
            ..Default::default()
        };
        let file = folder.join("a.ipynb");
        let cell = place(Some(&file));
        assert_eq!(book(&cell), Some(Some(file.as_path())));
        assert_eq!((book(&place(None)), book(&file)), (Some(None), None));
        let get = |path: &Path, key| settings.at(Some(path), key, "python").clone();
        // The setting for cells wins over languages and folders.
        assert_eq!(get(&cell, "editor.fontSize"), 21);
        assert_eq!(get(&file, "editor.fontSize"), 9);
        assert_eq!(get(&cell, "editor.cursorStyle"), "block");
        // Without one, a cell has the settings of its folder.
        assert_eq!(get(&cell, "editor.wordWrap"), "off");
        assert_eq!(get(&place(None), "editor.wordWrap"), "on");
        // Only those of editors count.
        assert_ne!(get(&cell, "files.eol"), "\r\n");
        assert_eq!(get(&cell, "editor.lineNumbersMinChars"), 3);
        assert_eq!(get(&file, "editor.lineNumbersMinChars"), 5);
        assert_eq!(settings.whole(Some(&cell), "editor.fontSize", ""), 21);
    }
}
