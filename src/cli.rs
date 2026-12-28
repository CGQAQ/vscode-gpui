//! Resolve local paths before opening a window or starting any extensions.
mod argv;
mod begin;
pub(crate) mod develop;
pub(crate) mod extensions;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub(crate) mod helper;
mod options;
pub(crate) mod profile;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub(crate) mod routing;
mod session;
mod stdin;
mod there;
pub(crate) mod wait;
use crate::{
    document::Pos,
    workbench::windows::{
        wake::{self, Request},
        window_id,
    },
    workspace,
};
use anyhow::{Context as _, Result, ensure};
pub(crate) use argv::Args;
#[cfg(feature = "smoke")]
pub(crate) use begin::pretend;
pub(crate) use begin::{Begin, EXTENSIONS, begin};
pub(crate) use session::session;
#[cfg(any(test, feature = "smoke"))]
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum WindowMode {
    #[default]
    Default,
    /// Files without a folder. A window that is open can take them.
    Files,
    New,
    Reuse {
        explicit: bool,
    },
}

pub(crate) struct Launch {
    pub project: workspace::Project,
    pub files: Vec<StartupEditor>,
    pub extensions: Vec<PathBuf>,
    pub disable_extensions: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum StartupEditor {
    File(PathBuf, Option<Pos>),
    Diff(PathBuf, PathBuf),
    #[serde(skip)]
    Merge(Box<MergePaths>),
}

impl StartupEditor {
    /// The same for a window that has these schemes.
    pub fn of(self, schemes: &crate::remote::provided::Schemes) -> Self {
        match self {
            Self::File(path, position) => Self::File(schemes.own(&path), position),
            other => other,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MergePaths {
    pub current: PathBuf,
    pub incoming: PathBuf,
    pub base: PathBuf,
    pub result: PathBuf,
}

impl MergePaths {
    fn parse(paths: &[PathBuf]) -> Result<Self> {
        let [current, incoming, base, result] = paths else {
            anyhow::bail!("--merge requires exactly four files: CURRENT INCOMING BASE RESULT");
        };
        let input = |path: &Path| -> Result<PathBuf> {
            let path = resolve(path)?;
            ensure!(
                path.is_file(),
                "--merge expects a regular file at {}",
                path.display()
            );
            Ok(path)
        };
        let (current, incoming, base) = (input(current)?, input(incoming)?, input(base)?);
        // Canonicalize the parent, never a final link. A missing result is
        // created only by confirmed completion, never when parsing the CLI.
        let spelling = result.as_os_str().as_encoded_bytes();
        ensure!(
            !(spelling.ends_with(b"/") || cfg!(windows) && spelling.ends_with(b"\\")),
            "Expected a file as --merge RESULT"
        );
        let parent = result
            .parent()
            .context("Missing --merge result directory")?;
        let parent = resolve(if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        })?;
        ensure!(
            parent.is_dir() && !parent.iter().any(|part| part.eq_ignore_ascii_case(".git")),
            "Expected a regular working directory at {}",
            parent.display()
        );
        let leaf = result
            .file_name()
            .and_then(|s| s.to_str())
            .context("Invalid --merge result name")?;
        workspace::operations::validate_name(leaf)?;
        let result = parent.join(leaf);
        let result = match result.symlink_metadata() {
            Ok(meta) => {
                ensure!(
                    meta.is_file() && !meta.permissions().readonly(),
                    "--merge RESULT must be a writable regular file, not a link"
                );
                resolve(&result)?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => result,
            Err(e) => return Err(e.into()),
        };
        ensure!(
            ![&current, &incoming, &base].contains(&&result),
            "--merge RESULT must differ from all three inputs"
        );
        Ok(Self {
            current,
            incoming,
            base,
            result,
        })
    }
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
            Self::Merge(paths) => &paths.result,
        }
    }
}

impl Launch {
    #[cfg(any(test, feature = "smoke"))]
    pub fn from_args(args: impl IntoIterator<Item = OsString>) -> Result<Self> {
        Self::parse(args).map(|(launch, _)| launch)
    }

    #[cfg(any(test, feature = "smoke"))]
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<(Self, bool)> {
        Self::parse_window(args).map(|(launch, wait, _)| (launch, wait))
    }

