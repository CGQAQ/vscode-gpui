//! Where a search looks: what the fields for files to include and to exclude
//! name, as in VS Code. A name counts at any depth. A path that starts with
//! `./`, `../`, `~/` or a drive is a place, also outside of the workspace.
use crate::{
    glob,
    workspace::{Project, canonicalize, normalize, project::Folder, project::escape_glob},
};
use anyhow::{Result, bail};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::path::{Component, Path, PathBuf};

const GLOB_SIGNS: [char; 8] = ['*', '{', '}', '(', ')', '[', ']', '?'];

/// A place that a field names, and which files count below it.
#[derive(Debug, PartialEq)]
struct Place {
    base: PathBuf,
    pattern: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
struct Field {
    /// Patterns for files anywhere.
    names: Vec<String>,
    places: Vec<Place>,
}

/// `../` means the folder above, also if a link leads here.
fn resolve(base: &Path, path: &str) -> PathBuf {
    let mut result = base.to_owned();
    for part in Path::new(path).components() {
        match part {
            Component::ParentDir => drop(result.pop()),
            Component::CurDir => {}
            part => result.push(part),
        }
    }
    result
}

/// The folder in front of the first part with a pattern in it.
fn split_path(text: &str) -> (&str, Option<&str>) {
    let slash = text
        .find(GLOB_SIGNS)
        .and_then(|sign| text[..sign].rfind('/'));
    match slash {
        Some(at) => (&text[..=at], Some(&text[at + 1..])),
        None => (text, None),
    }
}

impl Field {
    fn new(project: &Project, text: &str) -> Result<Self> {
        let mut field = Self::default();
        let text = text.replace('\\', "/");
        let segments = glob::split(&text, ',').into_iter().map(str::trim);
        for segment in segments.filter(|segment| !segment.is_empty()) {
            field.add(project, segment)?;
        }
        Ok(field)
    }

    fn add(&mut self, project: &Project, segment: &str) -> Result<()> {
        let mut place = |base: PathBuf, pattern: &str| {
            let pattern = pattern.trim_matches('/');
            self.places.push(Place {
                base: canonicalize(&base).unwrap_or_else(|_| normalize(base)),
                pattern: (!pattern.is_empty()).then(|| pattern.to_owned()),
            });
        };
        let home = segment.strip_prefix('~');
        let home = home.filter(|rest| rest.is_empty() || rest.starts_with('/'));
        let home = home.and_then(|rest| Some((std::env::home_dir()?, rest)));
        let (path, pattern) = split_path(home.as_ref().map_or(segment, |(_, rest)| rest));
        if let Some((home, _)) = home {
            place(
                home.join(path.trim_start_matches('/')),
                pattern.unwrap_or(""),
            );
            return Ok(());
        }
        if Path::new(path).is_absolute() {
            place(path.into(), pattern.unwrap_or(""));
            return Ok(());
        }
        if let Some(inside) = segment.strip_prefix('/') {
            for folder in &project.folders {
                place(folder.path.clone(), inside);
            }
            return Ok(());
        }
        let (first, inside) = segment.split_once('/').unwrap_or((segment, ""));
        match (first, &project.folders[..]) {
            ("." | "..", _) if project.multi() || project.is_empty() => {
                if segment == "./" || segment == "." {
                    return Ok(());
                }
                // The first part is the name of one of the folders.
                let rest = |folder: &Folder| {
                    let rest = [escape_glob(&folder.name), folder.name.clone()];
                    let mut rest = rest.iter().map(|name| inside.strip_prefix(name.as_str()));
                    let rest = rest.find_map(|rest| rest)?;
                    (rest.is_empty() || rest.starts_with('/')).then(|| rest.to_owned())
                };
                let named = project.folders.iter().filter(|_| first == ".");
                let named: Vec<_> = named
                    .filter_map(|folder| Some((folder, rest(folder)?)))
                    .collect();
                if named.is_empty() {
                    if first == "." && inside.split('/').next().unwrap().contains(GLOB_SIGNS) {
                        return Ok(());
                    }
                    bail!("Workspace folder does not exist: {inside}");
                }
                for (folder, rest) in named {
                    place(folder.path.clone(), &rest);
                }
            }
            (".", [folder, ..]) => place(folder.path.clone(), inside),
            ("..", [folder, ..]) => {
                place(resolve(&folder.path, path), pattern.unwrap_or(""));
            }
            _ => {
                let name = segment.trim_end_matches('/');
                // `.js` stands for every file that ends with it.
                let star = if name.starts_with('.') { "*" } else { "" };
                if !name.is_empty() {
                    self.names.push(format!("{star}{name}"));
                }
            }
        }
        Ok(())
    }
}

/// The files below a folder that some patterns name.
struct Files {
    base: PathBuf,
    /// Everything below, without patterns.
    globs: Option<Gitignore>,
}

impl Files {
    fn new(base: &Path, names: &[String], inside: &[&str]) -> Result<Self> {
        let mut builder = GitignoreBuilder::new(base);
        builder.allow_unclosed_class(false);
        builder.case_insensitive(cfg!(any(windows, target_os = "macos")))?;
        for name in names {
            let line = match name.starts_with("**") {
                true => format!("/{name}"),
                false => format!("**/{name}"),
            };
            builder.add_line(None, &line)?;
        }
        for pattern in inside {
            builder.add_line(None, &format!("/{pattern}"))?;
        }
        Ok(Self {
            base: base.to_owned(),
            globs: match names.is_empty() && inside.is_empty() {
                true => None,
                false => Some(builder.build()?),
            },
        })
    }

