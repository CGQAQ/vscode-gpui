use super::*;

struct Fixture {
    _temp: tempfile::TempDir,
    dir: PathBuf,
    installed: Vec<PathBuf>,
    disabled: enablement::Disabled,
    before: Vec<Vec<u8>>,
}

impl Fixture {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().to_owned();
        drop(lock(&dir)?);
        for name in ["alpha", "beta", "unchanged"] {
            stage(&dir, name, "1.0.0", &[])?.install()?;
        }
        let installed = list(&dir)?;
        let before = installed.iter().map(fs::read).collect::<io::Result<_>>()?;
        let disabled = enablement::change(&dir, &Default::default(), "local.alpha", false)?;
        Ok(Self {
            _temp: temp,
            dir,
            installed,
            disabled,
            before,
        })
    }

    fn updates(&self) -> Result<Plan> {
        let mut plan = Plan::updates_with(
            &self.dir,
            &self.installed,
            Default::default(),
            &self.disabled,
            |id, version, dir| {
                assert_eq!(version.to_string(), "1.0.0");
                let package = match id {
                    "local.alpha" => stage(dir, "alpha", "2.0.0", &["local.beta", "local.shared"])?,
                    "local.beta" => stage(dir, "beta", "3.0.0", &["local.shared"])?,
                    "local.unchanged" => return Ok(None),
                    _ => panic!("Unexpected ID {id}"),
                };
                Ok(Some((package, "verified".to_string())))
            },
        )?
        .unwrap();
        let missing = plan.missing()?;
        assert_eq!(missing, ["local.shared"]);
        plan.download_with(&missing, |id, dir| {
            assert_eq!(id, "local.shared");
            Ok((stage(dir, "shared", "1.1.0", &[])?, "verified".into()))
        })?;
        Ok(plan)
    }

    fn intact(&self) -> Result<()> {
        assert_eq!(list(&self.dir)?, self.installed);
        for (path, bytes) in self.installed.iter().zip(&self.before) {
            assert_eq!(fs::read(path)?, *bytes);
        }
        assert_eq!(enablement::read(&self.dir)?, self.disabled);
        // Only the three installed archives, disabled preference and install lock.
        assert_eq!(fs::read_dir(&self.dir)?.count(), 5);
        Ok(())
    }
}

#[test]
fn shared_requirements_are_downloaded_once_and_all_roots_are_host_tested() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut plan = fixture.updates()?;
    assert_eq!(plan.update_count(), 2);
    assert!(
        plan.summary()
            .contains("local.alpha 1.0.0 → 2.0.0 · verified · Disabled")
    );
    assert!(
        plan.summary()
            .contains("local.beta 1.0.0 → 3.0.0 · verified")
    );
    let staged = plan.testing_paths()?;
    assert_eq!(staged.len(), 4);
    assert!(!staged.contains(&fixture.installed[0]));
    assert!(!staged.contains(&fixture.installed[1]));
    assert!(staged.contains(&fixture.installed[2]));
    let published = plan.commit(|id, version| {
        matches!(
            (id, version),
            ("local.alpha", "2.0.0") | ("local.beta", "3.0.0") | ("local.shared", "1.1.0")
        )
    })?;
    assert_eq!(published.len(), 4);
    assert_eq!(published, list(&fixture.dir)?);
    assert_eq!(details::manifest(&fixture.installed[0])?.version, "2.0.0");
    assert_eq!(details::manifest(&fixture.installed[1])?.version, "3.0.0");
    assert_eq!(fs::read(&fixture.installed[2])?, fixture.before[2]);
    assert_eq!(enablement::read(&fixture.dir)?, fixture.disabled);
    // The private version cache is published only on success.
    assert_eq!(fs::read_dir(&fixture.dir)?.count(), 7);
    Ok(())
}

