//! Resolve local paths before opening a window or starting any extensions.
pub(crate) mod wait;
use crate::{document::Pos, workspace};
use anyhow::{Context as _, Result, ensure};
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};

const HELP: &str = "code-gpui [folders... | project.code-workspace] [files...] [options]

  -g, --goto FILE[:LINE[:CHARACTER]]...   Open files at one-based lines and UTF-16 columns
  -w, --wait                              Wait for requested editors (or a folder window) to close
  -d, --diff LEFT RIGHT                   Compare two local files in a read-only editor
      --disable-extensions                 Disable extensions for this window
      --extension DIRECTORY_OR_VSIX        Load a trusted extension (repeatable)
  -h, --help                               Show usage
  -V, --version                            Print version
      --                                   Treat remaining arguments as paths

Extensions run as your user. Only load trusted code in trusted workspaces.";

pub(crate) struct Launch {
    pub project: workspace::Project,
    pub files: Vec<StartupEditor>,
    pub extensions: Vec<PathBuf>,
    pub disable_extensions: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) enum StartupEditor {
    File(PathBuf, Option<Pos>),
    Diff(PathBuf, PathBuf),
}

impl From<PathBuf> for StartupEditor {
    fn from(path: PathBuf) -> Self {
        Self::File(path, None)
    }
}

impl StartupEditor {
    pub fn path(&self) -> &Path {
        match self {
            Self::File(path, _) | Self::Diff(path, _) => path,
        }
    }
}

impl Launch {
    #[cfg(any(test, feature = "smoke"))]
    pub fn from_args(args: impl IntoIterator<Item = OsString>) -> Result<Self> {
        Self::parse(args).map(|(launch, _)| launch)
    }

    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<(Self, bool)> {
        let mut wait = false;
        let mut args = args.into_iter();
        let mut paths = Vec::new();
        let mut extensions = Vec::new();
        let (mut disable_extensions, mut goto, mut diff) = (false, false, false);
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--version" | "-V") => {
                    println!("Code GPUI {}", env!("CARGO_PKG_VERSION"));
                    std::process::exit(0);
                }
                Some("--help" | "-h") => {
                    println!("{HELP}");
                    std::process::exit(0);
                }
                Some("--disable-extensions") => disable_extensions = true,
                Some("--extension") => {
                    let path = PathBuf::from(args.next().context("Missing --extension path")?);
                    extensions.push(resolve(&path)?);
                }
                Some("--goto" | "-g") => goto = true,
                Some("--wait" | "-w") => wait = true,
                Some("--diff" | "-d") => diff = true,
                Some("--") => {
                    paths.extend(args.map(PathBuf::from));
                    break;
                }
                Some(flag) if flag.starts_with('-') => {
                    anyhow::bail!("Unknown option {flag}. Use -- before paths starting with '-'");
                }
                _ => paths.push(PathBuf::from(arg)),
            }
        }
        ensure!(!goto || !diff, "Choose either --goto or --diff");
        ensure!(
            !disable_extensions || extensions.is_empty(),
            "Choose either --extension or --disable-extensions"
        );

        let mut roots = Vec::new();
        let mut files = Vec::new();
        if diff {
            let [left, right] = paths.as_slice() else {
                anyhow::bail!("--diff requires exactly two files: LEFT RIGHT");
            };
            let (left, right) = (resolve(left)?, resolve(right)?);
            for path in [&left, &right] {
                ensure!(
                    path.is_file(),
                    "--diff expects a file at {}",
                    path.display()
                );
            }
            files.push(StartupEditor::Diff(left, right));
        } else {
            for path in paths {
                let (path, position) = if goto {
                    goto_target(&path)
                        .with_context(|| format!("Invalid --goto target {}", path.display()))?
                } else {
                    (path.as_path(), None)
                };
                let path = resolve(path)?;
                if position.is_none()
                    && (path.is_dir()
                        || path.extension().is_some_and(|ext| ext == "code-workspace"))
                {
                    roots.push(path);
                } else {
                    ensure!(path.is_file(), "Expected a file at {}", path.display());
                    files.push(StartupEditor::File(path, position));
                }
            }
            ensure!(
                !goto || !files.is_empty(),
                "--goto requires FILE[:LINE[:CHARACTER]]"
            );
        }
        if roots.is_empty() {
            roots.push(match files.first().and_then(|file| file.path().parent()) {
                Some(parent) => parent.to_owned(),
                None => env::current_dir()?,
            });
        }
        Ok((
            Self {
                project: workspace::Project::open(roots)?,
                files,
                extensions,
                disable_extensions,
            },
            wait,
        ))
    }
}

