//! Names for a copy next to a file with the same name, as VS Code picks them.
use regex::{Captures, Regex};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Naming {
    /// `name copy`, then `name copy 2`.
    #[default]
    Simple,
    /// Count up a number that is already in the name.
    Smart,
    /// Take the place of the other file.
    Replace,
}

impl Naming {
    pub fn parse(name: &str) -> Self {
        match name {
            "smart" => Self::Smart,
            "disabled" => Self::Replace,
            _ => Self::Simple,
        }
    }
}

const MAX: u32 = 1 << 30;

fn next(number: &str) -> Option<String> {
    let value = number.parse::<u32>().ok().filter(|n| *n < MAX)? + 1;
    Some(format!("{value:0width$}", width = number.len()))
}

macro_rules! pattern {
    ($text:literal) => {{
        static PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
        &*PATTERN
    }};
}

pub(super) fn increment(name: &str, folder: bool, naming: Naming) -> String {
    if naming == Naming::Smart {
        return smart(name, folder);
    }
    let (stem, suffix) = match name.rsplit_once('.') {
        Some((stem, extension)) if !folder && !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    if let Some(found) = pattern!(r"^(.+ copy)(?: (\d+))?$").captures(stem) {
        // The zeros before a number go.
        let number = found.get(2).map_or(Ok(1), |n| n.as_str().parse::<u32>());
        return match number {
            Ok(0) => format!("{}{suffix}", &found[1]),
            Ok(number) if number < MAX => format!("{} {}{suffix}", &found[1], number + 1),
            _ => format!("{stem} copy{suffix}"),
        };
    }
    format!("{stem} copy{suffix}")
}

fn smart(name: &str, folder: bool) -> String {
    let count = |pattern: &Regex, fallback: &str| {
        pattern.is_match(name).then(|| {
            pattern
                .replace(name, |found: &Captures| {
                    let part = |name| found.name(name).map_or("", |part| part.as_str());
                    let (before, number, after, end) =
                        (part("before"), part("number"), part("after"), part("end"));
                    match next(number) {
                        Some(number) => format!("{before}{number}{after}{end}"),
                        None => format!("{before}{number}{after}{fallback}{end}"),
                    }
                })
                .into_owned()
        })
    };
    if folder {
        return count(pattern!(r"(?P<number>\d+)$"), ".1")
            .or_else(|| count(pattern!(r"^(?P<number>\d+)(?P<after>.*)$"), ".1"))
            .unwrap_or_else(|| format!("{name}.1"));
    }
    // file.1.txt, 1.file.txt and 1.txt
    count(
        pattern!(r"(?P<before>.*[._-])(?P<number>\d+)(?P<end>\..*)$"),
        ".1",
    )
    .or_else(|| {
        count(
            pattern!(r"(?P<number>\d+)(?P<after>[._-].*)(?P<end>\..*)$"),
            ".1",
        )
    })
    .or_else(|| count(pattern!(r"(?P<number>\d+)(?P<end>\..*)$"), ".1"))
    .or_else(|| {
        let (stem, extension) = name.rsplit_once('.')?;
        Some(format!("{stem}.1.{extension}"))
    })
    .or_else(|| count(pattern!(r"(?P<number>\d+)$"), ".1"))
    .unwrap_or_else(|| format!("{name}1"))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected names come from the tests of the original.
    #[test]
    fn simple_names_add_copy_and_count() {
        for (name, folder, expected) in [
            ("test.js", false, "test copy.js"),
            ("test copy.js", false, "test copy 2.js"),
            ("test copy 2.js", false, "test copy 3.js"),
            ("test copy 005.js", false, "test copy 6.js"),
            ("test copy 0.js", false, "test copy.js"),
            ("test copy 00", true, "test copy"),
            (
                "test copy 1073741824.js",
                false,
                "test copy 1073741824 copy.js",
            ),
            ("test", false, "test copy"),
            (".env", false, ".env copy"),
            ("test.js", true, "test.js copy"),
            ("test copy 5", true, "test copy 6"),
        ] {
            assert_eq!(increment(name, folder, Naming::Simple), expected);
        }
    }

    #[test]
    fn smart_names_continue_the_number_in_a_name() {
        for (name, folder, expected) in [
            ("test.js", false, "test.1.js"),
            ("test.1.js", false, "test.2.js"),
            ("test.009.js", false, "test.010.js"),
            ("test-1.js", false, "test-2.js"),
            ("1.test.js", false, "2.test.js"),
            ("001.js", false, "002.js"),
            ("test.1073741824.js", false, "test.1073741824.1.js"),
            ("folder12", false, "folder13"),
            ("Makefile", false, "Makefile1"),
            ("test", true, "test.1"),
            ("test.1", true, "test.2"),
            ("1.test", true, "2.test"),
            ("test009", true, "test010"),
        ] {
            assert_eq!(increment(name, folder, Naming::Smart), expected, "{name}");
        }
    }
}
