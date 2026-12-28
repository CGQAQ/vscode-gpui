//! Extensions that somebody works on. `--extensionDevelopmentPath` opens a
//! window of its own for them, and `--extensionTestsPath` runs their tests there.
use super::{argv::Args, begin::of_address};
use crate::workspace;
use anyhow::{Context as _, Result, ensure};
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    time::Duration,
};

/// Hears that all output of the last host has arrived.
static OUTPUT: Mutex<Option<mpsc::Receiver<()>>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct Develop {
    /// The folders of the extensions. A usual start has none.
    pub paths: Vec<PathBuf>,
    /// The module that runs their tests. The window closes after them.
    pub tests: Option<PathBuf>,
    /// Whether another program has started the window. It says over standard
    /// input what to do.
    pub led: bool,
    /// Whether that program is a debugger that holds the extensions. It hears
    /// over standard output where they run.
    pub debugged: bool,
    /// Whether the user's other extensions stay off.
    pub alone: bool,
}

impl Develop {
    pub const NONE: Self = Self {
        paths: vec![],
        tests: None,
        led: false,
        debugged: false,
        alone: false,
    };

    pub(super) fn read(args: &Args) -> Result<Self> {
        let mut paths = vec![];
        for value in args.all("extensionDevelopmentPath") {
            for path in extensions(&named(value)?)? {
                if !paths.contains(&path) {
                    paths.push(path);
                }
            }
        }
        let tests = args.all("extensionTestsPath").first();
        ensure!(
            tests.is_none() || !paths.is_empty(),
            "--extensionTestsPath needs --extensionDevelopmentPath with the folder of the extension"
        );
        // Node.js finds the module, so its name may have no ending.
        let tests = tests.map(|path| anyhow::Ok(std::path::absolute(named(path)?)?));
        let on = !paths.is_empty();
        let led = on && args.has("debugId");
        let inspected = args.has("inspect-extensions") || args.has("inspect-brk-extensions");
        Ok(Self {
            paths,
            tests: tests.transpose()?,
            led,
            debugged: led && inspected,
            alone: on && args.has("disable-extensions"),
        })
    }

    pub fn is_on(&self) -> bool {
        !self.paths.is_empty()
    }

    /// Whether what the extensions print goes to whoever has started the window.
    pub fn prints(&self) -> bool {
        (self.led || self.tests.is_some()) && !self.debugged
    }

    /// Whoever has the answer still reads what the extensions print.
    pub fn expect_output(&self) -> mpsc::Sender<()> {
        let (open, closed) = mpsc::channel();
        *OUTPUT.lock().unwrap() = Some(closed);
        open
    }

    /// The process must not end before the last line of its tests. A program
    /// that they leave behind can hold the output for ever.
    pub fn wait_for_output(&self) {
        if let Some(closed) = OUTPUT.lock().unwrap().take()
            && self.prints()
        {
            let _ = closed.recv_timeout(Duration::from_secs(3));
        }
    }

    /// Whether one of them is among those of a window.
    pub fn is_in(&self, extensions: &[PathBuf]) -> bool {
        self.paths.iter().any(|path| extensions.contains(path))
    }
}

fn named(value: &OsStr) -> Result<PathBuf> {
    match value.to_str() {
        Some(text) if text.starts_with("file:") => of_address(text),
        _ => Ok(value.into()),
    }
}

/// The extension of a folder, or those of the folders in it.
fn extensions(folder: &Path) -> Result<Vec<PathBuf>> {
    let is_one = |path: &PathBuf| path.join("package.json").is_file();
    let path = workspace::canonicalize(folder)
        .with_context(|| format!("Cannot open {}", folder.display()))?;
    if is_one(&path) {
        return Ok(vec![path]);
    }
    let inside = fs::read_dir(&path).with_context(|| format!("Cannot open {}", path.display()))?;
    let inside = inside.filter_map(|entry| Some(entry.ok()?.path()));
    let mut found: Vec<_> = inside.filter(is_one).collect();
    ensure!(
        !found.is_empty(),
        "{} has no package.json of an extension",
        path.display()
    );
    found.sort();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ffi::OsString, slice};

    fn read(args: &[&str]) -> Result<Develop> {
        let args: Vec<_> = args.iter().map(OsString::from).collect();
        Develop::read(&Args::parse(&args))
    }

    #[test]
    fn an_extension_opens_from_its_folder() -> Result<()> {
        assert_eq!(read(&["a.txt", "--disable-extensions"])?, Develop::NONE);
        let dir = tempfile::tempdir()?;
        let root = workspace::canonicalize(dir.path())?;
        let (one, two) = (root.join("one"), root.join("two λ"));
        for path in [&one, &two] {
            fs::create_dir(path)?;
            fs::write(path.join("package.json"), "{}")?;
        }
        fs::create_dir(root.join("docs"))?;

        let option = |path: &Path| format!("--extensionDevelopmentPath={}", path.display());
        let found = read(&[&option(&one)])?;
        assert_eq!(found.paths, slice::from_ref(&one));
        assert!(found.is_on() && !found.alone && !found.led && !found.prints());
        assert!(found.is_in(&[two.clone(), one.clone()]) && !found.is_in(slice::from_ref(&two)));
        // A folder of extensions stands for each of them, once.
        let found = read(&[&option(&two), &option(&root), "--disable-extensions"])?;
        assert_eq!(found.paths, [two.clone(), one.clone()]);
        assert!(found.alone);
        let address = String::from(url::Url::from_file_path(&two).unwrap());
        let found = read(&["--extensionDevelopmentPath", &address, "--debugId=x"])?;
        assert!(found.paths == [two] && found.led && !found.debugged && found.prints());

        for wrong in [root.join("docs"), root.join("three")] {
            assert!(read(&[&option(&wrong)]).is_err(), "{}", wrong.display());
        }
        assert!(read(&["--extensionDevelopmentPath=vscode-remote://ssh+box/x"]).is_err());
        Ok(())
    }

    #[test]
    fn tests_print_what_no_debugger_shows() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("package.json"), "{}")?;
        let path = format!("--extensionDevelopmentPath={}", dir.path().display());
        let tests = "--extensionTestsPath=out/test/suite/index";
        let found = read(&[&path, tests])?;
        assert!(found.prints() && found.tests.as_ref().unwrap().is_absolute());
        let found = read(&[&path, tests, "--debugId=1", "--inspect-brk-extensions=0"])?;
        assert!(found.led && found.debugged && !found.prints());
        assert!(read(&[tests]).is_err());
        Ok(())
    }
}
