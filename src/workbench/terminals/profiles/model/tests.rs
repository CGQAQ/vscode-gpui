use super::*;
use std::ffi::OsStr;

// No shell is executed here. Only launch plans and picker state are inspected.
fn fixture() -> (tempfile::TempDir, workspace::Project, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let base = workspace::canonicalize(dir.path()).unwrap();
    let root = base.join("project");
    fs::create_dir(&root).unwrap();
    let exe = base.join("fake shell.exe");
    fs::write(&exe, b"fixture").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    }
    (dir, workspace::Project::single(root), exe)
}

#[test]
fn fallback_executable_literal_argv_and_profile_environment_override() {
    let (_dir, project, exe) = fixture();
    let settings = json!({
        (key("profiles")):{"Local":{
            "path":[exe.with_file_name("missing.exe"),exe],
            "args":["arg with space", ";literal", ""],
            "env":{"GPUI_PICK":"profile","GPUI_REMOVE":null}
        }},
        (key("env")):{"GPUI_PICK":"inherited","GPUI_BASE":"ok","GPUI_REMOVE":"yes"},
        (key("defaultProfile")):"Local"
    });
    let catalog = Catalog::from_user(&settings, &project).unwrap();
    let selection = catalog.selected().unwrap();
    assert_eq!(selection.name.as_deref(), Some("Local"));
    let cmd = catalog.command(&selection).unwrap();
    assert_eq!(
        cmd.get_argv(),
        &[
            exe.as_os_str(),
            OsStr::new("arg with space"),
            OsStr::new(";literal"),
            OsStr::new("")
        ]
    );
    assert_eq!(cmd.get_env("GPUI_PICK"), Some(OsStr::new("profile")));
    assert_eq!(cmd.get_env("GPUI_BASE"), Some(OsStr::new("ok")));
    assert_eq!(cmd.get_env("GPUI_REMOVE"), None);
    // An extension keeps what only the general setting changes.
    let env = |rows: &[(&str, Option<&str>)]| -> BTreeMap<String, Option<String>> {
        let own = |(name, value): &(&str, Option<&str>)| ((*name).into(), value.map(str::to_owned));
        rows.iter().map(own).collect()
    };
    let gone = ("GPUI_REMOVE", None);
    let picked = ("GPUI_PICK", Some("profile"));
    for (base, wanted) in [(None, "ok"), (Some("mine"), "mine")] {
        let mut asked = env(&[("GPUI_PICK", Some("mine")), ("PATH", Some("mine"))]);
        asked.extend(base.map(|base| ("GPUI_BASE".to_owned(), Some(base.to_owned()))));
        catalog.add_env(&selection, &mut asked).unwrap();
        let rows = [
            ("GPUI_BASE", Some(wanted)),
            picked,
            gone,
            ("PATH", Some("mine")),
        ];
        assert_eq!(asked, env(&rows));
    }
    // A terminal with a shell of its own has no profile.
    let mut asked = env(&[("GPUI_PICK", Some("mine"))]);
    catalog.add_usual_env(&mut asked);
    let base = ("GPUI_BASE", Some("ok"));
    let rows = [
        ("GPUI_PICK", Some("mine")),
        base,
        ("GPUI_REMOVE", Some("yes")),
    ];
    assert_eq!(asked, env(&rows));
    let system = catalog.command(&catalog.choices().next().unwrap()).unwrap();
    assert!(is_usual(&system));
    assert_eq!(system.get_env("GPUI_PICK"), Some(OsStr::new("inherited")));
}