    #[cfg(any(test, feature = "smoke"))]
    pub fn parse_window(
        args: impl IntoIterator<Item = OsString>,
    ) -> Result<(Self, bool, WindowMode)> {
        let args: Vec<_> = args.into_iter().collect();
        let asked = Asked::read(&Args::parse(&args))?;
        Ok((asked.launch, asked.wait, asked.mode))
    }
}

/// What the arguments of a start ask for.
pub(crate) struct Asked {
    pub launch: Launch,
    pub wait: bool,
    pub mode: WindowMode,
    /// The folders and the workspaces that somebody named.
    roots: Vec<PathBuf>,
}

/// How many files stand side by side.
fn sides(args: &Args) -> Option<usize> {
    match (args.has("diff"), args.has("merge")) {
        (true, _) => Some(2),
        (_, true) => Some(4),
        _ => None,
    }
}

fn is_workspace(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "code-workspace") && path.is_file()
}

impl Asked {
    pub fn read(args: &Args) -> Result<Self> {
        // Whoever works on an extension gets a window of its own for it.
        let develop = &session().develop;
        let new = args.has("new-window") || develop.is_on();
        let reuse = args.has("reuse-window") && !develop.is_on();
        let (diff, merge, goto) = (args.has("diff"), args.has("merge"), args.has("goto"));
        // Without the others, the ones that somebody works on still run.
        let disable_extensions = args.has("disable-extensions") && !develop.is_on();
        let extensions = args.all("extension");
        ensure!(
            !new || !reuse,
            "Choose either --new-window or --reuse-window"
        );
        ensure!(
            !reuse || (!diff && !merge && extensions.is_empty()),
            "--reuse-window opens files and folders, without --extension, --merge or --diff"
        );
        ensure!(!diff || !merge, "Choose either --diff or --merge");
        ensure!(
            !disable_extensions || extensions.is_empty(),
            "Choose either --extension or --disable-extensions"
        );

        // Look at all options before resolving even --extension. An
        // incompatible argument must never trigger a filesystem lookup.
        let mut extensions = extensions
            .iter()
            .map(|path| resolve(Path::new(path)))
            .collect::<Result<Vec<_>>>()?;
        extensions.extend(develop.paths.iter().cloned());
        if !args.there.is_empty() {
            return args.there.ask(args, extensions);
        }
        let resolve_path = |path: &Path| {
            #[cfg(windows)]
            if reuse {
                return routing::resolve_local(path);
            }
            resolve(path)
        };
        let mut targets = vec![];
        for path in &args.paths {
            let path = Path::new(path);
            targets.push(if goto {
                goto_target(path)
                    .with_context(|| format!("Invalid --goto target {}", path.display()))?
            } else {
                (path, None)
            });
        }
        let mut roots = Vec::new();
        let mut files = Vec::new();
        if let Some(count) = sides(args) {
            let mut named = vec![];
            for (path, _) in targets {
                if path.is_dir() {
                    roots.push(resolve(path)?);
                } else {
                    named.push(path.to_owned());
                }
            }
            // A workspace is a text here, unless there are files enough.
            while named.len() > count
                && let Some(at) = named.iter().position(|path| is_workspace(path))
            {
                roots.push(resolve(&named.remove(at))?);
            }
            files.push(if merge {
                StartupEditor::Merge(Box::new(MergePaths::parse(&named)?))
            } else {
                let [left, right] = named.as_slice() else {
                    anyhow::bail!("--diff requires exactly two files: LEFT RIGHT");
                };
                StartupEditor::Diff(side(left)?, side(right)?)
            });
        } else {
            for (path, position) in targets {
                if position.is_none() && (path.is_dir() || is_workspace(path)) {
                    roots.push(resolve_path(path)?);
                } else if reuse || path.try_exists().unwrap_or(true) {
                    let path = resolve_path(path)?;
                    ensure!(path.is_file(), "Expected a file at {}", path.display());
                    files.push(StartupEditor::File(path, position));
                } else {
                    files.push(StartupEditor::File(missing(path)?, position));
                }
            }
        }
        let mode = if reuse && !files.is_empty() && args.input.is_none() {
            WindowMode::Reuse {
                explicit: !roots.is_empty(),
            }
        } else if new {
            WindowMode::New
        } else if !reuse && roots.is_empty() && !files.is_empty() {
            WindowMode::Files
        } else {
            WindowMode::Default
        };
        let mut folders = roots.clone();
        if folders.is_empty() {
            // A file brings its folder. Standard input has none.
            let own = (files.iter().map(StartupEditor::path))
                .filter(|path| args.input.as_deref() != Some(path));
            let folder = own.filter_map(Path::parent).find(|folder| folder.is_dir());
            folders.extend(folder.map(Path::to_owned));
        }
        Ok(Self {
            launch: Launch {
                project: if folders.is_empty() {
                    workspace::Project::empty(window_id())
                } else {
                    workspace::Project::open_with(folders, resolve_path)?
                },
                files,
                extensions,
                disable_extensions,
            },
            wait: args.has("wait"),
            mode,
            roots,
        })
    }

