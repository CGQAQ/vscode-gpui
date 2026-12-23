//! Which characters look like others, and which ones nobody can see. The
//! tables are those of `strings.ts` in Code - OSS.
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

#[derive(Deserialize)]
struct Tables {
    invisible: HashSet<u32>,
    /// By language: a character, then the one that it looks like, and so on.
    ambiguous: serde_json::Map<String, serde_json::Value>,
}

static TABLES: LazyLock<Tables> =
    LazyLock::new(|| serde_json::from_str(include_str!("characters.json")).unwrap());

pub fn is_invisible(c: char) -> bool {
    TABLES.invisible.contains(&u32::from(c))
}

/// The languages that have letters which look like others.
pub fn languages() -> impl Iterator<Item = &'static str> {
    let names = TABLES.ambiguous.keys().map(String::as_str);
    names.filter(|name| !name.starts_with('_'))
}

/// The table for the language of a system, such as `ru` for `ru-RU`.
pub fn language(tag: &str) -> Option<&'static str> {
    let tag = tag.to_ascii_lowercase().replace('_', "-");
    let mut parts = tag.split('-');
    let main = parts.next()?;
    if main == "zh" {
        let mut parts = parts.peekable();
        let is_short =
            parts.peek().is_none() || parts.any(|part| matches!(part, "hans" | "cn" | "sg" | "my"));
        return Some(if is_short { "zh-hans" } else { "zh-hant" });
    }
    let same = |name: &&str| name.eq_ignore_ascii_case(&tag);
    languages()
        .find(same)
        .or_else(|| languages().find(|name| name.split('-').next() == Some(main)))
}

/// Characters that look like others for somebody who reads these languages.
#[derive(Debug)]
pub struct Ambiguous(HashMap<char, char>);

impl Ambiguous {
    pub fn new<'a>(languages: impl IntoIterator<Item = &'a str>) -> Self {
        let table = |name: &str| {
            let list = TABLES.ambiguous.get(name).and_then(|list| list.as_array());
            let letter = |value: &serde_json::Value| char::from_u32(value.as_u64()? as u32);
            list.into_iter()
                .flat_map(|list| list.as_chunks::<2>().0)
                .filter_map(move |[from, to]| Some((letter(from)?, letter(to)?)))
                .collect::<HashMap<_, _>>()
        };
        let known = languages.into_iter();
        let mut known = known.filter(|name| !name.starts_with('_') && !table(name).is_empty());
        // What several languages have in common stays unusual for all of them.
        let mut own = table(known.next().unwrap_or("_default"));
        for name in known {
            let other = table(name);
            own.retain(|letter, _| other.contains_key(letter));
        }
        let mut all = table("_common");
        all.extend(own);
        Self(all)
    }

    /// The character that this one looks like.
    pub fn twin(&self, c: char) -> Option<char> {
        self.0.get(&c).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_know_their_own_letters() {
        let any = Ambiguous::new([]);
        assert_eq!(any.twin('а'), Some('a'));
        assert_eq!(any.twin('\u{2028}'), Some(' '));
        assert_eq!((any.twin('й'), any.twin('a')), (None, None));
        let russian = Ambiguous::new(["_os", "ru", "unknown"]);
        assert_eq!((russian.twin('а'), russian.twin('！')), (None, Some('!')));
        assert_eq!(russian.twin('Ꭺ'), Some('A'));
        // Only what looks odd in both languages is left.
        let both = Ambiguous::new(["ru", "ja"]);
        assert_eq!((both.twin('а'), both.twin('～')), (None, None));
        assert_eq!(both.twin('！'), Some('!'));
        assert!(languages().any(|name| name == "zh-hans"));
        assert!(languages().all(|name| !name.starts_with('_')));
        for (tag, name) in [
            ("ru-RU", Some("ru")),
            ("pt-br", Some("pt-BR")),
            ("zh-Hans-CN", Some("zh-hans")),
            ("zh-tw", Some("zh-hant")),
            ("ja", Some("ja")),
            ("en", None),
            ("", None),
        ] {
            assert_eq!(language(tag), name, "{tag}");
        }
    }

    #[test]
    fn some_characters_have_no_shape() {
        for c in ['\u{200b}', '\u{a0}', '\u{7f}', '\u{feff}', '\u{3000}'] {
            assert!(is_invisible(c), "{c:?}");
        }
        assert!(!is_invisible('a') && !is_invisible(' '));
    }
}
