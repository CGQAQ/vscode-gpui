//! Addresses of files, of this computer as well as of others, and of texts
//! that stand for a file: its version in Git, on the disk or in the clipboard.
//! These have a scheme of their own and the rest of the address of the file.
use crate::remote;
use std::path::{Path, PathBuf};
use url::Url;

/// Comes before the name of another computer. A share of Windows also has a
/// name there, but none can have this character.
const THERE: &str = "//%21";

pub fn of(path: &Path) -> Option<String> {
    let here = || Url::from_file_path(path).ok().map(String::from);
    remote::uri(path).or_else(here)
}

/// The address of a text that stands for this file. `scheme` ends with a
/// colon.
pub fn with(scheme: &str, path: &Path) -> Option<String> {
    let address = of(path)?;
    let (_, rest) = address.split_once(':')?;
    Some(match rest.strip_prefix("//").filter(|_| remote::is(path)) {
        Some(rest) => format!("{scheme}{THERE}{rest}"),
        None => format!("{scheme}{rest}"),
    })
}

/// The path and the other parts of any address. Extensions use schemes with a
/// `_`, which the parser refuses, so such a scheme is left out.
pub fn parts(address: &str) -> Option<Url> {
    let (scheme, rest) = address.split_once(':')?;
    match scheme.contains('_') {
        true => Url::parse(&format!("extension:{rest}")).ok(),
        false => Url::parse(address).ok(),
    }
}

/// The file with exactly this address.
pub fn file(address: &str) -> Option<PathBuf> {
    if address.contains(['?', '#']) {
        return None;
    }
    if address.starts_with(remote::SCHEME) {
        return remote::parse(address);
    }
    let url = Url::parse(address).ok()?;
    (url.scheme() == "file").then(|| url.to_file_path().ok())?
}

/// The file that any of these addresses stands for.
pub fn place(address: &str) -> Option<PathBuf> {
    let address = address.split(['?', '#']).next()?;
    let (scheme, rest) = address.split_once(':')?;
    match rest.strip_prefix(THERE) {
        Some(rest) => file(&format!("{}://{rest}", remote::SCHEME)),
        None if scheme == remote::SCHEME => file(address),
        None => file(&format!("file:{rest}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_extensions_have_parts() {
        for scheme in ["memfs", "_my_fs", "a-b.c+d"] {
            let url = parts(&format!("{scheme}:/a/b%20c.ts?x#y")).unwrap();
            assert_eq!((url.path(), url.fragment()), ("/a/b%20c.ts", Some("y")));
        }
        assert!(parts("no address").is_none());
    }

    #[test]
    fn files_of_both_computers_have_an_address() {
        let here = std::env::temp_dir().join("a b#?.txt");
        let there = remote::path("test+box", "/c:/work/a b#?.txt").unwrap();
        for path in [&here, &there] {
            let address = of(path).unwrap();
            assert_eq!(file(&address).as_ref(), Some(path));
            assert_eq!(place(&address).as_ref(), Some(path));
            let index = with("code-gpui-index:", path).unwrap();
            assert!(index.starts_with("code-gpui-index://"));
            assert_eq!(file(&index), None);
            for index in [index.clone(), index + "?HEAD#L1"] {
                assert_eq!(place(&index).as_ref(), Some(path));
            }
            assert_eq!(file(&(address + "?HEAD")), None);
        }
        assert_eq!(
            with("code-gpui-head:", &there).unwrap(),
            "code-gpui-head://%21test%2Bbox/c%3A/work/a%20b%23%3F.txt"
        );
        assert_eq!(file("untitled:a"), None);
        // Nothing here has a name for this.
        assert_eq!(place("untitled"), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_share_is_no_other_computer() {
        let share = Path::new(r"\\server\share\a.txt");
        let index = with("code-gpui-index:", share).unwrap();
        assert_eq!(index, "code-gpui-index://server/share/a.txt");
        assert_eq!(place(&index).as_deref(), Some(share));
    }
}
