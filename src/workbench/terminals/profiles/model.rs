//! Resolve direct process invocations from the user layer. Workspace settings,
//! command variables and relative paths never participate in shell selection.
use super::*;
use crate::{remote::shells, shell_env};
use sha2::{Digest, Sha256};
use std::{env, fs};

pub(super) mod found;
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

// Never put an environment into picker state, telemetry or an extension event.
// Only a selection fingerprint survives the launch.
#[derive(Clone)]
struct Shell {
    path: Option<Executable>,
    args: Vec<String>,
    env: BTreeMap<String, Option<String>>,
    /// A shell of another computer has all of this there.
    there: Option<shells::Program>,
    face: Face,
    /// What it runs from a folder that other people of this computer can
    /// change.
    open: Option<String>,
    /// It is only here because the computer has it.
    is_extra: bool,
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
    #[cfg(windows)]
    if is_store_link(path) {
        return Some(Executable {
            requested: path.to_owned(),
            resolved: path.to_owned(),
        });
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
    {
        let kind = canonical.extension()?.to_str()?.to_ascii_lowercase();
        if !["exe", "com", "cmd", "bat"].contains(&kind.as_str()) {
            return None;
        }
    }
    Some(Executable {
        requested: path.to_owned(),
        resolved: canonical,
    })
}

/// Only the system can follow the links to the programs of its store.
#[cfg(windows)]
fn is_store_link(path: &Path) -> bool {
    let store = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let store = store.map(|local| local.join("Microsoft").join("WindowsApps"));
    store.is_some_and(|store| path.starts_with(store)) && found::is_there(path)
}

/// The first of some shells that exists.
fn first(paths: &[PathBuf], project: &workspace::Project) -> Option<Executable> {
    paths.iter().find_map(|path| match path.is_absolute() {
        true => executable(path, project),
        false => resolve(path.to_str()?, project),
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
        icon: text(icon).or_else(|| text(&icon["id"])).or_else(|| {
            let usual = source.or_else(|| symbols::of_profile(name));
            usual.map(str::to_owned)
        }),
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
    #[cfg(windows)]
    let source = (value["source"].as_str())
        .filter(|_| value["path"].is_null())
        .and_then(|source| found::source(source, project));
    #[cfg(not(windows))]
    let source = None::<found::Found>;
    let path = match &value["path"] {
        Value::String(file) => resolve(file, project),
        Value::Array(files) if files.len() <= 16 && files.iter().all(Value::is_string) => files
            .iter()
            .filter_map(Value::as_str)
            .find_map(|file| resolve(file, project)),
        Value::Null => source
            .as_ref()
            .and_then(|found| first(&found.paths, project)),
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
    } else if let Some(source) = source {
        args = source.args.into_iter().map(str::to_owned).collect();
    }
    let mut env = base.clone();
    overlay(&mut env, &value["env"])?;
    Ok(Shell {
        path: Some(path),
        args,
        env,
        there: None,
        face: face(name, value),
        open: None,
        is_extra: false,
    })
}

/// The shell of the system, for someone who has chosen none.
fn usual() -> Shell {
    let path = found::usual().filter(|path| found::is_there(path));
    let name = path.as_deref().and_then(Path::file_stem);
    let name = name.and_then(|name| name.to_str()).unwrap_or_default();
    // On macOS each terminal has a login shell. Only that one sets the PATH.
    let is_login = cfg!(target_os = "macos") && matches!(name, "bash" | "zsh" | "fish");
    Shell {
        face: Face::new(None, symbols::of_shell(name)),
        args: is_login.then(|| "-l".into()).into_iter().collect(),
        path: path.map(|path| Executable {
            resolved: workspace::canonicalize(&path).unwrap_or_else(|_| path.clone()),
            requested: path,
        }),
        env: BTreeMap::new(),
        there: None,
        open: None,
        is_extra: false,
    }
}

pub(super) struct Catalog {
    pub default: Option<String>,
    /// The variables for all shells.
    env: BTreeMap<String, Option<String>>,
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
            open: None,
            is_extra: false,
        };
        let usual = shells.shell.rsplit(['/', '\\']).next().unwrap_or_default();
        let usual = usual.strip_suffix(".exe").unwrap_or(usual);
        let system = shells::Program {
            path: Some(shells.shell.clone()),
            ..Default::default()
        };
        let mut catalog = Self {
            default: None,
            env: BTreeMap::new(),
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
            let shell = Shell {
                open: profile.open.clone(),
                is_extra: profile.detected,
                ..shell(profile.program.clone(), face)
            };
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
                env: self.env.clone(),
                there: None,
                open: None,
                is_extra: false,
            };
            self.profiles.insert(name, shell);
        }
    }

    pub(super) fn restricted() -> Self {
        Self {
            default: None,
            env: BTreeMap::new(),
            system: usual(),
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
        overlay(&mut catalog.env, &user[key("env")])?;
        catalog.system.env = catalog.env.clone();
        let mut order = vec![];
        let all = found::all(project).into_iter();
        #[cfg(feature = "smoke")]
        let all = all.chain(found::MORE.lock().unwrap().clone());
        for found in all {
            order.push(found.name.clone());
            if profiles.get(&found.name).is_none() {
                catalog.add_found(found, project);
            }
        }
        if let Some(profiles) = profiles.as_object() {
            order.extend(profiles.keys().cloned());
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
                    && let Ok(profile) = shell(name, value, project, &catalog.env)
                {
                    catalog.profiles.insert(name.clone(), profile);
                } else {
                    catalog.skipped += 1;
                }
            }
        }
        catalog.name_usual(&order);
        Ok(catalog)
    }

