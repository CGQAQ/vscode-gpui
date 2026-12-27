//! Extensions from the command line, without a window. The words and the exit
//! codes are those of VS Code, so that scripts work with both.
//!
//! In a window, extensions belong to a folder or to a profile. The commands
//! change those that all profiles have, unless they name a profile or a folder.
mod install;
mod place;
mod registry;
mod remove;
#[cfg(test)]
mod tests;
pub(crate) mod there;

use super::argv::Args;
use crate::workspace;
use anyhow::Result;
use install::Options;
use place::{Package, Place, Store};
use registry::{OpenVsx, Registry};
use std::{
    ffi::OsString,
    io::Write,
    path::{Path, PathBuf},
};

const USE_ID: &str =
    "Make sure you use the full extension ID, including the publisher, e.g.: ms-dotnettools.csharp";

/// Those that extensions in the marketplace can have.
const CATEGORIES: [&str; 20] = [
    "ai",
    "azure",
    "chat",
    "data science",
    "debuggers",
    "extension packs",
    "education",
    "formatters",
    "keymaps",
    "language packs",
    "linters",
    "machine learning",
    "notebooks",
    "programming languages",
    "scm providers",
    "snippets",
    "testing",
    "themes",
    "visualization",
    "other",
];

/// The options that make a command of a start.
const COMMANDS: [&str; 5] = [
    "list-extensions",
    "install-extension",
    "uninstall-extension",
    "update-extensions",
    "locate-extension",
];

/// One command: what it works with, and where its words go.
struct Run<'a, R, S = Place> {
    place: S,
    registry: &'a R,
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
    /// Whether it installed something that wasn't there before.
    news: bool,
}

/// Do what these arguments say, if it needs no window. The number is the exit
/// code.
pub(crate) fn run(args: &[OsString]) -> Option<i32> {
    run_with(
        args,
        &OpenVsx,
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    )
}

fn run_with<R: Registry>(
    args: &[OsString],
    registry: &R,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Option<i32> {
    // Everything else belongs to the start of the app.
    let named = |arg: &OsString| {
        let text = arg.to_string_lossy();
        let name = text.strip_prefix("--");
        name.is_some_and(|name| COMMANDS.contains(&name.split('=').next().unwrap_or_default()))
    };
    if !args.iter().take_while(|arg| *arg != "--").any(named) {
        return None;
    }
    let args = Args::parse(args);
    if args.has("help") || args.has("version") {
        return None;
    }
    for warning in &args.warnings {
        let _ = writeln!(err, "{warning}");
    }
    let place = project(&args.paths, err)
        .and_then(|project| Place::find(args.text("profile").as_deref(), project.as_ref()));
    let done = place.and_then(|place| {
        let mut run = Run {
            place,
            registry,
            out,
            err,
            news: false,
        };
        run.command(&args)
    });
    Some(match done {
        Ok(done) => i32::from(!done),
        Err(error) => {
            let _ = writeln!(err, "{error:#}");
            1
        }
    })
}

/// The folder or the workspace of a command.
fn project(paths: &[OsString], err: &mut dyn Write) -> Result<Option<workspace::Project>> {
    let fits =
        |path: &Path| path.is_dir() || path.extension().is_some_and(|ext| ext == "code-workspace");
    let (good, bad): (Vec<PathBuf>, Vec<_>) =
        paths.iter().map(PathBuf::from).partition(|path| fits(path));
    for path in bad {
        let _ = writeln!(
            err,
            "Warning: '{}' is not a folder. Each extension needs an option of its own.",
            path.display()
        );
    }
    if good.is_empty() {
        return Ok(None);
    }
    workspace::Project::open(good).map(Some)
}

impl<R: Registry, S: Store> Run<'_, R, S> {
    /// Nobody may read this any more, which is no reason to stop.
    fn info(&mut self, text: impl AsRef<str>) {
        let _ = writeln!(self.out, "{}", text.as_ref());
    }

    fn error(&mut self, text: impl AsRef<str>) {
        let _ = writeln!(self.err, "{}", text.as_ref());
    }

    fn packages(&mut self) -> Result<Vec<Package>> {
        let (packages, problems) = self.place.packages()?;
        problems.iter().for_each(|problem| self.error(problem));
        Ok(packages)
    }

    fn installed(&mut self, id: &str) -> Result<Option<Package>> {
        let all = self.packages()?.into_iter();
        Ok({ all }.find(|package| package.is(id)))
    }

    fn list(&mut self, versions: bool, category: Option<&str>) -> Result<()> {
        let category = category.map(str::to_lowercase);
        match category.as_deref() {
            Some("") => {
                self.info("Possible Categories: ");
                CATEGORIES.iter().for_each(|name| self.info(name));
                return Ok(());
            }
            Some(name) if !CATEGORIES.contains(&name) => {
                self.info("Invalid category please enter a valid category. To list valid categories run --category without a category specified");
                return Ok(());
            }
            _ => {}
        }
        if let Some(place) = self.place.computer() {
            let title = format!("Extensions installed on {place}:");
            self.info(title);
        }
        for package in self.packages()? {
            let listed = category.as_ref().is_none_or(|name| {
                let mut own = package.categories.iter();
                own.any(|own| own.to_lowercase() == *name)
            });
            if listed && versions {
                self.info(format!("{}@{}", package.id, package.version));
            } else if listed {
                self.info(&package.id);
            }
        }
        Ok(())
    }
}

impl<R: Registry> Run<'_, R, Place> {
    /// False if a part of it failed.
    fn command(&mut self, args: &Args) -> Result<bool> {
        let install = args.all("install-extension");
        let uninstall = args.all("uninstall-extension");
        let locate = args.all("locate-extension");
        if args.has("list-extensions") {
            self.list(args.has("show-versions"), args.text("category").as_deref())?;
        } else if !install.is_empty() {
            let options = Options {
                previews: args.has("pre-release"),
                force: args.has("force"),
            };
            return self.install(install, options);
        } else if !uninstall.is_empty() {
            self.uninstall(uninstall)?;
        } else if args.has("update-extensions") {
            self.update()?;
        } else if !locate.is_empty() {
            self.locate(locate)?;
        } else {
            // An option without its value. That was said already.
            return Ok(false);
        }
        Ok(true)
    }

    fn locate(&mut self, names: &[OsString]) -> Result<()> {
        let packages = self.packages()?;
        for name in names {
            let name = name.to_string_lossy();
            for package in packages.iter().filter(|package| package.is(&name)) {
                self.info(package.path.display().to_string());
            }
        }
        Ok(())
    }
}
