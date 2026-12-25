//! Resolve direct process invocations from the user layer. Workspace settings,
//! command variables and relative paths never participate in shell selection.
use super::*;
use crate::{remote::shells, shell_env};
use sha2::{Digest, Sha256};
use std::{env, fs};

mod wsl;

#[cfg(target_os = "macos")]
const OS: &str = "osx";
#[cfg(windows)]
const OS: &str = "windows";
#[cfg(not(any(target_os = "macos", windows)))]
const OS: &str = "linux";

pub(in crate::workbench) fn key(group: &str) -> String {
    format!("terminal.integrated.{group}.{OS}")
}

#[derive(Clone, PartialEq)]
pub(in crate::workbench::terminals) struct Selection {
    pub name: Option<String>,
    digest: [u8; 32],
}

// Retain the requested path for argv[0] (for instance, /bin/sh), but also
// fingerprint the destination so a retargeted symlink invalidates a picker.
#[derive(Clone, serde::Serialize)]
struct Executable {
    requested: PathBuf,
    resolved: PathBuf,
}

// Never put a command, arguments or environment into picker state, telemetry
// or an extension event. Only a selection fingerprint survives the launch.
struct Shell {
    path: Option<Executable>,
    args: Vec<String>,
    env: BTreeMap<String, Option<String>>,
    /// A shell of another computer has all of this there.
    there: Option<shells::Program>,
    face: Face,
}

impl Shell {
    fn pick(&self, name: Option<String>) -> Selection {
        let bytes = serde_json::to_vec(&(&self.path, &self.args, &self.env, &self.there))
            .expect("UTF-8 profile");
        Selection {
            name,
            digest: Sha256::digest(bytes).into(),
        }
    }

    fn command(&self, bare: bool) -> CommandBuilder {
        let mut command = if let Some(path) = &self.path {
            let mut command = CommandBuilder::new(&path.requested);
            command.args(&self.args);
            command
        } else {
            CommandBuilder::new_default_prog()
        };
        if !bare {
            command = crate::terminal::inheriting(command);
        }
        for (name, value) in &self.env {
            if let Some(value) = value {
                command.env(name, value);
            } else {
                command.env_remove(name);
            }
        }
        command
    }
}

fn expand(input: &str) -> Result<String> {
    // One pass only. Environment values are data, not an additional source of
    // expressions. In particular do not expand any workspace path inside -c.
    ensure!(
        !input.contains('\0') && input.len() <= 32768,
        "Invalid terminal profile value."
    );
    let mut rest = input;
    let mut output = String::new();
    while let Some((before, tail)) = rest.split_once("${") {
        output.push_str(before);
        let (token, next) = tail
            .split_once('}')
            .context("Incomplete variable in terminal profile.")?;
        let value = if token == "userHome" {
            std::env::home_dir().and_then(|p| p.into_os_string().into_string().ok())
        } else if let Some(name) = token.strip_prefix("env:") {
            ensure!(
                !name.is_empty() && !name.contains('='),
                "Invalid terminal environment variable."
            );
            shell_env::var(name).and_then(|value| value.into_string().ok())
        } else {
            anyhow::bail!("Only userHome and env variables are supported in terminal profiles.");
        };
        output.push_str(&value.context("Missing terminal profile environment variable.")?);
        ensure!(
            output.len() <= 32768,
            "Terminal profile value is too large."
        );
        rest = next;
    }
    output.push_str(rest);
    ensure!(
        output.len() <= 32768,
        "Terminal profile value is too large."
    );
    Ok(output)
}

fn overlay(env: &mut BTreeMap<String, Option<String>>, input: &Value) -> Result<()> {
    if input.is_null() {
        return Ok(());
    }
    for (name, value) in input
        .as_object()
        .context("Terminal environment must be an object.")?
    {
        ensure!(
            !name.is_empty()
                && name.len() <= 256
                && !name.contains('=')
                && !name.chars().any(char::is_control),
            "Invalid terminal environment name."
        );
        let value = match value {
            Value::String(text) => Some(expand(text)?),
            Value::Null => None,
            _ => anyhow::bail!("Terminal environment values must be strings or null."),
        };
        if cfg!(windows) {
            env.retain(|key, _| !key.eq_ignore_ascii_case(name));
        }
        env.insert(name.clone(), value);
    }
    Ok(())
}

