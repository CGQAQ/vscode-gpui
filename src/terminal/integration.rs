//! Shell integration: the scripts of VS Code that make a shell tell where its
//! prompts and commands are. Arguments decide whether that is possible, as in
//! `terminalEnvironment.ts` of Code - OSS.
use super::{Shell, reported::NAMES};
use portable_pty::CommandBuilder;
use std::path::PathBuf;

/// A workflow adds a line in front of the scripts, so that its shells don't
/// touch the history of the user.
#[cfg(feature = "smoke")]
pub static SCRIPTS: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// What a shell loads when it starts.
pub struct Scripts {
    pub dir: PathBuf,
    /// The shell tells some of its variables as well.
    pub reports: bool,
}

const SECRET: &str = "VSCODE_NONCE";
/// What extensions put in front of the PATH. The files of a login shell and
/// fish put other folders there, so the scripts do it again.
pub const PATH_PREFIX: &str = "VSCODE_PATH_PREFIX";
const REPORTS: &str = "VSCODE_SHELL_ENV_REPORTING";

/// Arguments and environment of a shell.
type Start = (Vec<String>, Vec<(&'static str, String)>);

/// Where the build of the host put the scripts.
pub fn scripts() -> Option<PathBuf> {
    #[cfg(feature = "smoke")]
    if let Some(dir) = SCRIPTS.get() {
        return Some(dir.clone());
    }
    let dir = crate::host::dist()?.join("terminal");
    dir.is_dir().then_some(dir)
}

fn login(args: &[String], names: &[&str]) -> bool {
    matches!(args, [arg] if names.contains(&arg.to_lowercase().as_str()))
}

/// The arguments and the environment that load the script. Nothing if the
/// shell has none, or if its own arguments leave no room for one.
fn load(shell: Shell, args: &[String], dir: &str, windows: bool) -> Option<Start> {
    let own = |text: &[&str]| {
        text.iter()
            .map(|text| (*text).to_owned())
            .collect::<Vec<_>>()
    };
    let mut env = vec![("VSCODE_INJECTION", "1".to_owned())];
    // The script makes the shell interactive anyway.
    let main = args
        .iter()
        .filter(|arg| !["-i", "--interactive"].contains(&arg.as_str()));
    let main: Vec<_> = main.cloned().collect();
    let quiet = |arg: &String| {
        // Without the profile the marks work as well.
        ["-nologo", "-nol", "-noprofile", "-nop"].contains(&arg.to_lowercase().as_str())
    };
    let args = match shell {
        Shell::Pwsh => {
            let (quiet, main): (Vec<_>, Vec<_>) = args.iter().cloned().partition(quiet);
            if !main.is_empty() && !login(&main, &["-login", "-l"]) {
                return None;
            }
            let line = if windows {
                format!("try {{ . \"{dir}\\shellIntegration.ps1\" }} catch {{}}")
            } else {
                format!(". \"{dir}/shellIntegration.ps1\"")
            };
            env.push(("VSCODE_A11Y_MODE", "0".to_owned()));
            env.push(("VSCODE_STABLE", "1".to_owned()));
            // PowerShell only takes the one for a login in front.
            let mut args = [main, quiet].concat();
            args.extend(own(&["-noexit", "-command", &line]));
            args
        }
        Shell::Bash | Shell::GitBash => {
            if login(&main, &["--login", "-l"]) {
                env.push(("VSCODE_SHELL_LOGIN", "1".to_owned()));
            } else if !main.is_empty() {
                return None;
            }
            env.push(("VSCODE_STABLE", "1".to_owned()));
            own(&["--init-file", &format!("{dir}/shellIntegration-bash.sh")])
        }
        Shell::Fish if main.is_empty() || login(&main, &["--login", "-l"]) => {
            let mut loads = own(&[
                "--init-command",
                &format!("source \"{dir}/shellIntegration.fish\""),
            ]);
            if !main.is_empty() {
                loads.insert(0, "-l".to_owned());
            }
            loads
        }
        Shell::Zsh => {
            let logs_in = login(&main, &["--login", "-l", "-il"]);
            if !logs_in && !main.is_empty() {
                return None;
            }
            env.push(("ZDOTDIR", format!("{dir}/zsh")));
            own(&[if logs_in { "-il" } else { "-i" }])
        }
        _ => return None,
    };
    Some((args, env))
}

/// The system starts its usual shell without a name for it.
#[cfg(unix)]
fn name(command: &mut CommandBuilder) -> Option<()> {
    if !command.is_default_prog() {
        return Some(());
    }
    let shell = command.get_env("SHELL").map(ToOwned::to_owned);
    let shell = shell.or_else(|| std::env::var_os("SHELL"))?;
    let known = Shell::named(std::path::Path::new(&shell), false);
    matches!(known, Shell::Bash | Shell::Zsh | Shell::Fish).then(|| {
        // As before, it reads the files for a login.
        command.get_argv_mut().extend([shell, "-l".into()]);
    })
}

/// What only the script of a shell knows, so that a program in the terminal
/// can't write reports in its name.
pub(super) fn secret() -> Option<String> {
    let bytes = ring::rand::generate::<[u8; 16]>(&ring::rand::SystemRandom::new()).ok()?;
    let bytes = bytes.expose().into_iter();
    Some(bytes.map(|byte| format!("{byte:02x}")).collect())
}

/// Load the script of the shell, if there is one. The script puts the secret
/// behind its reports. True if it is loaded.
pub(super) fn integrate(
    mut command: CommandBuilder,
    scripts: Option<&Scripts>,
    secret: Option<&str>,
) -> (CommandBuilder, bool) {
    // The app can have them from a terminal of VS Code.
    command.env_remove(REPORTS);
    command.env_remove(SECRET);
    let prefix = command.get_env(PATH_PREFIX).map(ToOwned::to_owned);
    command.env_remove(PATH_PREFIX);
    let Some((dir, scripts)) = scripts.and_then(|own| Some((own.dir.to_str()?, own))) else {
        return (command, false);
    };
    #[cfg(unix)]
    if name(&mut command).is_none() {
        return (command, false);
    }
    let shell = Shell::of(&command);
    let args = command.get_argv().iter().skip(1);
    let args: Option<Vec<_>> = args.map(|arg| arg.to_str().map(str::to_owned)).collect();
    let loaded = args.and_then(|args| load(shell, &args, dir, cfg!(windows)));
    let Some((args, env)) = loaded else {
        return (command, false);
    };
    if shell == Shell::Zsh {
        let own = command.get_env("ZDOTDIR").map(ToOwned::to_owned);
        let own = own.or_else(|| std::env::home_dir().map(PathBuf::into_os_string));
        command.env("USER_ZDOTDIR", own.unwrap_or_default());
    }
    // The console of Windows is not fit for the reports of Git Bash.
    if scripts.reports && shell != Shell::GitBash {
        command.env(REPORTS, NAMES);
    }
    let logs_in = env.iter().any(|(name, _)| *name == "VSCODE_SHELL_LOGIN")
        || shell == Shell::Zsh && args.iter().any(|arg| arg == "-il");
    let again = shell == Shell::Fish || cfg!(target_os = "macos") && logs_in;
    if let Some(prefix) = prefix.filter(|_| again) {
        command.env(PATH_PREFIX, prefix);
    }
    let argv = command.get_argv_mut();
    argv.truncate(1);
    argv.extend(args.into_iter().map(Into::into));
    for (name, value) in env {
        command.env(name, value);
    }
    if let Some(secret) = secret {
        command.env(SECRET, secret);
    }
    (command, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(shell: Shell, own: &[&str], windows: bool) -> Option<String> {
        let own: Vec<_> = own.iter().map(|arg| (*arg).to_owned()).collect();
        load(shell, &own, "/dir", windows).map(|(args, _)| args.join(" "))
    }

    #[test]
    fn loads_the_script_unless_the_arguments_say_more() {
        let line = "-noexit -command try { . \"/dir\\shellIntegration.ps1\" } catch {}";
        assert_eq!(args(Shell::Pwsh, &[], true).unwrap(), line);
        assert_eq!(
            args(Shell::Pwsh, &["-NoLogo", "-NoProfile"], true).unwrap(),
            format!("-NoLogo -NoProfile {line}")
        );
        assert_eq!(
            args(Shell::Pwsh, &["-l"], false).unwrap(),
            "-l -noexit -command . \"/dir/shellIntegration.ps1\""
        );
        assert_eq!(args(Shell::Pwsh, &["-Command", "ls"], true), None);
        assert_eq!(
            args(Shell::Pwsh, &["-NoLogo", "-l"], true).unwrap(),
            format!("-l -NoLogo {line}")
        );
        assert_eq!(args(Shell::Pwsh, &["-l", "-login"], true), None);
        let bash = "--init-file /dir/shellIntegration-bash.sh";
        for own in [&[][..], &["-i"], &["--login", "-i"], &["-l"]] {
            assert_eq!(args(Shell::GitBash, own, true).unwrap(), bash);
        }
        assert_eq!(args(Shell::Bash, &["-c", "ls"], false), None);
        assert_eq!(
            args(Shell::Fish, &["-i", "--login"], false).unwrap(),
            "-l --init-command source \"/dir/shellIntegration.fish\""
        );
        assert_eq!(args(Shell::Zsh, &["-l"], false).unwrap(), "-il");
        assert_eq!(args(Shell::Zsh, &["-f"], false), None);
        for shell in [Shell::Prompt, Shell::Wsl, Shell::Native] {
            assert_eq!(args(shell, &[], true), None);
        }
    }

    #[test]
    fn a_login_shell_stays_one() {
        let env = |own: &[&str]| {
            let own: Vec<_> = own.iter().map(|arg| (*arg).to_owned()).collect();
            let (_, env) = load(Shell::Bash, &own, "/dir", false).unwrap();
            env.iter().any(|(name, _)| *name == "VSCODE_SHELL_LOGIN")
        };
        assert!(env(&["--login"]) && env(&["-i", "-l"]) && !env(&[]) && !env(&["-i"]));
    }

    #[test]
    fn keeps_the_program_and_its_environment() {
        let mut command = CommandBuilder::new("/usr/bin/fish");
        command.env("A", "b");
        let mut scripts = Scripts {
            dir: "/dir".into(),
            reports: false,
        };
        let (loaded, done) = integrate(command.clone(), Some(&scripts), Some("secret"));
        assert!(done);
        assert_eq!(loaded.get_argv()[0], "/usr/bin/fish");
        assert_eq!(loaded.get_argv().len(), 3);
        assert_eq!(loaded.get_env("A").unwrap(), "b");
        assert_eq!(loaded.get_env("VSCODE_INJECTION").unwrap(), "1");
        assert_eq!(loaded.get_env(SECRET).unwrap(), "secret");
        assert!(loaded.get_env(REPORTS).is_none());
        scripts.reports = true;
        let (loaded, _) = integrate(command.clone(), Some(&scripts), Some("secret"));
        assert_eq!(loaded.get_env(REPORTS).unwrap(), NAMES);
        let bash = CommandBuilder::new("C:\\Git\\bash.exe");
        if cfg!(windows) {
            let (loaded, done) = integrate(bash, Some(&scripts), Some("secret"));
            assert!(done && loaded.get_env(REPORTS).is_none());
        }
        command.env(PATH_PREFIX, "/venv/bin:");
        let (loaded, _) = integrate(command.clone(), Some(&scripts), None);
        assert_eq!(loaded.get_env(PATH_PREFIX).unwrap(), "/venv/bin:");
        let mut zsh = CommandBuilder::new("/bin/zsh");
        zsh.env(PATH_PREFIX, "/venv/bin:");
        let prefix = |command| {
            integrate(command, Some(&scripts), None)
                .0
                .get_env(PATH_PREFIX)
                .is_some()
        };
        assert!(!prefix(zsh.clone()));
        zsh.arg("-l");
        assert_eq!(prefix(zsh), cfg!(target_os = "macos"));
        // Without scripts, nothing of another terminal stays.
        command.env(SECRET, "other");
        let (same, done) = integrate(command, None, Some("secret"));
        assert!(!done && same.get_env(SECRET).is_none());
        assert_eq!(same.get_argv().len(), 1);
    }
}