    /// Whether its files can go to a window that is open. Whoever waits, and a
    /// start with options for its windows, need one of their own.
    pub fn takes_files(&self) -> bool {
        self.mode == WindowMode::Files
            && !self.wait
            && !self.launch.disable_extensions
            && self.launch.extensions.is_empty()
            && session().is_usual()
    }

    /// Whether a window that is open already took it. `--add` and `--remove`
    /// need one, and so does a folder with `--reuse-window`. Everything else
    /// opens its own.
    pub fn hand_over(&self, args: &Args, input: Option<&mut stdin::Input>) -> bool {
        let mut request = Request {
            forget: session().forgets,
            ..Default::default()
        };
        if args.has("add") || args.has("remove") {
            if self.roots.is_empty() || !self.roots.iter().all(|root| root.is_dir()) {
                return false;
            }
            if args.has("add") {
                request.add = self.roots.clone();
            } else {
                request.remove = self.roots.clone();
            }
        } else if args.has("reuse-window") && self.mode == WindowMode::Default {
            request.open = self.roots.clone();
            request.place = self.launch.project.place.clone();
        } else {
            return false;
        }
        if self.wait {
            return false;
        }
        if let Some(input) = input {
            input.finish();
        }
        self.ask(request)
    }

    /// The window that was used last, for `--reuse-window` if none has the
    /// folder of these files.
    pub fn last_window(&self) -> bool {
        // The one that waits has a window for itself.
        !self.wait
            && self.ask(Request {
                open: self.roots.clone(),
                forget: session().forgets,
                ..Default::default()
            })
    }

    fn ask(&self, mut request: Request) -> bool {
        for file in &self.launch.files {
            let StartupEditor::File(path, position) = file else {
                return false;
            };
            request.files.push((path.clone(), *position));
        }
        wake::ask(&request)
    }
}

/// Whether nothing is asked for, except how the windows of the last time open.
pub(crate) fn is_bare(args: &Args) -> bool {
    let names = [
        "new-window",
        "wait",
        "extension",
        "diff",
        "merge",
        "add",
        "remove",
    ];
    args.paths.is_empty() && args.there.is_empty() && !names.iter().any(|name| args.has(name))
}

fn resolve(path: &Path) -> Result<PathBuf> {
    workspace::canonicalize(path).with_context(|| format!("Cannot open {}", path.display()))
}

/// The full name of a file that isn't there yet.
fn missing(path: &Path) -> Result<PathBuf> {
    let spelling = path.as_os_str().as_encoded_bytes();
    let folder = spelling.ends_with(b"/") || cfg!(windows) && spelling.ends_with(b"\\");
    ensure!(!folder, "Cannot open {}", path.display());
    let path = workspace::normalize(std::path::absolute(path)?);
    let name = path.file_name().and_then(|name| name.to_str());
    let name = name.with_context(|| format!("Cannot open {}", path.display()))?;
    workspace::operations::validate_name(name)?;
    let folder = path.parent().map(workspace::canonicalize);
    Ok(match folder {
        Some(Ok(folder)) => folder.join(name),
        _ => path,
    })
}

/// One file of a comparison.
fn side(path: &Path) -> Result<PathBuf> {
    // Git names the missing side of a new or deleted file so.
    let null = path == Path::new("/dev/null")
        || cfg!(windows) && path.as_os_str().eq_ignore_ascii_case("nul");
    if null {
        return nothing(&crate::workbench::data_folder()?);
    }
    let path = resolve(path)?;
    ensure!(
        path.is_file(),
        "--diff expects a file at {}",
        path.display()
    );
    Ok(path)
}

/// A file without any text.
fn nothing(folder: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let path = folder.join("null");
    std::fs::write(&path, "")?;
    resolve(&path)
}

// Look for coordinates only after the final path separator. Drive letters,
// UNC paths and colons in parent directory names must survive unchanged.
pub(crate) fn goto_target(path: &Path) -> Result<(&Path, Option<Pos>)> {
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
        assert!(parse(["--goto", &format!("{ext}:2")]).is_err());
        assert!(parse(["--extension", ext, "--disable-extensions"]).is_err());
        assert!(parse(["-d", a]).is_err());
        assert!(parse(["-r", "--diff", a, b]).is_err());
        assert!(parse(["-d", "-m", a, b, a, b]).is_err());
        assert!(parse(["-n", "-r", a]).is_err());
        // A line means nothing to a comparison, and a folder stands beside it.
        let line = format!("{b}:7");
        let launch = parse(["--diff", "-g", a, &line, ext])?;
        assert_eq!(
            launch.files,
            vec![StartupEditor::Diff(left.clone(), right.clone())]
        );
        assert_eq!(launch.project.folders[0].path, root);
        fs::write(&left, r#"{"folders":[{"path":"."}]}"#)?;
        let launch = parse(["--diff", b, a, b])?;
        assert_eq!(launch.project.file.as_ref(), Some(&left));
        assert_eq!(
            launch.files,
            vec![StartupEditor::Diff(right.clone(), right.clone())]
        );
        let plain = parse(["--disable-extensions", "--", b])?;
        assert_eq!(plain.files, vec![StartupEditor::File(right, None)]);
        Ok(())
    }

    #[test]
    fn a_file_that_is_not_there_keeps_its_name() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = resolve(temp.path())?;
        let new = root.join("new λ.txt");
        let launch = parse(["--goto", &format!("{}:7:2", new.display())])?;
        let position = Pos {
            line: 6,
            character: 1,
        };
        assert_eq!(launch.files, vec![StartupEditor::File(new, Some(position))]);
        assert_eq!(launch.project.folders[0].path, root);
        // Its folder can be missing too.
        let deep = root.join("one").join("two.txt");
        let launch = parse([deep.to_str().unwrap()])?;
        assert_eq!(launch.files, vec![StartupEditor::File(deep, None)]);
        assert!(launch.project.is_empty());
        for wrong in ["missing/", "a\0b"] {
            let path = root.join(wrong);
            assert!(parse([path.to_str().unwrap()]).is_err(), "{wrong}");
        }
        assert_eq!(fs::read_dir(&root)?.count(), 0);
        Ok(())
    }