#[test]
fn failed_second_download_stale_or_lower_versions_and_cancel_leave_no_temporary_archives()
-> Result<()> {
    let f = Fixture::new()?;
    for failure in ["network", "same", "older", "id"] {
        let plan = Plan::updates_with(
            &f.dir,
            &f.installed,
            Default::default(),
            &f.disabled,
            |id, _, dir| {
                let (name, version) = if id == "local.alpha" {
                    ("alpha", "2.0.0")
                } else {
                    match failure {
                        "network" => anyhow::bail!("registry offline"),
                        "same" => ("beta", "1.0.0"),
                        "older" => ("beta", "0.9.0"),
                        _ => ("other", "2.0.0"),
                    }
                };
                Ok(Some((stage(dir, name, version, &[])?, "verified".into())))
            },
        );
        assert!(plan.is_err());
        f.intact()?;
    }
    assert!(
        Plan::updates_with(
            &f.dir,
            &f.installed,
            Default::default(),
            &f.disabled,
            |_, _, _| Ok(None)
        )?
        .is_none()
    );
    drop(f.updates()?);
    f.intact()
}

#[test]
fn host_rejection_or_late_publication_error_rolls_back_prior_replacements_and_new_files()
-> Result<()> {
    let f = Fixture::new()?;
    for rejected in ["local.alpha", "local.beta", "local.shared"] {
        assert!(f.updates()?.commit(|id, _| id != rejected).is_err());
        f.intact()?;
    }
    let result = f.updates()?.commit_with(
        |_, _| true,
        |file, target| {
            if target == f.installed[1] {
                assert_eq!(details::manifest(&f.installed[0])?.version, "2.0.0");
                assert!(f.dir.join("local.shared.vsix").is_file());
                anyhow::bail!("injected late publication failure");
            }
            file.persist(target)?;
            Ok(())
        },
    );
    assert!(result.unwrap_err().to_string().contains("late publication"));
    f.intact()
}

#[test]
fn externally_changed_profiles_cannot_be_clobbered() -> Result<()> {
    let f = Fixture::new()?;
    let plan = f.updates()?;
    let enabled = enablement::change(&f.dir, &f.disabled, "local.alpha", true)?;
    assert!(plan.commit(|_, _| true).is_err());
    enablement::change(&f.dir, &enabled, "local.alpha", false)?;
    f.intact()?;
    let plan = f.updates()?;
    fs::write(&f.installed[1], b"external")?;
    assert!(plan.commit(|_, _| true).is_err());
    assert_eq!(fs::read(&f.installed[1])?, b"external");
    assert_eq!(fs::read(&f.installed[0])?, f.before[0]);
    Ok(())
}

#[test]
fn external_writes_during_publication_are_preserved_alongside_recovery_copy() -> Result<()> {
    let f = Fixture::new()?;
    let result = f.updates()?.commit_with(
        |_, _| true,
        |file, target| {
            if target == f.installed[1] {
                fs::write(&f.installed[0], b"external change")?;
                anyhow::bail!("second file is unavailable");
            }
            file.persist(target)?;
            Ok(())
        },
    );
    assert!(result.unwrap_err().to_string().contains("Backups retained"));
    let backup = fs::read_dir(&f.dir)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .find(|path| path.is_dir())
        .unwrap();
    assert_eq!(fs::read(backup.join("local.alpha.vsix"))?, f.before[0]);
    assert_eq!(fs::read(&f.installed[0])?, b"external change");
    assert_eq!(fs::read(&f.installed[1])?, f.before[1]);
    assert!(!f.dir.join("local.shared.vsix").exists());
    Ok(())
}

#[test]
fn a_session_override_is_never_sent_to_the_registry() -> Result<()> {
    let f = Fixture::new()?;
    let mut queried = Vec::new();
    let plan = Plan::updates_with(
        &f.dir,
        &f.installed,
        BTreeSet::from(["local.alpha".into()]),
        &f.disabled,
        |id, _, _| {
            queried.push(id.to_owned());
            Ok(None)
        },
    )?;
    assert!(plan.is_none());
    assert_eq!(queried, ["local.beta", "local.unchanged"]);
    f.intact()
}