fn resolve(path: &Path) -> Result<PathBuf> {
    workspace::canonicalize(path).with_context(|| format!("Cannot open {}", path.display()))
}

// Look for coordinates only after the final path separator. Drive letters,
// UNC paths and colons in parent directory names must survive unchanged.
fn goto_target(path: &Path) -> Result<(&Path, Option<Pos>)> {
    let raw = path
        .to_str()
        .context("--goto requires a Unicode file path")?;
    let start = raw.rfind(['/', '\\']).map_or(0, |i| i + 1);
    let Some((file, suffix)) = raw[start..].split_once(':') else {
        return Ok((path, None));
    };
    ensure!(!file.is_empty(), "Expected FILE[:LINE[:CHARACTER]]");
    let coordinate = |text: &str| -> Result<usize> {
        ensure!(
            text.bytes().all(|byte| byte.is_ascii_digit()),
            "Expected FILE[:LINE[:CHARACTER]]"
        );
        let number = text.parse::<u32>().context("Expected a positive integer")?;
        Ok(number
            .checked_sub(1)
            .context("Lines and characters start at 1")? as usize)
    };
    let (line, column) = suffix.split_once(':').unwrap_or((suffix, "1"));
    let position = Pos {
        line: coordinate(line)?,
        character: coordinate(column)?,
    };
    Ok((Path::new(&raw[..start + file.len()]), Some(position)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn parse<const N: usize>(args: [&str; N]) -> Result<Launch> {
        Launch::from_args(args.map(OsString::from))
    }

    #[test]
    fn goto_coordinates_keep_drive_letters_unc_paths_and_spaces() -> Result<()> {
        for path in [
            "a",
            "copy λ 😀.rs",
            "/repo:old/space here/a.js",
            r"C:\Program Files\test.rs",
            "c:/Program Files/test.rs",
            r"\\server\share\file.ts",
            r"\\?\C:\nested dir\test.rs",
        ] {
            assert_eq!(goto_target(Path::new(path))?, (Path::new(path), None));
            let line = format!("{path}:7");
            assert_eq!(
                goto_target(Path::new(&line))?,
                (
                    Path::new(path),
                    Some(Pos {
                        line: 6,
                        character: 0
                    })
                )
            );
            let column = format!("{path}:3:11");
            assert_eq!(
                goto_target(Path::new(&column))?,
                (
                    Path::new(path),
                    Some(Pos {
                        line: 2,
                        character: 10
                    })
                )
            );
        }
        for path in [
            ":3",
            "a:",
            "a::2",
            "a:1:",
            "a:1:2:3",
            "a:x",
            "a:1:2a",
            "a:0",
            "a:1:0",
            "a:-2",
            "a:+1",
            "a:4294967296",
        ] {
            assert!(goto_target(Path::new(path)).is_err(), "{path}");
        }
        Ok(())
    }

    #[test]
    fn goto_keeps_position_per_argument_and_the_explicit_workspace() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = resolve(temp.path())?;
        let folder = root.join("workspace");
        fs::create_dir(&folder)?;
        let workspace = root.join("sample.code-workspace");
        fs::write(&workspace, r#"{"folders":[{"path":"workspace"}]}"#)?;
        let file = root.join("outside file.rs");
        fs::write(&file, "one\nλ😀!\n")?;
        let project = workspace.to_str().unwrap();
        let path = file.to_str().unwrap();
        for flag in ["-g", "--goto"] {
            let launch = parse([
                project,
                flag,
                &format!("{path}:2:4"),
                "--disable-extensions",
                path,
            ])?;
            assert!(launch.disable_extensions);
            assert_eq!(launch.project.file.as_ref(), Some(&workspace));
            assert_eq!(launch.project.folders[0].path, folder);
            assert_eq!(
                launch.files,
                vec![
                    StartupEditor::File(
                        file.clone(),
                        Some(Pos {
                            line: 1,
                            character: 3
                        })
                    ),
                    StartupEditor::File(file.clone(), None),
                ]
            );
        }
        Ok(())
    }

    #[test]
    fn local_comparison_keeps_order_and_extensions_and_treats_projects_as_text() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = resolve(temp.path())?;
        let left = root.join("old notes.code-workspace");
        let right = root.join("new notes.txt");
        fs::write(&left, "old")?;
        fs::write(&right, "new")?;
        let (a, b, ext) = (
            left.to_str().unwrap(),
            right.to_str().unwrap(),
            root.to_str().unwrap(),
        );
        for flag in ["-d", "--diff"] {
            let launch = parse([flag, a, "--extension", ext, b])?;
            assert!(!launch.disable_extensions);
            assert_eq!(launch.extensions, vec![root.clone()]);
            assert_eq!(launch.project.folders[0].path, root);
            assert!(launch.project.file.is_none());
            assert_eq!(
                launch.files,
                vec![StartupEditor::Diff(left.clone(), right.clone())]
            );
        }
        assert!(parse(["--diff", a, ext]).is_err());
        assert!(parse(["--diff", a, b, b]).is_err());
        assert!(parse(["--goto", ext]).is_err());
        assert!(parse(["--goto", &format!("{ext}:2")]).is_err());
        assert!(parse(["--extension", ext, "--disable-extensions"]).is_err());
        assert!(parse(["--diff", a, "--goto", b]).is_err());
        assert!(parse(["-g"]).is_err());
        assert!(parse(["-d", a]).is_err());
        assert!(parse(["--extension"]).is_err());
        assert!(parse(["--goto", &format!("{a}.missing:7:2")]).is_err());
        let plain = parse(["--disable-extensions", "--", b])?;
        assert_eq!(plain.files, vec![StartupEditor::File(right, None)]);
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn wait_is_orthogonal_to_file_modes_and_does_not_consume_paths() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let root = resolve(scratch.path())?;
    let file = root.join("file with space.txt");
    std::fs::write(&file, "x")?;
    let name = file.as_os_str().to_owned();
    let dir = root.as_os_str().to_owned();
    for flag in ["-w", "--wait"] {
        let (folder, wait) = Launch::parse([flag.into(), dir.clone()])?;
        assert!(wait && folder.files.is_empty());
        let (files, wait) = Launch::parse([
            "--disable-extensions".into(),
            "-g".into(),
            flag.into(),
            format!("{}:1:2", file.display()).into(),
        ])?;
        assert!(wait && files.disable_extensions);
        assert_eq!(
            files.files,
            vec![StartupEditor::File(
                file.clone(),
                Some(Pos {
                    line: 0,
                    character: 1
                })
            )]
        );
        let (diff, wait) =
            Launch::parse([flag.into(), "--diff".into(), name.clone(), name.clone()])?;
        assert!(wait);
        assert_eq!(
            diff.files,
            vec![StartupEditor::Diff(file.clone(), file.clone())]
        );
        assert!(Launch::parse([flag.into(), "-d".into(), name.clone()]).is_err());
        assert!(Launch::parse([flag.into(), root.join("missing").into_os_string()]).is_err());
    }
    let (_, wait) = Launch::parse(["--".into(), name])?;
    assert!(!wait);
    Ok(())
}