#[test]
fn a_found_shell_says_what_others_can_change() {
    let (dir, project, exe) = fixture();
    let settings = json!({(key("env")):{"GPUI_BASE":"ok"}});
    let mut catalog = Catalog::from_user(&settings, &project).unwrap();
    let script = dir.path().join("start.cmd");
    let mut add = |name: &str, is_open: bool, needs: Option<(PathBuf, bool)>| {
        let found = found::Found {
            name: name.into(),
            paths: vec![exe.with_file_name("missing.exe"), exe.clone()],
            args: vec!["--login", "a b"],
            env: Some(("GPUI_FOUND", "1")),
            needs,
            is_open,
            is_extra: true,
        };
        catalog.add_found(found, &project);
    };
    add("Closed", false, None);
    add("Open", true, None);
    add("Incomplete", false, Some((script.clone(), true)));
    fs::write(&script, "").unwrap();
    add("Script", false, Some((script.clone(), true)));
    add("Own script", false, Some((script.clone(), false)));
    let selection = |name: &str| {
        let mut choices = catalog.choices();
        choices.find(|choice| choice.name.as_deref() == Some(name))
    };
    assert!(selection("Incomplete").is_none());
    let open = |name: &str| {
        let choice = selection(name).unwrap();
        catalog.open_to_others(&choice).map(str::to_owned)
    };
    assert_eq!(open("Closed"), None);
    assert_eq!(open("Own script"), None);
    assert_eq!(open("Open"), Some(exe.display().to_string()));
    assert_eq!(open("Script"), Some(script.display().to_string()));
    let choice = selection("Script").unwrap();
    let line = catalog.summary(&choice);
    let path = exe.display();
    assert_eq!(line, format!("{path} --login \"a b\" {}", script.display()));
    let command = catalog.command(&choice).unwrap();
    assert_eq!(command.get_env("GPUI_FOUND"), Some(OsStr::new("1")));
    assert_eq!(command.get_env("GPUI_BASE"), Some(OsStr::new("ok")));
}

/// Windows writes the folder of its shell in several ways.
fn is_usual(command: &CommandBuilder) -> bool {
    let program = PathBuf::from(&command.get_argv()[0]);
    let usual = found::usual().unwrap();
    workspace::canonicalize(&program).unwrap() == workspace::canonicalize(&usual).unwrap()
}

#[test]
fn the_usual_shell_starts_as_its_first_profile_says() {
    let (_dir, project, _exe) = fixture();
    let usual = found::usual().unwrap();
    let settings = json!({(key("profiles")):{"Own":{"path":usual,"args":["own"]}}});
    let mut catalog = Catalog::from_user(&settings, &project).unwrap();
    let args = |catalog: &Catalog| catalog.system.args.clone();
    catalog.name_usual(&["Missing".into(), "Own".into()]);
    assert_eq!(args(&catalog), ["own"]);
    // Nobody has agreed to one that others can change.
    let own = catalog.profiles.get_mut("Own").unwrap();
    own.open = Some("shell".into());
    own.args = vec!["changed".into()];
    catalog.name_usual(&["Own".into()]);
    assert_eq!(args(&catalog), ["own"]);
}

#[test]
fn each_linux_system_has_a_shell_unless_the_settings_name_it() {
    let (_dir, project, exe) = fixture();
    let settings = json!({
        (key("profiles")):{"Debian (WSL)":null, "Arch (WSL)":{"path":exe}},
        (key("env")):{"GPUI_BASE":"ok"},
        (key("defaultProfile")):"Ubuntu (WSL)"
    });
    let mut catalog = Catalog::from_user(&settings, &project).unwrap();
    let systems = ["Ubuntu", "Debian", "Arch"].map(str::to_owned);
    let wsl = resolve(exe.to_str().unwrap(), &project).unwrap();
    catalog.add_linux(&wsl, systems.into(), &settings);
    let cmd = catalog.command(&catalog.selected().unwrap()).unwrap();
    let args = [exe.as_os_str(), OsStr::new("-d"), OsStr::new("Ubuntu")];
    assert_eq!(cmd.get_argv(), &args);
    assert_eq!(cmd.get_env("GPUI_BASE"), Some(OsStr::new("ok")));
    let names: Vec<_> = catalog.choices().filter_map(|choice| choice.name).collect();
    assert!(names.contains(&"Ubuntu (WSL)".to_owned()));
    assert!(!names.contains(&"Debian (WSL)".to_owned()));
    assert_eq!(catalog.profiles["Arch (WSL)"].args.len(), 0);
}

