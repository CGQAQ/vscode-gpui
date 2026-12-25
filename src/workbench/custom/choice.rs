//! Which editor of an extension compares two files, as Code - OSS decides it.
//! Must agree with `host/src/compared-editors.mjs`, which does the same for
//! what extensions compare.
use crate::{
    host::EditorType,
    workbench::media::{self, Kind},
};
use serde_json::{Map, Value};
use std::{cmp::Reverse, path::Path};

/// What decides about a side of a comparison.
pub(super) struct Side<'a> {
    pub path: &'a Path,
    /// The settings for comparisons, and those for all editors.
    pub rules: [&'a Map<String, Value>; 2],
    /// There is no text to compare, so any editor is better than none.
    pub binary: bool,
    /// Without an extension the comparison would show a picture, sound or video.
    pub media: bool,
}

impl Side<'_> {
    pub fn editor<'e>(&self, editors: &'e [EditorType]) -> Option<&'e str> {
        let editors = || editors.iter().filter(|editor| !editor.notebook);
        let own = editors().filter_map(|editor| {
            let mut fitting = editor.include.iter();
            let length = fitting.by_ref().filter(|it| media::fits(it, self.path));
            Some((editor, length.map(String::len).max()?))
        });
        // The first one counts if several are the same.
        let first = own.min_by_key(|(editor, length)| Reverse((editor.compares, *length)));
        let first = first.map(|(editor, _)| editor);
        if self.binary {
            return first.map(|editor| editor.id.as_str());
        }
        for (rules, all) in self.rules.iter().zip([true, false]) {
            for id in named(rules, self.path) {
                let editor = editors().find(|editor| editor.id == id);
                if let Some(editor) = editor.filter(|editor| all || editor.compares > 0) {
                    return Some(&editor.id);
                }
                let shown = Kind::named(id).is_some_and(|kind| kind != Kind::Pdf);
                if editor.is_none() && (id == "default" || shown) {
                    return None;
                }
            }
        }
        // A picture is no text, so an editor that is only an option shows it too.
        let least = if self.media && !media::is_drawing(self.path) {
            1
        } else {
            2
        };
        first
            .filter(|editor| editor.compares >= least)
            .map(|editor| editor.id.as_str())
    }
}

/// The editors that settings name for a file. The longest pattern comes first.
fn named<'a>(rules: &'a Map<String, Value>, path: &Path) -> Vec<&'a str> {
    let mut found: Vec<_> = (rules.iter())
        .filter_map(|(pattern, id)| Some((pattern, id.as_str()?)))
        .filter(|(pattern, _)| media::fits(pattern, path))
        .collect();
    found.sort_by_key(|(pattern, _)| Reverse(pattern.len()));
    found.into_iter().map(|(_, id)| id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn editor(id: &str, include: &str, compares: u8) -> EditorType {
        EditorType {
            id: id.into(),
            include: vec![include.into()],
            compares,
            ..Default::default()
        }
    }

    /// `host/test/compared-editors.test.mjs` has some of them for the host.
    #[test]
    fn extensions_say_which_files_they_compare() {
        let editors = [
            editor("any", "*", 0),
            editor("text", "*.sheet", 3),
            editor("long", "*.big.sheet", 3),
            editor("option", "*.{png,svg,csv}", 1),
            editor("builtin", "*.map", 2),
            editor("grid", "*.grid", 0),
        ];
        let check = |file: &str, diff: Value, all: Value, binary: bool| {
            let path = Path::new("/a").join(file);
            let rules = [diff.as_object().unwrap(), all.as_object().unwrap()];
            let media = Kind::of(&path).is_some_and(|kind| kind != Kind::Pdf);
            let side = Side {
                path: &path,
                rules,
                binary,
                media,
            };
            side.editor(&editors).unwrap_or("none").to_owned()
        };
        let none = || json!({});
        for (file, wanted) in [
            ("a.sheet", "text"),
            ("a.big.sheet", "long"),
            ("a.map", "builtin"),
            ("a.png", "option"),
            ("a.svg", "none"),
            ("a.csv", "none"),
            ("a.grid", "none"),
            ("a.txt", "none"),
        ] {
            assert_eq!(check(file, none(), none(), false), wanted, "{file}");
        }
        assert_eq!(check("a.grid", none(), none(), true), "grid");
        assert_eq!(check("a.csv", none(), none(), true), "option");
        assert_eq!(check("a.txt", none(), none(), true), "any");
        // An association counts for files that the editor does not name.
        let rule = |pattern: &str, id: &str| json!({ pattern: id });
        assert_eq!(check("a.txt", rule("*.txt", "grid"), none(), false), "grid");
        assert_eq!(check("a.txt", none(), rule("*.txt", "grid"), false), "none");
        assert_eq!(check("a.txt", none(), rule("*.txt", "text"), false), "text");
        assert_eq!(
            check("a.sheet", rule("*.sheet", "default"), none(), false),
            "none"
        );
        assert_eq!(
            check(
                "a.png",
                rule("*.png", "imagePreview.previewEditor"),
                none(),
                false
            ),
            "none"
        );
        // One that nobody knows does not count.
        assert_eq!(
            check("a.sheet", rule("*.sheet", "gone"), none(), false),
            "text"
        );
        let both = json!({ "*": "default", "*.sheet": "grid" });
        assert_eq!(check("a.sheet", both, none(), false), "grid");
    }
}
