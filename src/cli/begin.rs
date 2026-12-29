//! The beginning of a start. What needs no window is done here.
use super::{
    argv::Args,
    develop::Develop,
    extensions, options,
    session::Session,
    stdin::{self, Input},
    there::There,
};
use crate::{remote, terminal, workbench::windows::wake, workspace};
use anyhow::{Context as _, Result, bail};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
};

/// Where everything of the user is, and where only the extensions are.
const DATA: &str = "CODE_GPUI_DATA_DIR";
pub(crate) const EXTENSIONS: &str = "CODE_GPUI_EXTENSIONS_DIR";

pub(crate) enum Begin {
    /// Nothing is left to do. The number is the exit code.
    Done(i32),
    Open(Box<Args>, Option<Input>),
}

/// Take the options apart and do what comes before a window. Only `main` calls
/// this, before it starts any thread. The window of `--wait` is a `worker`: its
/// client has said everything already.
pub(crate) fn begin(raw: &[OsString], worker: bool) -> Result<Begin> {
    let mut args = Args::parse(raw);
    #[cfg(windows)]
    without_quotes(&mut args.paths);
    if worker {
        args.input = stdin::announced();
    } else {
        if args.has("help") || args.has("version") {
            warn(&args.warnings);
            if args.has("help") {
                println!("{}", options::help(columns()));
            } else {
                println!("Code GPUI {}", env!("CARGO_PKG_VERSION"));
            }
            return Ok(Begin::Done(0));
        }
        if let Some(shell) = args.text("locate-shell-integration-path") {
            println!("{}", script(&shell)?.display());
            return Ok(Begin::Done(0));
        }
        move_data(&args)?;
        if let Some(code) = extensions::run(raw) {
            return Ok(Begin::Done(code));
        }
        warn(&args.warnings);
        let first = args.paths.first().and_then(|word| word.to_str());
        if let Some(word) = first
            && let Some(why) = options::subcommand(word)
            && !Path::new(word).exists()
        {
            bail!("'{word}' is a command of VS Code only. {why}");
        }
        if args.has("status") {
            let reports = wake::reports();
            if reports.is_empty() {
                println!(
                    "Warning: The --status argument can only be used if Code GPUI is already running. Please run it again after Code GPUI has started."
                );
            }
            println!("{}", reports.join("\n\n"));
            return Ok(Begin::Done(0));
        }
    }
    if let Some(locale) = args.text("locale") {
        set("CODE_GPUI_LOCALE", OsStr::new(&locale));
    }
    #[cfg(target_os = "linux")]
    if let Some(store) = args.text("password-store") {
        set("CODE_GPUI_PASSWORD_STORE", OsStr::new(&store));
    }
    if args.has("open-url") {
        // The system starts the app like this for a link.
        let links = std::mem::take(&mut args.paths).into_iter();
        let links = links.filter_map(|link| link.into_string().ok()).collect();
        args.links = wake::links(links);
        if args.links.is_empty() {
            return Ok(Begin::Done(0));
        }
    }
    name_addresses(&mut args)?;
    // This can start a thread. After it, no variable changes any more.
    let mut input = None;
    if args.paths.iter().any(|path| path == "-") {
        if !worker {
            input = stdin::read()?;
            args.input = input.as_ref().map(|input| input.path.clone());
        }
        put_input(&mut args);
    }
    let (mut session, wrong) = Session::read(&args);
    if !worker {
        warn(&wrong);
    }
    session.develop(Develop::read(&args)?);
    session.begin();
    Ok(Begin::Open(args.into(), input))
}

/// Take over the options that a workflow gives itself.
#[cfg(feature = "smoke")]
pub(crate) fn pretend(raw: &[OsString]) -> Result<super::Launch> {
    let args = Args::parse(raw);
    let (mut session, wrong) = Session::read(&args);
    anyhow::ensure!(args.warnings.is_empty() && wrong.is_empty());
    session.develop(Develop::read(&args)?);
    session.begin();
    Ok(super::Asked::read(&args)?.launch)
}

fn warn(lines: &[String]) {
    lines.iter().for_each(|line| eprintln!("{line}"));
}

/// How wide the help can be.
fn columns() -> usize {
    let columns = env::var("COLUMNS").ok().and_then(|text| text.parse().ok());
    columns.unwrap_or(80).clamp(40, 200)
}

fn set(name: &str, value: &OsStr) {
    // SAFETY: `begin` runs before any other thread exists.
    unsafe { env::set_var(name, value) };
}

/// `--user-data-dir`, `--extensions-dir` and `--transient`.
fn move_data(args: &Args) -> Result<()> {
    let folder = |path: PathBuf| -> Result<PathBuf> {
        let path = std::path::absolute(path)?;
        fs::create_dir_all(&path).with_context(|| format!("Cannot use {}", path.display()))?;
        Ok(path)
    };
    if args.has("transient") {
        let parent = tempfile::Builder::new().prefix("code-gpui-").tempdir()?;
        let parent = parent.keep();
        let data = folder(parent.join("data"))?;
        let extensions = folder(parent.join("extensions"))?;
        println!(
            "State is temporarily stored. Relaunch this state with: code-gpui --user-data-dir \"{}\" --extensions-dir \"{}\"",
            data.display(),
            extensions.display()
        );
        set(DATA, data.as_os_str());
        set(EXTENSIONS, extensions.as_os_str());
        return Ok(());
    }
    for (name, variable) in [("user-data-dir", DATA), ("extensions-dir", EXTENSIONS)] {
        if let Some(path) = args.all(name).first() {
            set(variable, folder(path.into())?.as_os_str());
        }
    }
    Ok(())
}