    #[test]
    fn standard_input_brings_no_folder() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = resolve(temp.path())?;
        let input = root.join("input");
        fs::write(&input, "text")?;
        let read = |more: &[&Path]| {
            let mut args = Args::parse(&[input.clone().into_os_string()]);
            args.input = Some(input.clone());
            args.paths.extend(more.iter().map(|path| path.into()));
            Asked::read(&args)
        };
        let launch = read(&[])?.launch;
        assert_eq!(launch.files, vec![StartupEditor::File(input.clone(), None)]);
        assert!(launch.project.is_empty());
        let folder = root.join("folder");
        fs::create_dir(&folder)?;
        let asked = read(&[&folder.join("a.txt")])?;
        assert_eq!(asked.launch.project.folders[0].path, folder);
        assert!(asked.launch.files.len() == 2 && asked.roots.is_empty());
        assert_eq!(read(&[&folder])?.roots, [folder]);
        Ok(())
    }

    #[test]
    fn only_a_start_without_a_wish_brings_the_last_windows_back() {
        let bare = |text: &str| {
            let args: Vec<_> = text.split_whitespace().map(OsString::from).collect();
            is_bare(&Args::parse(&args))
        };
        for args in [
            "",
            "--disable-extensions",
            "--profile A",
            "--log info",
            "-r",
        ] {
            assert!(bare(args), "{args}");
        }
        for args in ["a", "-n", "--wait", "--extension x"] {
            assert!(!bare(args), "{args}");
        }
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
    }
    let (_, wait) = Launch::parse(["--".into(), name])?;
    assert!(!wait);
    Ok(())
}

#[cfg(test)]
#[test]
fn merge_has_exactly_four_distinct_roles_and_never_creates_the_output() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = resolve(dir.path())?;
    let output = root.join("destination");
    std::fs::create_dir(&output)?;
    let current = root.join("old λ file");
    let incoming = root.join("incoming.txt");
    let base = root.join("base.code-workspace");
    for path in [&current, &incoming, &base] {
        std::fs::write(path, "sample")?;
    }
    let result = output.join("new result.txt");
    let paths = [&current, &incoming, &base, &result].map(|p| p.as_os_str().to_owned());
    for flag in ["--merge", "-m"] {
        let mut args = vec![flag.into(), "--disable-extensions".into(), "-w".into()];
        args.extend(paths.clone());
        let (launch, wait) = Launch::parse(args.clone())?;
        assert!(wait && launch.disable_extensions);
        assert_eq!(launch.project.folders[0].path, output);
        assert!(
            matches!(launch.files.as_slice(),[StartupEditor::Merge(files)] if files.current==current && files.incoming==incoming && files.base==base && files.result==result)
        );
        for bad in ["-d", "-r", "extra"] {
            let mut invalid = args.clone();
            invalid.push(bad.into());
            assert!(Launch::parse(invalid).is_err());
        }
        args.pop();
        assert!(Launch::parse(args.clone()).is_err());
        for bad in [&root, &base, &current, &output.join("missing/result")] {
            let mut invalid = args.clone();
            invalid.push(bad.as_os_str().to_owned());
            assert!(Launch::parse(invalid).is_err());
        }
        assert!(!result.exists());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&incoming, &result)?;
        assert!(MergePaths::parse(&[current, incoming, base, result]).is_err());
    }
    Ok(())
}
