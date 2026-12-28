//! Where a file goes that a page wants to save, and where it is until it is
//! complete.
use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Longer names do not fit on the disks of macOS.
const MOST_BYTES: usize = 200;

fn shortened(name: &str, most: usize) -> &str {
    let ends = name.char_indices().map(|(at, c)| at + c.len_utf8());
    let end = ends.take_while(|end| *end <= most).last();
    &name[..end.unwrap_or(0)]
}

/// The name that a site gives a file, without folders or tricks: some letters
/// turn the text around, so that a program looks like a picture.
pub fn last_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let name = name.replace(|c: char| c.is_control() || c == ':' || turns(c), "_");
    // Files whose names start with a dot are hidden.
    let name = name.trim().trim_start_matches('.');
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) if ending.len() < 20 => (stem, format!(".{ending}")),
        _ => (name, String::new()),
    };
    match shortened(stem, MOST_BYTES) {
        "" => format!("download{ending}"),
        stem => format!("{stem}{ending}"),
    }
}

/// A new name in the same folder.
pub fn beside(target: &Path) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let first = time.map_or(0, |time| time.subsec_nanos());
    let names = (0..).map(|more| {
        let number = first.wrapping_add(more);
        format!("{}.{number:08x}.part", shortened(&name, MOST_BYTES))
    });
    let mut paths = names.map(|name| target.with_file_name(name));
    paths.find(|path| !path.exists()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_site_stays_in_the_folder() {
        for (given, name) in [
            ("report.pdf", "report.pdf"),
            ("../../.ssh/config", "config"),
            ("..\\a.txt", "a.txt"),
            (".profile", "profile"),
            ("", "download"),
            ("..", "download"),
            ("a:b\n.txt", "a_b_.txt"),
            ("photo\u{202e}gnp.app", "photo_gnp.app"),
        ] {
            assert_eq!(last_name(given), name, "{given:?}");
        }
        let long = last_name(&format!("{}.zip", "ü".repeat(300)));
        assert_eq!(long.len(), MOST_BYTES + 4);
        assert!(long.ends_with("ü.zip"));
    }

    #[test]
    fn an_incomplete_file_never_takes_the_place_of_another() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("a.zip");
        let part = beside(&target);
        assert_eq!(part.parent(), Some(folder.path()));
        assert_ne!(part, target);
        let name = part.file_name().unwrap().to_str().unwrap();
        assert!(
            name.starts_with("a.zip.") && name.ends_with(".part"),
            "{name}"
        );
        assert!(!part.exists());
    }
}
