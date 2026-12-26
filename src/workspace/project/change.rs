//! A folder edit may span a trust prompt. Guard both the roots being removed
//! and the incoming paths, including the link spellings supplied by the caller.
use super::{Folder, Project, basename, one_kind};
use crate::{
    disk::kept,
    jsonc::{
        edit::{self, Step},
        end, member, skip,
    },
    remote::{self, provided},
    workspace::canonicalize,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

const LIMIT: u64 = 2 * 1024 * 1024;

#[derive(Debug)]
pub struct FolderChange {
    pub project: Project,
    original: Project,
    proposed: Project,
    roots: Vec<Root>,
    config: Option<Config>,
}

#[derive(Debug, PartialEq, Eq)]
struct Identity {
    #[cfg(any(unix, windows))]
    id: (u64, u64),
    created: Option<SystemTime>,
}

impl Identity {
    fn read(_path: &Path, metadata: &fs::Metadata) -> Result<Self> {
        #[cfg(unix)]
        let id = {
            use std::os::unix::fs::MetadataExt;
            (metadata.dev(), metadata.ino())
        };
        #[cfg(windows)]
        let id = {
            let info = winapi_util::file::information(winapi_util::Handle::from_path_any(_path)?)?;
            (info.volume_serial_number(), info.file_index())
        };
        Ok(Self {
            #[cfg(any(unix, windows))]
            id,
            created: metadata.created().ok(),
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Root {
    requested: PathBuf,
    canonical: PathBuf,
    /// Nobody knows it for a folder elsewhere.
    identity: Option<Identity>,
}

impl Root {
    fn read(path: &Path) -> Result<Self> {
        if remote::is(path) {
            return Ok(Self {
                requested: path.to_owned(),
                canonical: path.to_owned(),
                identity: None,
            });
        }
        ensure!(path.is_absolute(), "Expected an absolute folder path");
        let canonical =
            canonicalize(path).with_context(|| format!("Cannot open folder {}", path.display()))?;
        let metadata = fs::symlink_metadata(&canonical)?;
        ensure!(metadata.is_dir(), "Expected a folder at {}", path.display());
        ensure!(
            canonical.to_str().is_some(),
            "Workspace paths must be Unicode"
        );
        Ok(Self {
            requested: path.to_owned(),
            identity: Some(Identity::read(&canonical, &metadata)?),
            canonical,
        })
    }
}

impl FolderChange {
    /// The file of the workspace names these folders already.
    pub fn follow(current: &Project, project: Project) -> Result<Self> {
        let folders = current.folders.iter().chain(&project.folders);
        let roots = folders.map(|folder| Root::read(&folder.path));
        Ok(Self {
            original: current.clone(),
            proposed: project.clone(),
            roots: roots.collect::<Result<_>>()?,
            project,
            config: None,
        })
    }

    /// Whether the file of the workspace has to change.
    pub fn writes(&self) -> bool {
        self.config.is_some()
    }

    pub fn plan(
        current: &Project,
        index: usize,
        delete_count: usize,
        additions: Vec<(PathBuf, Option<String>)>,
    ) -> Result<Self> {
        let len = current.folders.len();
        ensure!(
            index <= len && delete_count <= len - index,
            "Invalid workspace folder range"
        );
        let mut project = current.clone();
        let mut roots = Vec::new();
        for folder in &current.folders {
            let root = Root::read(&folder.path)?;
            ensure!(
                root.canonical == folder.path,
                "The original workspace path changed"
            );
            roots.push(root);
        }
        let mut inserted = Vec::new();
        for (path, name) in additions {
            // An extension can name a scheme that is new here.
            let provided = path.to_str().and_then(provided::folder);
            let root = Root::read(&provided.unwrap_or(path))?;
            let name = match name {
                Some(name) => {
                    let trimmed = name.trim();
                    ensure!(
                        !trimmed.is_empty()
                            && !name.chars().any(char::is_control)
                            && !matches!(trimmed, "." | "..")
                            && !trimmed.contains(['/', '\\']),
                        "Invalid workspace folder name"
                    );
                    trimmed.to_owned()
                }
                None => current
                    .folders
                    .iter()
                    .find(|f| f.path == root.canonical)
                    .map_or_else(|| basename(&root.canonical), |f| f.name.clone()),
            };
            ensure!(
                !name.trim().is_empty() && !name.chars().any(char::is_control),
                "Invalid workspace folder name"
            );
            inserted.push(Folder {
                path: root.canonical.clone(),
                name,
            });
            roots.push(root);
        }
        project
            .folders
            .splice(index..index + delete_count, inserted);
        ensure!(
            !project.folders.is_empty() || project.file.is_some(),
            "Keep at least one workspace folder"
        );
        ensure!(
            project != *current,
            "The workspace folder list is unchanged"
        );
        // Without a folder the window stays with its computer.
        let place = current.authority().filter(|_| project.folders.is_empty());
        project.place = place.map(str::to_owned);
        one_kind(&project.folders, project.place.as_deref())?;
        let mut unique = HashSet::new();
        for folder in &project.folders {
            ensure!(
                unique.insert(provided::plain(&folder.path)),
                "Duplicate workspace folder: {}",
                remote::label(&folder.path)
            );
        }
        let config = current
            .file
            .as_deref()
            .map(|path| Config::plan(path, current, &project))
            .transpose()?;
        let plan = Self {
            original: current.clone(),
            proposed: project.clone(),
            project,
            roots,
            config,
        };
        plan.validate(current)?;
        Ok(plan)
    }

    pub fn validate(&self, current: &Project) -> Result<()> {
        ensure!(
            current == &self.original && self.project == self.proposed,
            "The workspace folder list changed"
        );
        for root in &self.roots {
            ensure!(
                Root::read(&root.requested)? == *root,
                "Workspace folder changed: {}",
                remote::label(&root.requested)
            );
        }
        if let Some(config) = &self.config {
            let file = current.file.as_ref().context("Missing workspace file")?;
            // A relative folder or file URI may now resolve through a different
            // symlink even though the workspace file's bytes haven't changed.
            ensure!(
                Project::open(vec![file.clone()])? == plain(current),
                "The configured workspace folders changed"
            );
            let (identity, text) = read_config(file)?;
            ensure!(
                identity == config.identity && text == config.original,
                "The workspace file changed on disk"
            );
        }
        Ok(())
    }

    pub fn persist(&self, current: &Project) -> Result<()> {
        self.validate(current)?;
        let Some(config) = &self.config else {
            return Ok(());
        };
        let file = current.file.as_ref().context("Missing workspace file")?;
        if remote::is(file) {
            // Everybody here reads it now. The window brings it there.
            return kept::change(file, config.updated.clone().into_bytes());
        }
        let mut temp =
            tempfile::NamedTempFile::new_in(file.parent().context("Missing workspace directory")?)?;
        temp.write_all(config.updated.as_bytes())?;
        temp.as_file()
            .set_permissions(fs::metadata(file)?.permissions())?;
        temp.as_file().sync_all()?;
        self.validate(current)?;
        crate::long_path::persist(temp, file)?;
        Ok(())
    }
}

/// The project as its file has it.
pub(super) fn plain(project: &Project) -> Project {
    let mut project = project.clone();
    for folder in &mut project.folders {
        folder.path = provided::plain(&folder.path);
    }
    project
}

/// The entry in a workspace file in `dir`. As in VS Code, what isn't a file
/// has its address there.
pub fn entry(folder: &Folder, dir: &Path) -> Result<Value> {
    let beside = remote::authority(dir).is_some() && remote::together(dir, &folder.path);
    let mut value = if let Some(path) = remote::way(dir, &folder.path).filter(|_| beside) {
        json!({"path": path})
    } else if let Some(uri) = remote::uri(&folder.path) {
        json!({"uri": uri})
    } else {
        let path = folder.path.strip_prefix(dir).unwrap_or(&folder.path);
        let path = if path.as_os_str().is_empty() {
            Path::new(".")
        } else {
            path
        };
        json!({"path": path.to_str().context("Workspace paths must be Unicode")?})
    };
    if folder.name != basename(&folder.path) {
        value["name"] = json!(folder.name);
    }
    Ok(value)
}

#[derive(Debug)]
struct Config {
    original: String,
    /// Nobody knows it for a file elsewhere.
    identity: Option<Identity>,
    updated: String,
}

fn read_config(path: &Path) -> Result<(Option<Identity>, String)> {
    if remote::is(path) {
        let text = kept::text(path).context("The workspace file isn't here yet.")??;
        return Ok((None, text));
    }
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && canonicalize(path)? == path,
        "Expected a local workspace file"
    );
    ensure!(
        !meta.permissions().readonly(),
        "The workspace file is read-only"
    );
    ensure!(meta.len() <= LIMIT, "Workspace file exceeds 2 MiB");
    let mut text = String::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_string(&mut text)?;
    ensure!(text.len() as u64 <= LIMIT, "Workspace file exceeds 2 MiB");
    Ok((Some(Identity::read(path, &meta)?), text))
}

impl Config {
    fn plan(path: &Path, current: &Project, proposed: &Project) -> Result<Self> {
        let (identity, original) = read_config(path)?;
        let raw = original.trim_start_matches('\u{feff}');
        let plain = crate::jsonc::stripped(raw)?;
        let mut expected: Value = serde_json::from_slice(&plain)?;
        let old = expected["folders"]
            .as_array()
            .context("Expected a folders array")?;
        ensure!(
            old.len() == current.folders.len(),
            "Unexpected or duplicate workspace folders"
        );
        let range = member(&plain, "folders")?.context("Missing workspace folders")?;
        // Save the raw object and its leading comments with each root, even
        // when moving it. Keep the final trailing comma and array footer.
        let mut entries = HashMap::new();
        let mut at = range.start + 1;
        let mut separator = "";
        for (index, folder) in current.folders.iter().enumerate() {
            let start = skip(&plain, at);
            let stop = end(&plain, start)?;
            let before = &raw[at..start];
            if index == 0 {
                // Copy indentation only, never comments from the first entry.
                let trailing = &before[before.trim_end().len()..];
                separator = trailing.rfind('\n').map_or(trailing, |i| {
                    if trailing[..i].ends_with('\r') {
                        &trailing[i - 1..]
                    } else {
                        &trailing[i..]
                    }
                });
            }
            let comma = skip(&plain, stop);
            let after = if plain.get(comma) == Some(&b',') {
                at = comma + 1;
                &raw[stop..comma]
            } else {
                at = stop;
                ""
            };
            entries.insert(&folder.path, (index, before, start..stop, after));
        }
        let mut updated = original[..original.len() - raw.len() + range.start + 1].to_string();
        let mut values = Vec::new();
        for folder in &proposed.folders {
            if !values.is_empty() {
                updated.push(',');
            }
            if let Some((index, before, span, after)) = entries.remove(&folder.path) {
                let mut value = old[index].clone();
                let mut text = raw[span.clone()].to_string();
                if current.folders[index].name != folder.name {
                    value["name"] = json!(folder.name);
                    let name = serde_json::to_string(&folder.name)?;
                    if let Some(range) = member(&plain[span], "name")? {
                        text.replace_range(range, &name);
                    } else {
                        text.insert_str(1, &format!("\"name\":{name},"));
                    }
                }
                updated.push_str(before);
                updated.push_str(&text);
                updated.push_str(after);
                values.push(value);
            } else {
                let dir = path.parent().context("Missing workspace directory")?;
                let value = entry(folder, dir)?;
                updated.push_str(separator);
                updated.push_str(&value.to_string());
                values.push(value);
            }
            ensure!(
                updated.len() as u64 <= LIMIT,
                "Workspace file exceeds 2 MiB"
            );
        }
        updated.push_str(&raw[at..]);
        expected["folders"] = Value::Array(values);
        // VS Code needs the name of the computer to find the folders, unless
        // the file is beside them.
        let computer = match remote::is(path) {
            true => expected.get("remoteAuthority").cloned(),
            false => proposed.authority().map(|name| json!(name)),
        };
        if expected.get("remoteAuthority") != computer.as_ref() {
            let mark = original.len() - raw.len();
            let place = [Step::Key("remoteAuthority")];
            let text = edit::set(
                &updated[mark..],
                &place,
                computer.as_ref(),
                Default::default(),
            )?;
            updated.replace_range(mark.., &text);
            let all = expected.as_object_mut().context("Expected an object")?;
            all.remove("remoteAuthority");
            all.extend(computer.map(|name| ("remoteAuthority".into(), name)));
        }
        ensure!(
            updated.len() as u64 <= LIMIT,
            "Workspace file exceeds 2 MiB"
        );
        ensure!(
            crate::jsonc::jsonc(&updated)? == expected,
            "Could not safely update workspace folders"
        );
        Ok(Self {
            original,
            identity,
            updated,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots() -> Result<(tempfile::TempDir, PathBuf)> {
        let tmp = tempfile::tempdir()?;
        let base = canonicalize(tmp.path())?;
        for name in ["api", "web", "docs"] {
            fs::create_dir(base.join(name))?;
        }
        Ok((tmp, base))
    }

    #[test]
    fn saves_add_move_rename_remove_without_rewriting_workspace_settings() -> Result<()> {
        let (_dir, base) = roots()?;
        let file = base.join("demo.code-workspace");
        let web = url::Url::from_directory_path(base.join("web")).unwrap();
        let entry = format!(r#"{{ "uri": "{web}", "name":"Web", "extra":[1, "x,]"] }}"#);
        let raw = format!(
            r#"﻿{{ // workspace
  "settings": {{ "folders": ["unchanged"], "note": "// not a comment" }},
  "folders": [
    // API
    {{"path":"./api", "name": "A", /* owner */ "meta": true,}},
    {entry},
  ],
  "launch": {{"configurations":[]}},
}}
"#
        )
        .replace('\n', "\r\n");
        fs::write(&file, &raw)?;
        let original = Project::open(vec![file.clone()])?;
        let add = FolderChange::plan(&original, 1, 0, vec![(base.join("docs"), None)])?;
        assert_eq!(fs::read_to_string(&file)?, raw);
        add.persist(&original)?;
        assert_eq!(Project::open(vec![file.clone()])?, add.project);
        let saved = fs::read_to_string(&file)?;
        assert_eq!(
            saved,
            raw.replace(&entry, &format!("{{\"path\":\"docs\"}},\r\n    {entry}"))
        );
        let reorder = FolderChange::plan(
            &add.project,
            0,
            3,
            vec![
                (base.join("web"), None),
                (base.join("api"), Some("Service \"A\"".into())),
                (base.join("docs"), Some("Docs".into())),
            ],
        )?;
        reorder.persist(&add.project)?;
        assert_eq!(Project::open(vec![file.clone()])?, reorder.project);
        assert_eq!(reorder.project.folders[0].name, "Web");
        let remove = FolderChange::plan(&reorder.project, 2, 1, vec![])?;
        remove.persist(&reorder.project)?;
        assert_eq!(Project::open(vec![file.clone()])?, remove.project);
        let saved = fs::read_to_string(file)?;
        assert!(saved.starts_with(raw.split("\"folders\": [\r\n").next().unwrap()));
        assert!(saved.contains(&entry));
        assert!(saved.contains("// API\r\n"));
        assert!(
            saved.contains(r#""path":"./api", "name": "Service \"A\"", /* owner */ "meta": true,"#)
        );
        assert!(saved.ends_with("  \"launch\": {\"configurations\":[]},\r\n}\r\n"));
        assert!(!saved.replace("\r\n", "").contains('\n'));
        Ok(())
    }

    #[test]
    fn a_folder_of_an_extension_is_saved_as_its_address() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = canonicalize(tmp.path())?.join("demo.code-workspace");
        fs::write(&file, r#"{"folders":[{"uri":"memfs:/a"}]}"#)?;
        let first = Project::open(vec![file.clone()])?;
        let change = FolderChange::plan(&first, 1, 0, vec![("memfs:/b%20c".into(), None)])?;
        change.persist(&first)?;
        assert_eq!(Project::open(vec![file.clone()])?, change.project);
        assert!(fs::read_to_string(&file)?.contains(r#"{"uri":"memfs:/b%20c"}"#));
        for again in ["memfs:/a", "/"] {
            assert!(FolderChange::plan(&first, 1, 0, vec![(again.into(), None)]).is_err());
        }
        Ok(())
    }

    #[test]
    fn a_file_on_another_computer_names_folders_beside_it() -> Result<()> {
        let at = |path| remote::path("ssh+plans", path).unwrap();
        let file = at("/work/demo.code-workspace");
        kept::has(
            &file,
            "{\n  // Mine\n  \"folders\": [{\"path\": \"a\"}],\n  \"settings\": {}\n}\n",
        );
        let first = Project::open(vec![file.clone()])?;
        let new = ["/work/b c", "/other/d", "/work"].map(|path| (at(path), None));
        let more = FolderChange::plan(&first, 1, 0, new.to_vec())?;
        assert!(more.writes());
        more.persist(&first)?;
        let text = kept::text(&file).unwrap()?;
        assert!(text.starts_with("{\n  // Mine\n"), "{text}");
        assert_eq!(
            crate::jsonc::jsonc(&text)?,
            json!({
                "folders": [{"path": "a"}, {"path": "b c"}, {"path": "../other/d"}, {"path": "."}],
                "settings": {},
            })
        );
        assert_eq!(first.renewed(), Some(more.project.clone()));

        // What somebody else has written needs no change.
        let follow = FolderChange::follow(&first, more.project.clone())?;
        assert!(!follow.writes());
        follow.validate(&first)?;
        follow.persist(&first)?;
        assert_eq!(kept::text(&file).unwrap()?, text);
        assert!(FolderChange::plan(&first, 1, 0, vec![("memfs:/a".into(), None)]).is_err());
        Ok(())
    }

    #[test]
    fn folders_of_another_computer_keep_its_name_in_the_file() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = canonicalize(tmp.path())?.join("demo.code-workspace");
        let at = |path| remote::path("ssh+box", path).unwrap();
        fs::write(
            &file,
            "\u{feff}{\n  // Mine\n  \"folders\": [{\"uri\": \"vscode-remote://ssh%2Bbox/a\"}]\n}\n",
        )?;
        let first = Project::open(vec![file.clone()])?;
        let more = FolderChange::plan(&first, 1, 0, vec![(at("/b c"), None)])?;
        more.persist(&first)?;
        let text = fs::read_to_string(&file)?;
        assert!(text.starts_with("\u{feff}{\n  // Mine\n"), "{text}");
        let value = crate::jsonc::jsonc(&text)?;
        assert_eq!(value["remoteAuthority"], "ssh+box");
        assert_eq!(
            value["folders"][1],
            json!({"uri": "vscode-remote://ssh%2Bbox/b%20c"})
        );
        assert_eq!(Project::open(vec![file.clone()])?, more.project);

        // Without a folder the window is still on the other computer.
        let none = FolderChange::plan(&more.project, 0, 2, vec![])?;
        none.persist(&more.project)?;
        assert_eq!(none.project.authority(), Some("ssh+box"));
        assert_eq!(Project::open(vec![file.clone()])?, none.project);

        // Folders of this computer take the name away.
        let local = |place: &Project| {
            FolderChange::plan(
                place,
                0,
                place.folders.len(),
                vec![(tmp.path().into(), None)],
            )
        };
        let here = local(&none.project)?;
        here.persist(&none.project)?;
        assert_eq!(here.project.authority(), None);
        assert!(crate::jsonc::jsonc(&fs::read_to_string(&file)?)?["remoteAuthority"].is_null());
        assert_eq!(Project::open(vec![file])?, here.project);
        assert!(FolderChange::plan(&here.project, 1, 0, vec![(at("/a"), None)]).is_err());

        let single = Project::single(at("/a"));
        let both = FolderChange::plan(&single, 1, 0, vec![(at("/b"), None)])?;
        assert_eq!(both.project, Project::open(vec![at("/a"), at("/b")])?);
        assert!(FolderChange::plan(&single, 1, 0, vec![(at("/a"), None)]).is_err());
        let other = remote::path("ssh+other", "/a").unwrap();
        assert!(FolderChange::plan(&single, 1, 0, vec![(other, None)]).is_err());
        Ok(())
    }

    #[test]
    fn rejects_empty_unchanged_out_of_bounds_ambiguous_or_invalid_splices() -> Result<()> {
        let (_dir, base) = roots()?;
        let current = Project::open(vec![base.join("api")])?;
        let file = base.join("not-a-directory");
        fs::write(&file, "")?;
        for (index, count) in [(0, 1), (0, 0), (1, 1), (usize::MAX, 1), (0, usize::MAX)] {
            assert!(FolderChange::plan(&current, index, count, vec![]).is_err());
        }
        for path in [
            file,
            PathBuf::from("relative"),
            base.join("missing"),
            base.join("web/../api"),
        ] {
            assert!(FolderChange::plan(&current, 1, 0, vec![(path, None)]).is_err());
        }
        for name in ["", "  ", "name\n", "../dir", "..", "a\\b", "\0"] {
            assert!(
                FolderChange::plan(&current, 0, 0, vec![(base.join("web"), Some(name.into()))])
                    .is_err()
            );
        }
        assert!(
            FolderChange::plan(
                &current,
                0,
                0,
                vec![(base.join("web"), None), (base.join("web"), None)]
            )
            .is_err()
        );
        let plan = FolderChange::plan(&current, 1, 0, vec![(base.join("web"), None)])?;
        plan.persist(&current)?;
        assert!(plan.project.file.is_none());
        Ok(())
    }

    #[test]
    fn rejects_changed_aliases_and_replaced_incoming_or_outgoing_directories() -> Result<()> {
        let (_dir, base) = roots()?;
        let current = Project::open(vec![base.join("api")])?;
        let make = || FolderChange::plan(&current, 0, 1, vec![(base.join("web"), None)]);
        let mut plan = make()?;
        let mut changed = current.clone();
        changed.folders[0].name = "Changed".into();
        assert!(plan.validate(&changed).is_err());
        plan.project.folders[0].name = "Changed".into();
        assert!(plan.persist(&current).is_err());
        for name in ["web", "api"] {
            let plan = make()?;
            fs::rename(base.join(name), base.join(format!("old-{name}")))?;
            fs::create_dir(base.join(name))?;
            assert!(plan.validate(&current).is_err());
            assert!(plan.persist(&current).is_err());
        }
        Ok(())
    }

    #[test]
    fn stale_config_replacement_and_ambiguous_raw_folders_never_get_overwritten() -> Result<()> {
        let (_dir, base) = roots()?;
        let file = base.join("demo.code-workspace");
        let raw = r#"{"folders":[{"path":"api"}]}"#;
        fs::write(&file, raw)?;
        let current = Project::open(vec![file.clone()])?;
        let make = || FolderChange::plan(&current, 1, 0, vec![(base.join("web"), None)]);
        let initial = make()?;
        fs::rename(&file, base.join("old"))?;
        fs::write(&file, raw)?;
        assert!(initial.persist(&current).is_err());
        let next = make()?;
        let edited = r#"{"folders":[{"path":"api"}],"settings":{"x":true}}"#;
        fs::write(&file, edited)?;
        assert!(next.persist(&current).is_err());
        assert_eq!(fs::read_to_string(&file)?, edited);
        for bad in [
            r#"{"folders":[{"path":"api","name":"Renamed"}]}"#,
            r#"{"folders":[{"path":"api"},{"path":"./api"}]}"#,
            r#"{"folders":[],"folders":[{"path":"api"}]}"#,
        ] {
            fs::write(&file, bad)?;
            assert!(make().is_err());
            assert_eq!(fs::read_to_string(&file)?, bad);
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn symlink_aliases_cannot_duplicate_or_redirect_roots_during_approval() -> Result<()> {
        use std::os::unix::fs::symlink;
        let (_dir, base) = roots()?;
        let link = base.join("link");
        let file = base.join("demo.code-workspace");
        symlink("api", &link)?;
        fs::write(&file, r#"{"folders":[{"path":"link"}]}"#)?;
        let current = Project::open(vec![file.clone()])?;
        let add = |path| FolderChange::plan(&current, 1, 0, vec![(path, None)]);
        assert!(add(link.clone()).is_err());
        let next = base.join("next");
        symlink("web", &next)?;
        let plan = add(next.clone())?;
        assert_eq!(plan.project.folders[1].path, base.join("web"));
        fs::remove_file(&next)?;
        symlink("docs", &next)?;
        assert!(plan.validate(&current).is_err());
        let plan = add(next)?;
        fs::remove_file(&link)?;
        symlink("web", &link)?;
        assert!(plan.persist(&current).is_err());
        assert_eq!(
            fs::read_to_string(file)?,
            r#"{"folders":[{"path":"link"}]}"#
        );
        Ok(())
    }
}
