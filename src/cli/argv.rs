//! Takes the arguments of a start apart, by the rules of VS Code: a value
//! stands behind its option or after an equals sign, and flags with one
//! letter can stand together.
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Takes {
    Nothing,
    Text,
    Texts,
}

struct Opt {
    name: &'static str,
    short: &'static str,
    takes: Takes,
    /// Whether it means something without a value.
    empty: bool,
}

const fn opt(name: &'static str, short: &'static str, takes: Takes) -> Opt {
    Opt {
        name,
        short,
        takes,
        empty: false,
    }
}

const OPTIONS: &[Opt] = &[
    opt("category", "", Takes::Text).or_empty(),
    opt("diff", "d", Takes::Nothing),
    opt("disable-extensions", "", Takes::Nothing),
    opt("extension", "", Takes::Texts),
    opt("force", "", Takes::Nothing),
    opt("goto", "g", Takes::Nothing),
    opt("help", "h", Takes::Nothing),
    opt("install-extension", "", Takes::Texts),
    opt("list-extensions", "", Takes::Nothing),
    opt("locate-extension", "", Takes::Texts),
    opt("merge", "m", Takes::Nothing),
    opt("new-window", "n", Takes::Nothing),
    opt("pre-release", "", Takes::Nothing),
    opt("profile", "", Takes::Text),
    opt("profile-temp", "", Takes::Nothing),
    opt("reuse-window", "r", Takes::Nothing),
    opt("show-versions", "", Takes::Nothing),
    opt("uninstall-extension", "", Takes::Texts),
    opt("update-extensions", "", Takes::Nothing),
    opt("version", "vV", Takes::Nothing),
    opt("wait", "w", Takes::Nothing),
];

impl Opt {
    const fn or_empty(mut self) -> Self {
        self.empty = true;
        self
    }

    fn named(name: &str) -> Option<&'static Self> {
        OPTIONS.iter().find(|opt| opt.name == name)
    }

    fn letter(letter: char) -> Option<&'static Self> {
        OPTIONS.iter().find(|opt| opt.short.contains(letter))
    }
}

#[derive(Debug, Default)]
pub(crate) struct Args {
    found: BTreeMap<&'static str, Vec<OsString>>,
    pub paths: Vec<OsString>,
    /// What is wrong without being a reason to stop.
    pub warnings: Vec<String>,
}

/// An option can't be the value of the one before it.
fn is_value(arg: &OsStr) -> bool {
    let bytes = arg.as_encoded_bytes();
    bytes == b"-" || !bytes.starts_with(b"-")
}

impl Args {
    pub fn parse(args: &[OsString]) -> Self {
        let mut this = Self::default();
        let end = args.iter().position(|arg| arg == "--");
        let (args, paths) = match end {
            Some(end) => (&args[..end], &args[end + 1..]),
            None => (args, &[][..]),
        };
        let mut args = args.iter().peekable();
        while let Some(arg) = args.next() {
            if is_value(arg) {
                this.paths.push(arg.clone());
                continue;
            }
            // All names are ASCII. Only values can have other bytes.
            let text = arg.to_string_lossy();
            let Some(name) = text.strip_prefix("--") else {
                this.letters(&text[1..]);
                continue;
            };
            let (name, value) = match name.split_once('=') {
                Some((name, value)) => (name, Some(OsString::from(value))),
                None => (name, None),
            };
            let Some(opt) = Opt::named(name) else {
                match name.strip_prefix("no-").and_then(Opt::named) {
                    Some(opt) if opt.takes == Takes::Nothing => {
                        this.found.remove(opt.name);
                    }
                    _ => this.unknown(name),
                }
                continue;
            };
            let value = match (opt.takes, value) {
                (Takes::Nothing, value) => {
                    if value.is_some_and(|value| value == "false") {
                        this.found.remove(opt.name);
                        continue;
                    }
                    OsString::new()
                }
                (_, Some(value)) => value,
                (_, None) => (args.next_if(|next| is_value(next)))
                    .cloned()
                    .unwrap_or_default(),
            };
            this.found.entry(opt.name).or_default().push(value);
        }
        this.paths.extend(paths.iter().cloned());
        this.paths.retain(|path| !path.is_empty());
        this.check();
        this
    }

