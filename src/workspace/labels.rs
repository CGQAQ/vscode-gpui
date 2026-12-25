//! What files and folders are called in lists, tabs and titles.
use super::Project;
use std::path::Path;

/// Drives have a capital letter on Windows. Elsewhere, `~` stands for the
/// folder of the user.
pub fn full_label(path: &Path) -> String {
    if let Some(label) = crate::remote::provided::label(path) {
        return label;
    }
    if cfg!(windows) {
        let mut text = crate::remote::label(path);
        if text.as_bytes().get(1) == Some(&b':') {
            text[..1].make_ascii_uppercase();
        }
        return text;
    }
    let home = std::env::home_dir();
    let rest = home.and_then(|home| path.strip_prefix(home).ok());
    match rest.filter(|rest| !rest.as_os_str().is_empty()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => crate::remote::label(path),
    }
}

impl Project {
    /// Where a file or folder is in the workspace. Among several folders, the
    /// name of its folder comes first.
    pub fn label(&self, path: &Path) -> String {
        let Some(folder) = self.folder(path) else {
            return full_label(path);
        };
        let inside = crate::remote::below(&folder.path, path);
        let inside = inside.unwrap_or_else(|| path.display().to_string());
        match (self.folders.len(), &*inside) {
            (..2, _) => inside,
            (_, "") => folder.name.clone(),
            _ => format!("{} • {inside}", folder.name),
        }
    }
}

/// The part in front of the first folder, the rest, and what separates its
/// folders.
fn root<'a>(path: &'a str, separator: &'a str) -> (&'a str, &'a str, &'a str) {
    let scheme = |name: &str| !name.is_empty() && !name.contains(['/', '\\']);
    if let Some((name, _)) = path.split_once("://").filter(|(name, _)| scheme(name)) {
        let (front, rest) = path.split_at(name.len() + 3);
        return (front, rest, "/");
    }
    // A path of another computer has the separator from there.
    let separator = match path.contains('/') && !path.contains(separator) {
        true => "/",
        false => separator,
    };
    let front = [r"\\", separator, "~"].into_iter();
    let mut front = front.filter(|front| path.starts_with(front));
    let (front, rest) = path.split_at(front.next().map_or(0, str::len));
    (front, rest, separator)
}

/// As much of each path as it takes to tell it from the others.
pub fn shorten(paths: &[String], separator: &str) -> Vec<String> {
    let short = |(ix, path): (usize, &String)| {
        if path.is_empty() {
            return format!(".{separator}");
        }
        let (front, rest, separator) = root(path, separator);
        let folders: Vec<_> = rest.split(separator).collect();
        let others = paths.iter().enumerate();
        let others = others.filter(|(other, path)| *other != ix && !path.is_empty());
        let others: Vec<_> = others.map(|(_, path)| path.as_str()).collect();
        for count in 1..=folders.len() {
            for start in (0..=folders.len() - count).rev() {
                let part = folders[start..start + count].join(separator);
                let is_last = start + count == folders.len();
                // The name of a folder at the end is not a part of another one.
                let ends = |other: &str| match other.strip_suffix(&*part) {
                    Some(rest) if start > 0 && other.contains(separator) => {
                        rest.ends_with(separator)
                    }
                    rest => rest.is_some(),
                };
                let taken = |other: &&str| other.contains(&part) && (!is_last || ends(other));
                if !others.iter().any(taken) {
                    return cut(front, &folders, start, count, separator);
                }
            }
        }
        path.clone()
    };
    paths.iter().enumerate().map(short).collect()
}

/// These folders, with a sign for the ones on both sides.
fn cut(front: &str, folders: &[&str], start: usize, count: usize, separator: &str) -> String {
    let end = start + count;
    let is_rooted = folders[0].ends_with(':') || !front.is_empty();
    let mut parts = vec![];
    let start = match start {
        1 if is_rooted => 0,
        _ => start,
    };
    if start > 0 {
        parts.extend(is_rooted.then_some(folders[0]));
        parts.push("…");
    }
    parts.extend(&folders[start..end]);
    match &folders[end..] {
        [] => {}
        [""] => parts.push(""),
        _ => parts.push("…"),
    }
    format!("{front}{}", parts.join(separator))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::MAIN_SEPARATOR_STR;

    #[test]
    fn a_label_says_which_folder_of_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::workspace::canonicalize(dir.path()).unwrap();
        let roots = ["web", "app"].map(|name| base.join(name));
        for root in &roots {
            std::fs::create_dir(root).unwrap();
        }
        let file = roots[0].join("src").join("a.ts");
        let inside = ["src", "a.ts"].join(MAIN_SEPARATOR_STR);
        let one = Project::open(vec![roots[0].clone()]).unwrap();
        assert_eq!(one.label(&file), inside);
        assert_eq!(one.label(&roots[0]), "");
        let both = Project::open(roots.to_vec()).unwrap();
        assert_eq!(both.label(&file), format!("web • {inside}"));
        assert_eq!(both.label(&roots[1]), "app");
        let outside = base.join("other");
        assert_eq!(both.label(&outside), full_label(&outside));
    }

    #[test]
    fn a_folder_of_another_computer_keeps_its_separator() {
        let at = |path| crate::remote::path("ssh+box", path).unwrap();
        let project = Project::single(at("/work"));
        let folders = ["/work/app/view/src", "/work/app/model/src"];
        let labels = folders.map(|path| project.label(&at(path)));
        assert_eq!(labels, ["app/view/src", "app/model/src"]);
        let short = shorten(&labels, MAIN_SEPARATOR_STR);
        assert_eq!(short, ["…/view/…", "…/model/…"]);
    }

    #[cfg(windows)]
    #[test]
    fn drives_have_capital_letters() {
        assert_eq!(full_label(Path::new(r"c:\src")), r"C:\src");
        assert_eq!(full_label(Path::new(r"\\server\src")), r"\\server\src");
    }

    #[cfg(not(windows))]
    #[test]
    fn the_folder_of_the_user_has_a_sign() {
        let home = std::env::home_dir().unwrap();
        assert_eq!(full_label(&home.join("src")), "~/src");
        assert_eq!(full_label(&home), home.display().to_string());
    }
}