#[test]
fn stale_and_restricted_launches_cannot_reuse_a_profile() {
    let (_dir, project, exe) = fixture();
    let mut settings = json!({
        (key("profiles")):{"Local":{"path":exe}},
        (key("env")):{"GPUI_BASE":"original"},
        (key("defaultProfile")):"Local"
    });
    let catalog = Catalog::from_user(&settings, &project).unwrap();
    let choice = catalog.selected().unwrap();
    let restricted = Catalog::restricted();
    assert_eq!(restricted.choices().count(), 1);
    assert!(restricted.command(&choice).is_err());
    assert!(
        restricted
            .command(&catalog.choices().next().unwrap())
            .is_err()
    );
    let usual = restricted.command(&restricted.selected().unwrap());
    assert!(is_usual(&usual.unwrap()));
    settings[key("env")]["GPUI_BASE"] = json!("changed");
    let changed = Catalog::from_user(&settings, &project).unwrap();
    assert!(changed.command(&choice).is_err());
    let choice = changed.selected().unwrap();
    settings[key("profiles")]["Local"]["args"] = json!(["different"]);
    assert!(
        Catalog::from_user(&settings, &project)
            .unwrap()
            .command(&choice)
            .is_err()
    );
    settings[key("profiles")]["Local"] = Value::Null;
    let deleted = Catalog::from_user(&settings, &project).unwrap();
    assert!(deleted.command(&choice).is_err());
    assert_eq!(deleted.selected().unwrap().name, None);
}

#[test]
fn project_programs_and_unsafe_or_invalid_options_stay_out_of_the_picker() {
    let (_dir, project, exe) = fixture();
    let local = project.folders[0].path.join("local.exe");
    fs::copy(&exe, &local).unwrap();
    let settings = json!({
        (key("profiles")):{
            "Local":{"path":local},
            "Adjacent":{"path":"../fake shell.exe"},
            "Empty":{"path":""},
            "Not a file":{"path":exe.parent().unwrap()},
            "Bad args":{"path":exe,"args":"-c wrong"},
            "Bad substitution":{"path":exe,"args":["${workspaceFolder}"]},
            "Bad variable":{"path":exe,"env":{"BAD=VAR":"value"}},
            "Ambiguous":{"path":[exe,42]},
            "Missing":{"path":exe.with_file_name("missing.exe")},
            "Good":{"path":exe}
        },
        (key("defaultProfile")):"Local"
    });
    let catalog = Catalog::from_user(&settings, &project).unwrap();
    assert_eq!(catalog.skipped, 9);
    assert_eq!(catalog.selected().unwrap().name, None);
    assert!(catalog.find(Some("Good")).is_ok() && catalog.find(Some("Local")).is_err());
    let choice = catalog.find(Some("Good")).unwrap();
    let choice = choice.pick(Some("Good".to_owned()));
    assert_eq!(catalog.definition(&choice).unwrap(), json!({"path": exe}));
    #[cfg(unix)]
    {
        let symlink = exe.with_file_name("other");
        std::os::unix::fs::symlink(&local, &symlink).unwrap();
        assert!(executable(&symlink, &project).is_none());
        let symlink = local.with_file_name("outside");
        std::os::unix::fs::symlink(&exe, &symlink).unwrap();
        assert!(executable(&symlink, &project).is_none());
        let data = exe.with_file_name("data");
        fs::write(&data, b"not executable").unwrap();
        assert!(executable(&data, &project).is_none());
    }
}

#[test]
fn os_specific_user_settings_hide_builtins_and_exclude_other_scopes() {
    let (_dir, project, _exe) = fixture();
    let known = if cfg!(windows) {
        "Command Prompt"
    } else {
        "bash"
    };
    let mut user = json!({(key("profiles")):{(known):null},(key("defaultProfile")):null});
    let other = if OS == "windows" { "osx" } else { "windows" };
    user[format!("terminal.integrated.defaultProfile.{other}")] = json!("Foreign");
    let catalog = Catalog::from_user(&user, &project).unwrap();
    assert!(catalog.selected().unwrap().name.is_none());
    assert!(catalog.find(Some(known)).is_err());
    let prefs = preferences().collect::<Vec<_>>();
    assert_eq!(prefs.len(), 4);
    for pref in prefs {
        assert!(pref.key.ends_with(OS));
        assert!(settings::Scope::User.supports(&pref, ""));
        assert!(!settings::Scope::User.supports(&pref, "rust"));
        assert!(!settings::Scope::Workspace.supports(&pref, ""));
        assert!(!settings::Scope::Folder(project.folders[0].path.clone()).supports(&pref, ""));
    }
}