    fn letters(&mut self, letters: &str) {
        for letter in letters.chars() {
            match Opt::letter(letter) {
                Some(opt) => {
                    self.found.entry(opt.name).or_default();
                }
                None => self.unknown(letter.encode_utf8(&mut [0; 4])),
            }
        }
    }

    fn unknown(&mut self, name: &str) {
        let text = format!("Warning: '{name}' is not in the list of known options.");
        self.warnings.push(text);
    }

    fn check(&mut self) {
        let mut useless = vec![];
        for (name, values) in &mut self.found {
            let opt = Opt::named(name).expect("a known option");
            if opt.takes == Takes::Nothing {
                continue;
            }
            let count = values.len();
            if opt.takes == Takes::Text && count > 1 {
                values.drain(..count - 1);
                self.warnings.push(format!(
                    "Option '{name}' is defined more than once. Using value '{}'.",
                    values[0].to_string_lossy()
                ));
            }
            let count = values.len();
            if !opt.empty {
                values.retain(|value| !value.is_empty());
            }
            if values.len() < count {
                self.warnings.push(format!(
                    "Option '{name}' requires a non empty value. Ignoring the option."
                ));
            }
            if values.is_empty() {
                useless.push(*name);
            }
        }
        useless.iter().for_each(|name| {
            self.found.remove(name);
        });
    }

    pub fn has(&self, name: &str) -> bool {
        debug_assert!(Opt::named(name).is_some(), "{name}");
        self.found.contains_key(name)
    }

    pub fn all(&self, name: &str) -> &[OsString] {
        debug_assert!(Opt::named(name).is_some(), "{name}");
        self.found.get(name).map_or(&[], Vec::as_slice)
    }

    pub fn text(&self, name: &str) -> Option<String> {
        let value = self.all(name).first()?;
        Some(value.to_string_lossy().into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &str) -> Args {
        let args: Vec<_> = args.split(' ').map(OsString::from).collect();
        Args::parse(&args)
    }

    #[test]
    fn values_stand_behind_their_option_or_in_it() {
        let args = parse("a --install-extension x.y b --install-extension=C:\\d.vsix --category");
        assert_eq!(args.paths, ["a", "b"]);
        assert_eq!(args.all("install-extension"), ["x.y", "C:\\d.vsix"]);
        assert_eq!(args.text("category").as_deref(), Some(""));
        assert!(args.text("profile").is_none() && args.warnings.is_empty());

        let args = parse("--category --show-versions -rg f:3 --profile A --profile B");
        assert_eq!(args.text("category").as_deref(), Some(""));
        assert!(args.has("show-versions") && args.has("reuse-window") && args.has("goto"));
        assert_eq!(args.paths, ["f:3"]);
        assert_eq!(args.text("profile").as_deref(), Some("B"));
        let text = "Option 'profile' is defined more than once. Using value 'B'.";
        assert_eq!(args.warnings, [text]);
    }

    #[test]
    fn what_makes_no_sense_is_a_warning() {
        let args = parse("--install-extension -x --unheard=1 file - -- --wait");
        assert!(!args.has("install-extension") && !args.has("wait"));
        assert_eq!(args.paths, ["file", "-", "--wait"]);
        assert_eq!(
            args.warnings,
            [
                "Warning: 'x' is not in the list of known options.",
                "Warning: 'unheard' is not in the list of known options.",
                "Option 'install-extension' requires a non empty value. Ignoring the option.",
            ]
        );
        assert!(!parse("--wait --no-wait").has("wait"));
        assert!(!parse("--wait=false").has("wait"));
    }
}