fn executable(path: &Path, project: &workspace::Project) -> Option<Executable> {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let Component::Prefix(prefix) = path.components().next()? else {
            return None;
        };
        if !matches!(prefix.kind(), Prefix::Disk(_)) {
            return None;
        }
    }
    if !path.is_absolute() || path.to_str().is_none() || project.folder(path).is_some() {
        return None;
    }
    let canonical = workspace::canonicalize(path).ok()?;
    if canonical.to_str().is_none() || project.folder(&canonical).is_some() {
        return None;
    }
    let meta = fs::metadata(&canonical).ok()?;
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    #[cfg(windows)]
    if !canonical.extension()?.to_str()?.eq_ignore_ascii_case("exe") {
        return None;
    }
    Some(Executable {
        requested: path.to_owned(),
        resolved: canonical,
    })
}

fn resolve(raw: &str, project: &workspace::Project) -> Option<Executable> {
    if raw.is_empty() || raw.chars().any(char::is_control) {
        return None;
    }
    let mut path = PathBuf::from(expand(raw).ok()?);
    if path.starts_with("~") {
        path = env::home_dir()?.join(path.strip_prefix("~").ok()?);
    }
    if cfg!(windows) && path.extension().is_none() {
        path.set_extension("exe");
    }
    if path.is_absolute() {
        return executable(&path, project);
    }
    if path.file_name() != Some(path.as_os_str()) {
        return None;
    }
    let dirs = shell_env::var("PATH")?;
    env::split_paths(&dirs)
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| executable(&dir.join(&path), project))
}

fn builtins() -> BTreeMap<&'static str, &'static str> {
    #[cfg(windows)]
    let entries = [
        ("PowerShell", "pwsh.exe"),
        ("Windows PowerShell", "powershell.exe"),
        ("Command Prompt", "cmd.exe"),
        ("Git Bash", "${env:ProgramFiles}\\Git\\bin\\bash.exe"),
    ];
    #[cfg(not(windows))]
    let entries = [
        ("bash", "bash"),
        ("zsh", "zsh"),
        ("sh", "sh"),
        ("fish", "fish"),
        ("pwsh", "pwsh"),
    ];
    BTreeMap::from(entries)
}