/// The script that a shell can load for itself.
fn script(shell: &str) -> Result<PathBuf> {
    let name = match shell {
        "bash" => "shellIntegration-bash.sh",
        "pwsh" => "shellIntegration.ps1",
        "zsh" => "zsh/.zshrc",
        "fish" => "shellIntegration.fish",
        _ => bail!("Error using --locate-shell-integration-path: Invalid shell type"),
    };
    let file = terminal::integration::scripts().map(|dir| dir.join(name));
    let file = file.and_then(|file| workspace::canonicalize(&file).ok());
    file.context("The scripts for shells are missing")
}

/// The menu of Explorer hands over a drive as `"C:\"`. For Windows, the
/// quote at its end is part of the path.
#[cfg(windows)]
fn without_quotes(paths: &mut [OsString]) {
    for path in paths {
        let plain = path.to_str().and_then(|text| text.strip_suffix('"'));
        let Some(mut plain) = plain.map(str::to_owned) else {
            continue;
        };
        if plain.ends_with(':') {
            plain.push('\\');
        }
        *path = plain.into();
    }
}

/// Paths can come as addresses too, and `--remote` takes them elsewhere.
fn name_addresses(args: &mut Args) -> Result<()> {
    let goto = args.has("goto");
    let mut there = There::default();
    if let Some(place) = args.text("remote").filter(|place| !place.is_empty()) {
        let paths = std::mem::take(&mut args.paths).into_iter();
        let paths = paths.map(|path| path.to_string_lossy().into_owned());
        there.remote(&place, paths.collect(), goto)?;
    }
    let mut paths = vec![];
    for name in ["folder-uri", "file-uri"] {
        for address in args.all(name) {
            let text = address.to_string_lossy();
            if remote::provided::folder(&text).is_some() {
                there.address(&text, name == "folder-uri", goto)?;
                continue;
            }
            paths.push(of_address(&text)?.into_os_string());
        }
    }
    args.there = there;
    args.paths.splice(..0, paths);
    Ok(())
}

pub(super) fn of_address(text: &str) -> Result<PathBuf> {
    let url = url::Url::parse(text).with_context(|| format!("Invalid address {text}"))?;
    match url.scheme() {
        "file" => {
            let path = url.to_file_path();
            path.map_err(|()| anyhow::anyhow!("Invalid address {text}"))
        }
        _ => bail!("Invalid address {text}"),
    }
}

/// The file with the text of standard input takes the place of `-`.
fn put_input(args: &mut Args) {
    let mut input = args.input.clone();
    args.paths.retain_mut(|path| {
        if path != "-" {
            return true;
        }
        match input.take() {
            Some(file) => {
                *path = file.into_os_string();
                true
            }
            None => false,
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_become_the_first_paths() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("a λ b.txt");
        let folder = String::from(url::Url::from_file_path(dir.path()).unwrap());
        let address = String::from(url::Url::from_file_path(&file).unwrap());
        let raw = [
            "x",
            "--file-uri",
            &format!("{address}:3:4"),
            "--folder-uri",
            &folder,
        ];
        let mut args = Args::parse(&raw.map(OsString::from));
        name_addresses(&mut args)?;
        let line = format!("{}:3:4", file.display());
        assert_eq!(
            args.paths,
            [dir.path().as_os_str(), OsStr::new(&line), OsStr::new("x")]
        );
        for wrong in ["a.txt", "untitled:a"] {
            assert!(of_address(wrong).is_err(), "{wrong}");
        }
        let raw = [
            "/a.txt",
            "--remote",
            "ssh+box",
            "--folder-uri",
            "vscode-remote://ssh%2Bbox/x",
        ];
        let mut args = Args::parse(&raw.map(OsString::from));
        name_addresses(&mut args)?;
        assert!(args.warnings.is_empty() && args.paths.is_empty() && !args.there.is_empty());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn a_drive_from_explorer_has_no_quote() {
        let mut paths = [r#"D:""#, r#"D:\a b""#, r"D:\a.txt"].map(OsString::from);
        without_quotes(&mut paths);
        assert_eq!(paths, [r"D:\", r"D:\a b", r"D:\a.txt"]);
    }

    #[test]
    fn standard_input_stands_where_the_dash_was() {
        let mut args = Args::parse(&["a", "-", "b", "-"].map(OsString::from));
        args.input = Some("stdin".into());
        put_input(&mut args);
        assert_eq!(args.paths, ["a", "stdin", "b"]);
        args.paths = vec!["-".into()];
        args.input = None;
        put_input(&mut args);
        assert!(args.paths.is_empty());
    }

    #[test]
    fn each_shell_has_a_script() {
        if terminal::integration::scripts().is_none() {
            // The build of the extension host makes them.
            return;
        }
        for shell in ["bash", "pwsh", "zsh", "fish"] {
            assert!(script(shell).unwrap().is_file(), "{shell}");
        }
        assert!(script("cmd").is_err());
    }
}