    fn has(&self, path: &Path) -> bool {
        path.starts_with(&self.base)
            && self
                .globs
                .as_ref()
                .is_none_or(|globs| globs.matched_path_or_any_parents(path, false).is_ignore())
    }
}

/// One folder to look into.
pub(in crate::workspace) struct Scope<'a> {
    pub root: PathBuf,
    /// None outside of the workspace.
    pub folder: Option<&'a Folder>,
    /// Only open files count, because nothing says to look for others.
    pub open: bool,
    include: Vec<Files>,
    exclude: Vec<Files>,
}

impl Scope<'_> {
    pub fn has(&self, path: &Path) -> bool {
        self.include.iter().any(|files| files.has(path))
            && !self.exclude.iter().any(|files| files.has(path))
    }
}

struct Scopes<'a> {
    found: Vec<Scope<'a>>,
    exclude: Field,
}

impl<'a> Scopes<'a> {
    fn add(&mut self, root: &Path, folder: Option<&'a Folder>, files: Files) -> Result<()> {
        if let Some(scope) = self.found.iter_mut().find(|scope| scope.root == root) {
            scope.include.push(files);
            return Ok(());
        }
        let mut exclude = vec![];
        if !self.exclude.names.is_empty() {
            exclude.push(Files::new(root, &self.exclude.names, &[])?);
        }
        for Place { base, pattern } in &self.exclude.places {
            exclude.push(Files::new(base, &[], pattern.as_deref().as_slice())?);
        }
        self.found.push(Scope {
            root: root.to_owned(),
            folder,
            // Nothing lists the files that an extension provides.
            open: folder.is_some_and(Folder::is_provided),
            include: vec![files],
            exclude,
        });
        Ok(())
    }
}

/// The folders for the two fields of a search, in the order of the results.
/// `open` are files that count although they are outside of the workspace.
pub(in crate::workspace) fn scopes<'a>(
    project: &'a Project,
    include: &str,
    exclude: &str,
    open: impl Iterator<Item = &'a PathBuf>,
) -> Result<Vec<Scope<'a>>> {
    let include = Field::new(project, include)?;
    let mut scopes = Scopes {
        found: vec![],
        exclude: Field::new(project, exclude)?,
    };
    if include.places.is_empty() {
        for folder in &project.folders {
            let root = canonicalize(&folder.path)?;
            let files = Files::new(&root, &include.names, &[])?;
            scopes.add(&root, Some(folder), files)?;
        }
    }
    let mut bases: Vec<&Path> = vec![];
    for place in &include.places {
        if !bases.contains(&&*place.base) {
            bases.push(&place.base);
        }
    }
    for base in bases {
        let inside = include.places.iter().filter(|place| place.base == base);
        let inside: Vec<_> = inside
            .filter_map(|place| place.pattern.as_deref())
            .collect();
        let files = || Files::new(base, &include.names, &inside);
        match project.folder(base) {
            Some(folder) => {
                scopes.add(&canonicalize(&folder.path)?, Some(folder), files()?)?;
            }
            None => scopes.add(base, None, files()?)?,
        }
        // Walking stops at other folders of the workspace.
        for folder in &project.folders {
            if folder.path != base && folder.path.starts_with(base) {
                scopes.add(&canonicalize(&folder.path)?, Some(folder), files()?)?;
            }
        }
    }
    if include.places.is_empty() || !include.names.is_empty() {
        let walked = |path: &Path| {
            scopes
                .found
                .iter()
                .any(|scope| path.starts_with(&scope.root))
        };
        let outside = open.filter(|path| project.folder(path).is_none() && !walked(path));
        let drives = outside.filter_map(|path| path.ancestors().last());
        for drive in drives.collect::<std::collections::BTreeSet<_>>() {
            scopes.add(drive, None, Files::new(drive, &include.names, &[])?)?;
            scopes.found.last_mut().unwrap().open = true;
        }
    }
    Ok(scopes.found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_of_extensions_have_only_their_open_files() {
        let tmp = tempfile::tempdir().unwrap();
        let here = crate::workspace::canonicalize(tmp.path()).unwrap();
        let far = crate::remote::provided::folder("memfs:/a").unwrap();
        let project = Project::open(vec![far.clone(), here.clone()]).unwrap();
        let scopes = scopes(&project, "", "", [].iter()).unwrap();
        let open: Vec<_> = scopes.iter().map(|scope| scope.open).collect();
        assert_eq!(open, [true, false]);
        assert!(scopes[0].has(&far.join("b.txt")) && scopes[1].has(&here.join("b.txt")));
    }

    #[test]
    fn the_home_folder_is_a_place() {
        let project = Project::empty("a1".into());
        let scopes = scopes(&project, "~/no notes/*.md", "", [].iter()).unwrap();
        let folder = std::env::home_dir().unwrap().join("no notes");
        assert_eq!(scopes.len(), 1);
        assert!(scopes[0].has(&normalize(folder.join("a.md"))));
        assert!(!scopes[0].has(&normalize(folder.join("a.txt"))));
        assert!(!scopes[0].open && scopes[0].folder.is_none());
    }
}
