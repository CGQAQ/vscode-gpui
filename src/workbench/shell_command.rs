//! Makes `code-gpui` a command for terminals. Its script is in the data
//! folder. Windows finds that folder through the PATH of the account, the
//! other systems have a link in a folder that is in PATH already.
use super::*;
use anyhow::Result;
use std::fs;

#[cfg(windows)]
mod user_path;

pub(super) const INSTALL: &str = "workbench.action.installCommandLine";
pub(super) const UNINSTALL: &str = "workbench.action.uninstallCommandLine";
const NAME: &str = "code-gpui";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, INSTALL | UNINSTALL)
}

/// For the shells of macOS and Linux, and for Git Bash.
fn script(program: &Path) -> String {
    let mut program = program.to_string_lossy().into_owned();
    if cfg!(windows) {
        program = program.replace('\\', "/");
    }
    let program = program.replace('\'', r"'\''");
    format!("#!/bin/sh\n# Starts Code GPUI.\nexec '{program}' \"$@\"\n")
}

/// For PowerShell and the command prompt. That one reads files in an old
/// encoding, so the name of the user must not be in it.
#[cfg(windows)]
fn batch(program: &Path, home: Option<&Path>) -> Result<String> {
    let near = home.and_then(|home| program.strip_prefix(home).ok());
    let path = near.unwrap_or(program).to_string_lossy();
    anyhow::ensure!(
        path.is_ascii(),
        "A command file cannot start {}. Move Code GPUI to a folder with a plain name first.",
        program.display()
    );
    let home = near.map_or("", |_| r"%USERPROFILE%\");
    let path = path.replace('%', "%%");
    Ok(format!("@echo off\r\n\"{home}{path}\" %*\r\n"))
}

/// The Start menu has a program without a console. A terminal would neither see
/// what it prints nor wait for it, so the command starts the one beside it.
fn for_terminals(program: PathBuf) -> PathBuf {
    let quiet = Path::new("code-gpui-window.exe");
    let other = program.with_file_name("code-gpui.exe");
    if program.file_name() == Some(quiet.as_os_str()) && other.is_file() {
        return other;
    }
    program
}

struct Command {
    folder: PathBuf,
    program: PathBuf,
}

impl Command {
    fn new(data: &Path) -> Result<Self> {
        Ok(Self {
            folder: data.join("bin"),
            program: for_terminals(std::env::current_exe()?),
        })
    }

    fn files(&self) -> Result<Vec<(PathBuf, String)>> {
        let files = vec![(self.folder.join(NAME), script(&self.program))];
        #[cfg(windows)]
        let files = {
            let home = std::env::home_dir();
            let text = batch(&self.program, home.as_deref())?;
            let mut files = files;
            files.push((self.folder.join(NAME).with_extension("cmd"), text));
            files
        };
        Ok(files)
    }

    fn write(&self) -> Result<()> {
        let files = self.files()?;
        fs::create_dir_all(&self.folder)?;
        for (path, text) in files {
            fs::write(&path, text)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
            }
        }
        Ok(())
    }

    /// Whether there was something to delete.
    fn delete(&self) -> Result<bool> {
        let mut found = false;
        for name in [NAME.to_owned(), format!("{NAME}.cmd")] {
            match fs::remove_file(self.folder.join(name)) {
                Ok(()) => found = true,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        // Only an empty folder goes away.
        let _ = fs::remove_dir(&self.folder);
        Ok(found)
    }

    /// What an answer of yes will do.
    fn plan(&self, install: bool) -> String {
        let folder = self.folder.display();
        let link = link();
        match (install, link) {
            (true, None) => format!(
                "Code GPUI writes a small command file to {folder} and adds this folder to the PATH of your account. Terminals that are open now do not notice it."
            ),
            (false, None) => format!(
                "Code GPUI deletes its command file in {folder} and takes this folder out of the PATH of your account."
            ),
            (true, Some(link)) => format!(
                "Code GPUI writes a small command file to {folder} and links to it from {}.",
                link.display()
            ),
            (false, Some(link)) => format!(
                "Code GPUI deletes its command file in {folder} and the link {}.",
                link.display()
            ),
        }
    }

    fn install(&self) -> Result<()> {
        self.write()?;
        #[cfg(windows)]
        user_path::change(user_path::KEY, |path| {
            user_path::added(path, &self.folder.to_string_lossy())
        })?;
        #[cfg(unix)]
        if let Some(link) = link() {
            unix::link(&self.folder.join(NAME), &link)?;
        }
        Ok(())
    }

    fn uninstall(&self) -> Result<bool> {
        #[cfg(windows)]
        let known = user_path::change(user_path::KEY, |path| {
            user_path::removed(path, &self.folder.to_string_lossy())
        })?;
        #[cfg(unix)]
        let known = match link() {
            Some(link) => unix::unlink(&self.folder.join(NAME), &link)?,
            None => false,
        };
        Ok(self.delete()? || known)
    }
}

/// The link to the script. Windows has none.
fn link() -> Option<PathBuf> {
    if cfg!(windows) {
        None
    } else if cfg!(target_os = "macos") {
        Some(Path::new("/usr/local/bin").join(NAME))
    } else {
        Some(std::env::home_dir()?.join(".local/bin").join(NAME))
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use anyhow::Context as _;

    fn ours(script: &Path, link: &Path) -> bool {
        fs::read_link(link).is_ok_and(|to| to == script)
    }

    pub fn link(script: &Path, link: &Path) -> Result<()> {
        let make = || -> std::io::Result<()> {
            if let Some(folder) = link.parent() {
                fs::create_dir_all(folder)?;
            }
            if ours(script, link) {
                fs::remove_file(link)?;
            }
            std::os::unix::fs::symlink(script, link)
        };
        make().with_context(|| {
            // New computers with macOS do not have the folder.
            format!(
                "Could not create {}. Run this in a terminal instead: sudo mkdir -p '{}' && sudo ln -s '{}' '{}'",
                link.display(),
                link.parent().unwrap_or(link).display(),
                script.display(),
                link.display()
            )
        })
    }

    pub fn unlink(script: &Path, link: &Path) -> Result<bool> {
        if !ours(script, link) {
            return Ok(false);
        }
        fs::remove_file(link).with_context(|| format!("Could not delete {}", link.display()))?;
        Ok(true)
    }
}

impl Workbench {
    /// Ask first. The answer changes something outside of this program.
    pub(super) fn shell_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let install = id == INSTALL;
        let command = match recent::profile(cx).and_then(|data| Command::new(&data)) {
            Ok(command) => command,
            Err(error) => return self.message("error", format!("{error:#}"), cx),
        };
        let (question, yes) = if install {
            (format!("Install the '{NAME}' command in PATH?"), "Install")
        } else {
            (
                format!("Uninstall the '{NAME}' command from PATH?"),
                "Uninstall",
            )
        };
        let answer = w.ask(
            PromptLevel::Info,
            &question,
            Some(&command.plan(install)),
            &[yes, "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            // Checks must not change the account that runs them.
            if services::smoke_test() {
                return;
            }
            // Other programs can take a moment to hear about a new PATH.
            let work = cx.background_spawn(async move {
                if install {
                    command.install().map(|()| true)
                } else {
                    command.uninstall()
                }
            });
            let done = work.await;
            let _ = this.update(cx, |app, cx| match done {
                Ok(true) if install => {
                    let text = format!("Shell command '{NAME}' successfully installed in PATH.");
                    app.message("info", text, cx);
                }
                Ok(true) => {
                    let text =
                        format!("Shell command '{NAME}' successfully uninstalled from PATH.");
                    app.message("info", text, cx);
                }
                Ok(false) => {
                    app.message("info", format!("'{NAME}' was not installed in PATH."), cx);
                }
                Err(error) => app.message("error", format!("{error:#}"), cx),
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_start_programs_with_unusual_names() {
        let text = script(Path::new("/opt/it's mine/code-gpui"));
        assert_eq!(
            text,
            "#!/bin/sh\n# Starts Code GPUI.\nexec '/opt/it'\\''s mine/code-gpui' \"$@\"\n"
        );
    }

    #[cfg(windows)]
    #[test]
    fn command_files_leave_the_name_of_the_user_to_windows() -> Result<()> {
        let home = Path::new(r"C:\Users\Jörg");
        let program = home.join(r"Apps\100% mine\code-gpui.exe");
        assert_eq!(
            batch(&program, Some(home))?,
            "@echo off\r\n\"%USERPROFILE%\\Apps\\100%% mine\\code-gpui.exe\" %*\r\n"
        );
        assert!(batch(&program, None).is_err());
        assert_eq!(
            batch(Path::new(r"D:\bin\code-gpui.exe"), Some(home))?,
            "@echo off\r\n\"D:\\bin\\code-gpui.exe\" %*\r\n"
        );
        assert!(script(&program).contains("exec 'C:/Users/Jörg/Apps/100% mine/code-gpui.exe'"));
        Ok(())
    }

    #[test]
    fn terminals_get_the_program_with_a_console() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let quiet = tmp.path().join("code-gpui-window.exe");
        assert_eq!(for_terminals(quiet.clone()), quiet);
        let program = tmp.path().join("code-gpui.exe");
        fs::write(&program, "")?;
        assert_eq!(for_terminals(quiet), program);
        assert_eq!(for_terminals(program.clone()), program);
        Ok(())
    }

    #[test]
    fn files_come_and_go_with_the_command() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let command = Command::new(tmp.path())?;
        command.write()?;
        assert!(command.folder.join(NAME).is_file());
        assert_eq!(
            command.folder.join("code-gpui.cmd").is_file(),
            cfg!(windows)
        );
        for install in [true, false] {
            let plan = command.plan(install);
            assert!(plan.contains(&*command.folder.to_string_lossy()), "{plan}");
        }
        // Files of the user stay.
        fs::write(command.folder.join("mine"), "")?;
        assert!(command.delete()? && !command.delete()?);
        assert!(command.folder.join("mine").is_file());
        fs::remove_file(command.folder.join("mine"))?;
        assert!(!command.delete()? && !command.folder.exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_link_never_replaces_another_program() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (script, link) = (tmp.path().join("script"), tmp.path().join("bin/code-gpui"));
        fs::write(&script, "")?;
        unix::link(&script, &link)?;
        unix::link(&script, &link)?;
        assert_eq!(fs::read_link(&link)?, script);
        assert!(unix::unlink(&script, &link)? && !unix::unlink(&script, &link)?);
        fs::write(&link, "other")?;
        assert!(unix::link(&script, &link).is_err());
        assert!(!unix::unlink(&script, &link)?);
        assert_eq!(fs::read_to_string(&link)?, "other");
        Ok(())
    }
}