/// The icon, the color and perhaps the name for the terminals of a profile.
fn face(name: &str, value: &Value) -> Face {
    let text = |value: &Value| {
        value
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let icon = &value["icon"];
    let source = value["source"].as_str().and_then(symbols::of_profile);
    Face {
        name: (value["overrideName"] == true).then(|| name.to_owned()),
        icon: text(icon)
            .or_else(|| text(&icon["id"]))
            .or_else(|| source.map(str::to_owned)),
        color: text(&value["color"]).or_else(|| text(&icon["color"]["id"])),
        ..Default::default()
    }
}

fn shell(
    name: &str,
    value: &Value,
    project: &workspace::Project,
    base: &BTreeMap<String, Option<String>>,
) -> Result<Shell> {
    let path = match &value["path"] {
        Value::String(file) => resolve(file, project),
        Value::Array(files) if files.len() <= 16 && files.iter().all(Value::is_string) => files
            .iter()
            .filter_map(Value::as_str)
            .find_map(|file| resolve(file, project)),
        Value::Null if cfg!(windows) => value["source"].as_str().and_then(|source| {
            let entries = builtins();
            resolve(entries.get(source)?, project).or_else(|| {
                (source == "PowerShell")
                    .then(|| resolve("powershell.exe", project))
                    .flatten()
            })
        }),
        _ => None,
    }
    .context("Terminal profile needs an available executable outside the workspace.")?;
    let mut args = Vec::new();
    if let Some(value) = value.get("args") {
        let values = value
            .as_array()
            .context("Terminal profile args must be a string array.")?;
        ensure!(values.len() <= 256, "Too many terminal arguments.");
        for arg in values {
            args.push(expand(
                arg.as_str()
                    .context("Expected a terminal argument string.")?,
            )?);
        }
    }
    let mut env = base.clone();
    overlay(&mut env, &value["env"])?;
    Ok(Shell {
        path: Some(path),
        args,
        env,
        there: None,
        face: face(name, value),
    })
}

pub(super) struct Catalog {
    pub default: Option<String>,
    system: Shell,
    profiles: BTreeMap<String, Shell>,
    /// Shells get nothing that the files of the login shell set.
    bare: bool,
    pub skipped: usize,
}

impl Catalog {
    /// The shells of the computer that has the folder of the window. Without
    /// trust it is only the usual one, unless `own` says otherwise.
    pub(super) fn of(app: &Workbench, own: bool) -> Result<Self> {
        if app.authority().is_some() {
            return Ok(Self::there(app.shells_there()?, own));
        }
        match own {
            true => Self::load(app),
            false => Ok(Self::restricted()),
        }
    }

    fn there(shells: &shells::Shells, own: bool) -> Self {
        let shell = |program, face| Shell {
            path: None,
            args: vec![],
            env: BTreeMap::new(),
            there: Some(program),
            face,
        };
        let usual = shells.shell.rsplit(['/', '\\']).next().unwrap_or_default();
        let usual = usual.strip_suffix(".exe").unwrap_or(usual);
        let system = shells::Program {
            path: Some(shells.shell.clone()),
            ..Default::default()
        };
        let mut catalog = Self {
            default: None,
            system: shell(system, Face::new(None, symbols::of_shell(usual))),
            profiles: BTreeMap::new(),
            bare: false,
            skipped: 0,
        };
        for profile in shells.profiles.iter().filter(|_| own) {
            let Some(name) = &profile.program.name else {
                continue;
            };
            if profile.usual {
                catalog.default = Some(name.clone());
            }
            let face = Face {
                name: profile.overrides.then(|| name.clone()),
                icon: profile.icon.clone(),
                color: profile.color.clone(),
                ..Default::default()
            };
            let shell = shell(profile.program.clone(), face);
            catalog.profiles.insert(name.clone(), shell);
        }
        catalog
    }

    pub(super) fn load(app: &Workbench) -> Result<Self> {
        let files = app.user_files()?;
        let linked = |path: &Path| path.is_symlink() || path.parent().is_some_and(Path::is_symlink);
        ensure!(
            !files.all().any(linked),
            "Cannot load linked terminal settings."
        );
        let user = files.load().context("Check your user settings.json.")?;
        Self::of_system(&user, &app.workspace.project)
    }

    pub(super) fn of_system(user: &Value, project: &workspace::Project) -> Result<Self> {
        let mut catalog = Self::from_user(user, project)?;
        if user["terminal.integrated.useWslProfiles"] != false
            && let Some(wsl) = resolve("${env:SystemRoot}\\System32\\wsl.exe", project)
        {
            catalog.add_linux(&wsl, wsl::systems(), user);
        }
        Ok(catalog)
    }

    /// A shell for each Linux system of Windows. Someone can have a profile
    /// with the same name, or null to leave it out.
    fn add_linux(&mut self, wsl: &Executable, systems: Vec<String>, user: &Value) {
        for system in systems {
            let name = format!("{system} (WSL)");
            if user[key("profiles")].get(&name).is_some() {
                continue;
            }
            let shell = Shell {
                path: Some(wsl.clone()),
                face: Face::new(None, Some(wsl::icon(&system))),
                args: vec!["-d".into(), system],
                env: self.system.env.clone(),
                there: None,
            };
            self.profiles.insert(name, shell);
        }
    }

    pub(super) fn restricted() -> Self {
        let usual = env::var_os(if cfg!(windows) { "ComSpec" } else { "SHELL" });
        let usual = usual.map(PathBuf::from);
        let usual = usual.as_deref().and_then(Path::file_stem);
        let icon = usual.and_then(|name| symbols::of_shell(name.to_str()?));
        Self {
            default: None,
            system: Shell {
                path: None,
                args: vec![],
                env: BTreeMap::new(),
                there: None,
                face: Face::new(None, icon),
            },
            profiles: BTreeMap::new(),
            bare: false,
            skipped: 0,
        }
    }

    pub(super) fn from_user(user: &Value, project: &workspace::Project) -> Result<Self> {
        let mut catalog = Self::restricted();
        ensure!(user.is_object(), "User settings must be an object.");
        let profiles = &user[key("profiles")];
        ensure!(
            profiles.is_null() || profiles.is_object(),
            "Terminal profiles must be an object."
        );
        let default = &user[key("defaultProfile")];
        ensure!(
            default.is_null() || default.is_string(),
            "Default terminal profile must be a name."
        );
        catalog.default = default.as_str().map(str::to_owned);
        catalog.bare = user["terminal.integrated.inheritEnv"] == false;
        overlay(&mut catalog.system.env, &user[key("env")])?;
        for (name, program) in builtins() {
            if profiles.get(name).is_none()
                && let Some(path) = resolve(program, project)
            {
                // On macOS each terminal has a login shell. Only that one
                // sets the PATH there.
                let is_login = cfg!(target_os = "macos") && matches!(name, "bash" | "zsh" | "fish");
                catalog.profiles.insert(
                    name.into(),
                    Shell {
                        path: Some(path),
                        args: is_login.then(|| "-l".into()).into_iter().collect(),
                        env: catalog.system.env.clone(),
                        there: None,
                        face: Face::new(None, symbols::of_profile(name)),
                    },
                );
            }
        }
        if let Some(profiles) = profiles.as_object() {
            ensure!(
                profiles.len() <= 256,
                "Too many terminal profiles. Edit user settings.json."
            );
            for (name, value) in profiles {
                if value.is_null() {
                    continue;
                }
                if !name.trim().is_empty()
                    && name.len() <= 128
                    && !name.chars().any(char::is_control)
                    && let Ok(profile) = shell(name, value, project, &catalog.system.env)
                {
                    catalog.profiles.insert(name.clone(), profile);
                } else {
                    catalog.skipped += 1;
                }
            }
        }
        Ok(catalog)
    }

    fn find(&self, name: Option<&str>) -> Result<&Shell> {
        match name {
            Some(name) => self
                .profiles
                .get(name)
                .context("Select a valid default profile or check the user settings."),
            None => Ok(&self.system),
        }
    }

    pub(super) fn selected(&self) -> Result<Selection> {
        Ok(self
            .find(self.default.as_deref())?
            .pick(self.default.clone()))
    }

    pub(super) fn choices(&self) -> impl Iterator<Item = Selection> + '_ {
        std::iter::once(self.system.pick(None)).chain(
            self.profiles
                .iter()
                .map(|(name, profile)| profile.pick(Some(name.clone()))),
        )
    }

    pub(super) fn validate(&self, selection: &Selection) -> Result<()> {
        let shell = self.find(selection.name.as_deref())?;
        ensure!(
            shell.pick(selection.name.clone()) == *selection,
            "The terminal profile changed. Select it again."
        );
        Ok(())
    }

    pub(super) fn face(&self, selection: &Selection) -> Result<Face> {
        Ok(self.find(selection.name.as_deref())?.face.clone())
    }

    /// Add the variables of a profile to those that an extension asks for. The
    /// extension wins over the setting for all terminals, but not over the
    /// profile. What the files of the login shell set is not among them.
    pub(super) fn add_env(
        &self,
        selection: &Selection,
        asked: &mut BTreeMap<String, Option<String>>,
    ) -> Result<()> {
        for (name, value) in &self.find(selection.name.as_deref())?.env {
            let is_general = self.system.env.get(name) == Some(value);
            if !is_general || !asked.contains_key(name) {
                asked.insert(name.clone(), value.clone());
            }
        }
        Ok(())
    }

    /// The variables for all terminals. An extension that names a shell can
    /// say something else.
    pub(super) fn add_usual_env(&self, asked: &mut BTreeMap<String, Option<String>>) {
        let same = |a: &str, b: &str| match cfg!(windows) {
            true => a.eq_ignore_ascii_case(b),
            false => a == b,
        };
        for (name, value) in &self.system.env {
            if !asked.keys().any(|known| same(known, name)) {
                asked.insert(name.clone(), value.clone());
            }
        }
    }

    pub(super) fn command(&self, selection: &Selection) -> Result<CommandBuilder> {
        self.validate(selection)?;
        let shell = self.find(selection.name.as_deref())?;
        ensure!(
            shell.there.is_none(),
            "This shell belongs to another computer."
        );
        Ok(shell.command(self.bare))
    }

    /// What the other computer has to start.
    pub(super) fn program(&self, selection: &Selection) -> Result<shells::Program> {
        self.validate(selection)?;
        let shell = self.find(selection.name.as_deref())?;
        (shell.there.clone()).context("This shell belongs to this computer.")
    }
}

#[cfg(test)]
mod tests;