    fn add_found(&mut self, found: found::Found, project: &workspace::Project) {
        let Some(path) = first(&found.paths, project) else {
            return;
        };
        let mut args: Vec<String> = found.args.iter().map(|arg| (*arg).to_owned()).collect();
        let mut open = found.is_open.then(|| path.requested.display().to_string());
        if let Some((file, is_open)) = found.needs {
            if !file.is_file() {
                return;
            }
            let file = file.display().to_string();
            open = open.or_else(|| is_open.then(|| file.clone()));
            args.push(file);
        }
        let mut env = self.env.clone();
        env.extend(
            found
                .env
                .map(|(name, value)| (name.to_owned(), Some(value.to_owned()))),
        );
        let face = Face::new(None, symbols::of_profile(&found.name));
        let shell = Shell {
            path: Some(path),
            args,
            env,
            there: None,
            face,
            open,
            is_extra: found.is_extra,
        };
        self.profiles.insert(found.name, shell);
    }

    /// The first profile that starts the shell of the system says how.
    fn name_usual(&mut self, order: &[String]) {
        let stem = |shell: &Shell| Some(shell.path.as_ref()?.requested.file_stem()?.to_owned());
        let usual = stem(&self.system);
        let mut shells = order.iter().filter_map(|name| self.profiles.get(name));
        let same = shells.find(|shell| usual.is_some() && stem(shell) == usual);
        if let Some(shell) = same.filter(|shell| shell.open.is_none()) {
            self.system = shell.clone();
        }
    }

    fn find(&self, name: Option<&str>) -> Result<&Shell> {
        match name {
            Some(name) => self
                .profiles
                .get(name)
                .context("Select another profile or check the user settings."),
            None => Ok(&self.system),
        }
    }

    /// New terminals have the shell of the system if the chosen profile is
    /// gone.
    pub(super) fn usual(&self) -> Option<&str> {
        self.default.as_deref().filter(|name| self.has(name))
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.profiles.contains_key(name)
    }

    pub(super) fn selected(&self) -> Result<Selection> {
        let usual = self.usual();
        Ok(self.find(usual)?.pick(usual.map(str::to_owned)))
    }

    /// A profile as the settings have it, without the variables for all.
    pub(super) fn definition(&self, selection: &Selection) -> Result<Value> {
        self.validate(selection)?;
        let shell = self.find(selection.name.as_deref())?;
        let (path, args, env) = match &shell.there {
            Some(there) => (json!(there.path), there.args.clone(), there.env.clone()),
            None => {
                let path = shell.path.as_ref().map(|path| &path.requested);
                let env = shell
                    .env
                    .iter()
                    .filter(|(name, value)| self.env.get(*name) != Some(*value));
                (
                    json!(path),
                    json!(shell.args),
                    json!(env.collect::<BTreeMap<_, _>>()),
                )
            }
        };
        let mut all = serde_json::Map::from_iter([("path".to_owned(), path)]);
        let is_empty = |value: &Value| match value {
            Value::Array(items) => items.is_empty(),
            Value::Object(items) => items.is_empty(),
            _ => value.is_null(),
        };
        let rest = [("args", args), ("env", env)].into_iter();
        let rest = rest.filter(|(_, value)| !is_empty(value));
        all.extend(rest.map(|(name, value)| (name.to_owned(), value)));
        Ok(all.into())
    }

    #[cfg(test)]
    pub(super) fn add_for_test(&mut self, name: &str, is_extra: bool) {
        let shell = Shell {
            is_extra,
            ..self.system.clone()
        };
        self.profiles.insert(name.to_owned(), shell);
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

    /// Whether nobody asked for a shell, neither the user nor VS Code.
    pub(super) fn is_extra(&self, selection: &Selection) -> bool {
        let shell = self.find(selection.name.as_deref());
        shell.is_ok_and(|shell| shell.is_extra)
    }

    /// What a profile runs from a folder that others can change.
    pub(super) fn open_to_others(&self, selection: &Selection) -> Option<&str> {
        self.find(selection.name.as_deref()).ok()?.open.as_deref()
    }

    /// The program of a profile with its arguments, in one line.
    pub(super) fn summary(&self, selection: &Selection) -> String {
        let Ok(shell) = self.find(selection.name.as_deref()) else {
            return String::new();
        };
        let (path, args) = match &shell.there {
            Some(there) => {
                let args = match &there.args {
                    Value::Array(args) => {
                        let args = args.iter().filter_map(Value::as_str);
                        args.map(str::to_owned).collect()
                    }
                    Value::String(line) => {
                        return format!("{} {line}", there.path.as_deref().unwrap_or_default());
                    }
                    _ => vec![],
                };
                (there.path.clone().unwrap_or_default(), args)
            }
            None => {
                let path = shell.path.as_ref().map(|path| path.requested.display());
                (
                    path.map(|path| path.to_string()).unwrap_or_default(),
                    shell.args.clone(),
                )
            }
        };
        let quoted = args
            .iter()
            .map(|arg| match arg.contains(' ') || arg.is_empty() {
                true => format!("\"{arg}\""),
                false => arg.clone(),
            });
        std::iter::once(path)
            .chain(quoted)
            .collect::<Vec<_>>()
            .join(" ")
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
            let is_general = self.env.get(name) == Some(value);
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
        for (name, value) in &self.env {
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