#[cfg(unix)]
#[test]
fn found_shells_are_login_shells_on_macos_only() {
    let (_dir, project, _exe) = fixture();
    let catalog = Catalog::from_user(&json!({}), &project).unwrap();
    let mac = cfg!(target_os = "macos");
    let usual = ["bash", "zsh", "fish"];
    let mut found = catalog.profiles.iter();
    assert!(found.any(|(name, _)| usual.contains(&&**name)));
    for (name, shell) in &catalog.profiles {
        let wanted: &[&str] = if mac && usual.contains(&&**name) {
            &["-l"]
        } else {
            &[]
        };
        assert_eq!(shell.args, wanted, "{name}");
    }
}

#[test]
fn expansion_rejects_executable_or_workspace_variables_and_malformed_settings() {
    for variable in [
        "${command:open}",
        "${input:q}",
        "${workspaceFolder}",
        "${env:}",
        "${env:BAD=VAR}",
        "${unknown",
        "bad\0value",
    ] {
        assert!(expand(variable).is_err());
    }
    assert_eq!(expand("$literal").unwrap(), "$literal");
    if let Some(home) = env::home_dir().and_then(|p| p.into_os_string().into_string().ok()) {
        assert_eq!(expand("${userHome}/file").unwrap(), format!("{home}/file"));
    }
    let (_dir, project, _exe) = fixture();
    for bad in [
        json!([]),
        json!({(key("profiles")):[]}),
        json!({(key("defaultProfile")):false}),
        json!({(key("env")):{"BAD":1}}),
    ] {
        assert!(Catalog::from_user(&bad, &project).is_err());
    }
}

#[cfg(unix)]
#[test]
fn replacing_a_profile_symlink_cancels_a_pending_launch() {
    let (_dir, project, exe) = fixture();
    let target = exe.with_file_name("another.exe");
    fs::copy(&exe, &target).unwrap();
    let link = exe.with_file_name("shell");
    std::os::unix::fs::symlink(&exe, &link).unwrap();
    let settings = json!({
        (key("profiles")):{"Local":{"path":link}},
        (key("defaultProfile")):"Local"
    });
    let start = Catalog::from_user(&settings, &project).unwrap();
    let selection = start.selected().unwrap();
    assert_eq!(start.command(&selection).unwrap().get_argv()[0], link);
    let next = link.with_file_name("next");
    std::os::unix::fs::symlink(&target, &next).unwrap();
    fs::rename(&next, &link).unwrap();
    assert!(
        Catalog::from_user(&settings, &project)
            .unwrap()
            .command(&selection)
            .is_err()
    );
}

#[test]
fn shells_of_another_computer_never_start_here() {
    let shells: shells::Shells = serde_json::from_value(json!({
        "system": "linux", "shell": "/usr/bin/zsh", "profiles": [
            {"name": "bash", "path": "/bin/bash", "args": ["-l"], "icon": "terminal-bash"},
            {"name": "Mine", "path": "/opt/fish", "overrides": true, "usual": true},
            {"name": "sh", "path": "/bin/sh", "detected": true, "open": "/bin/sh"},
        ],
    }))
    .unwrap();
    let catalog = Catalog::there(&shells, true);
    let choice = catalog.selected().unwrap();
    assert_eq!(choice.name.as_deref(), Some("Mine"));
    let program = catalog.program(&choice).unwrap();
    assert_eq!(program.path.as_deref(), Some("/opt/fish"));
    assert_eq!(catalog.face(&choice).unwrap().name.as_deref(), Some("Mine"));
    assert_eq!(catalog.choices().count(), 4);
    let extra = catalog.choices().filter(|choice| catalog.is_extra(choice));
    let extra: Vec<_> = extra.collect();
    assert_eq!(extra[0].name.as_deref(), Some("sh"));
    assert_eq!(
        (extra.len(), catalog.open_to_others(&extra[0])),
        (1, Some("/bin/sh"))
    );
    for choice in catalog.choices() {
        assert!(catalog.command(&choice).is_err());
        assert!(catalog.program(&choice).is_ok());
    }
    // Without trust it is the usual one, whatever the settings say.
    let catalog = Catalog::there(&shells, false);
    let choice = catalog.selected().unwrap();
    let program = catalog.program(&choice).unwrap();
    assert_eq!((choice.name, program.name), (None, None));
    assert_eq!(program.path.as_deref(), Some("/usr/bin/zsh"));
    assert_eq!(catalog.choices().count(), 1);
}
