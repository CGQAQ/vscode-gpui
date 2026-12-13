use super::*;
use zip::{ZipWriter, write::SimpleFileOptions};

fn install(dir: &Path, id: &str, version: &str, payload: &str) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("local.{id}.vsix"));
    let mut archive = ZipWriter::new(File::create(&path)?);
    archive.start_file("extension/package.json", SimpleFileOptions::default())?;
    serde_json::to_writer(
        &mut archive,
        &serde_json::json!({
            "publisher":"Local","name":id,"version":version,"engines":{"vscode":"*"},
        }),
    )?;
    archive.start_file("extension/main.js", SimpleFileOptions::default())?;
    archive.write_all(payload.as_bytes())?;
    archive.finish()?;
    Ok(path)
}

fn create(copy: bool) -> Source {
    Source::Create {
        name: "Dev Tools".into(),
        copy,
    }
}

fn choose(workspace: &Path, source: Source) -> Result<Selection> {
    let current = Selection::read(workspace)?;
    let mut review = Review::prepare(workspace, &current, source)?;
    let _guard = current.lock(workspace)?;
    let (paths, _) = review.publish(workspace)?;
    current.replace(workspace, &review.next)?;
    review
        .next
        .launch(workspace, &paths, Some(&review.snapshot))?;
    Ok(review.next)
}

#[test]
fn create_copy_switch_and_reopen_never_share_trust_or_workspace_storage() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let first = temp.path().join("first");
    let second = temp.path().join("second");
    let original = install(&first, "demo", "1.2.3", "first")?;
    let other = install(&second, "other", "1.0.0", "second")?;
    fs::write(first.with_extension("trust"), "trusted")?;
    fs::write(first.join("state.json"), "unrelated")?;
    let disabled = enablement::change(&first, &Default::default(), "local.demo", false)?;
    let profile = choose(&first, create(true))?;
    let dir = profile.checked_dir(&first)?;
    assert_eq!(names(&second)?, ["Dev Tools"]);
    assert_eq!(fs::read(&original)?, fs::read(dir.join("local.demo.vsix"))?);
    assert_eq!(enablement::read(&dir)?, disabled);
    assert!(!dir.join("state.json").exists());
    assert_eq!(
        Selection::read(&second)?.inventory(&second)?.0,
        std::slice::from_ref(&other)
    );
    let reopened = Selection::read(&first)?;
    assert_eq!(reopened.checked_dir(&first)?, dir);
    let shared = choose(&second, Source::Named("Dev Tools".into()))?;
    assert!(!second.with_extension("trust").exists());
    assert_eq!(shared.checked_dir(&second)?, dir);
    let paths = shared.inventory(&second)?.0;
    let (blocked, copies) = shared.launch(&second, &paths, None)?;
    assert_eq!(blocked, disabled);
    let files = copies.unwrap();
    let immutable = fs::read(files[0].path())?;
    let old = fs::read(&original)?;
    install(&dir, "demo", "1.2.3", "tampered")?;
    assert_eq!(fs::read(files[0].path())?, immutable);
    assert_eq!(fs::read(&original)?, old);
    assert!(reopened.checked_dir(&first).is_err());
    assert!(shared.launch(&second, &paths, None).is_err());
    assert!(Selection::read(&second)?.inventory(&second).is_err());
    let local = choose(&second, Source::Workspace)?;
    assert_eq!(local.name(), None);
    assert_eq!(local.inventory(&second)?.0, [other]);
    assert_eq!(Selection::read(&second)?.name(), None);
    Ok(())
}

#[test]
fn exact_id_comparison_ignores_archive_extension_sort_order() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let ws = tmp.path().join("first");
    install(&ws, "one", "1.0.0", "first")?;
    install(&ws, "one-extra", "1.0.0", "second")?;
    let active = choose(&ws, create(true))?;
    let paths = active.inventory(&ws)?.0;
    assert_eq!(active.launch(&ws, &paths, None)?.1.unwrap().len(), 2);
    let (dir, _lock) = active.lock_dir(&ws)?;
    assert!(active.lock_dir(&ws).is_err());
    drop(_lock);
    install(&dir, "one", "1.0.0", "changed")?;
    assert!(active.lock_dir(&ws).is_err());
    Ok(())
}

#[test]
fn profile_disable_changes_require_fresh_approval_in_every_other_workspace() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let a = tmp.path().join("a");
    let b = tmp.path().join("b");
    install(&a, "demo", "1.0.0", "ok")?;
    let alpha = choose(&a, create(true))?;
    let dir = alpha.checked_dir(&a)?;
    let beta = choose(&b, Source::Named("Dev Tools".into()))?;
    let paths = beta.inventory(&b)?.0;
    let _lock = alpha.lock(&a)?;
    let disabled = enablement::change(&dir, &Disabled::new(), "local.demo", false)?;
    let changed = alpha.with_disabled(&disabled);
    alpha.replace(&a, &changed)?;
    assert_eq!(changed.launch(&a, &paths, None)?.0, disabled);
    assert!(enablement::read(&a)?.is_empty());
    assert!(beta.inventory(&b).is_err());
    assert!(beta.launch(&b, &paths, None).is_err());
    assert!(alpha.lock(&a).is_err());
    let reviewed = choose(&b, Source::Named("Dev Tools".into()))?;
    assert_eq!(reviewed.launch(&b, &paths, None)?.0, disabled);
    enablement::change(&dir, &disabled, "local.demo", true)?;
    assert!(reviewed.launch(&b, &paths, None).is_err());
    Ok(())
}

#[test]
fn concurrent_choice_cancellation_and_stale_review_cannot_rebind_a_workspace() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let ws = tmp.path().join("workspace");
    let selected = Selection::default();
    let review = Review::prepare(&ws, &selected, create(false))?;
    drop(review);
    assert!(names(&ws)?.is_empty());
    let profile = choose(&ws, create(false))?;
    assert!(selected.lock(&ws).is_err());
    assert!(selected.checked_dir(&ws).is_err());
    let mut pending = Review::prepare(&ws, &profile, Source::Named("Dev Tools".into()))?;
    let dir = profile.checked_dir(&ws)?;
    install(&dir, "changed", "1.0.0", "unapproved")?;
    assert!(pending.publish(&ws).is_err());
    assert!(profile.launch(&ws, &[], None).is_err());
    assert!(profile.inventory(&ws).is_err());
    assert!(Review::prepare(&ws, &profile, create(false)).is_err());
    let reset = choose(&ws, Source::Workspace)?;
    assert!(reset.inventory(&ws)?.0.is_empty());
    assert!(profile.checked_dir(&ws).is_err());
    Ok(())
}

#[test]
fn install_plan_can_only_authorize_the_exact_packages_staged_in_its_profile() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let ws = tmp.path().join("w");
    let selected = choose(&ws, create(false))?;
    let dir = selected.checked_dir(&ws)?;
    let src = install(&tmp.path().join("files"), "one", "1.2.0", "original")?;
    let mut plan = plan::Plan::new(
        &dir,
        &[],
        Default::default(),
        stage(&src, &dir)?,
        "local".into(),
        None,
    )?;
    let next = plan.candidate(&ws, &selected)?;
    let trial = plan.testing_paths()?;
    selected.launch(&ws, &trial, next.approved())?;
    fs::write(&trial[0], b"modified")?;
    assert!(selected.launch(&ws, &trial, next.approved()).is_err());
    assert!(plan.commit(|_, _| true).is_err());
    assert!(selected.inventory(&ws)?.0.is_empty());
    let mut plan = plan::Plan::new(
        &dir,
        &[],
        Default::default(),
        stage(&src, &dir)?,
        "local".into(),
        None,
    )?;
    let next = plan.candidate(&ws, &selected)?;
    selected.launch(&ws, &plan.testing_paths()?, next.approved())?;
    let _lock = selected.lock(&ws)?;
    selected.replace(&ws, &next)?;
    let paths = plan.commit(|id, v| id == "local.one" && v == "1.2.0")?;
    assert_eq!(Selection::read(&ws)?.inventory(&ws)?.0, paths);
    assert!(list(&ws)?.is_empty());
    Ok(())
}

#[test]
fn invalid_names_corrupt_selection_and_links_fail_closed() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let ws = tmp.path().join("workspace");
    for invalid in [
        "",
        "..",
        "../escape",
        "/tmp",
        "file:name",
        "\\server",
        "\nabc",
        "workspace ONLY",
        " test",
    ] {
        assert!(key(invalid).is_err());
    }
    let profile = choose(&ws, create(false))?;
    let marker = ws.with_extension("extension-profile");
    fs::write(&marker, "{}")?;
    assert!(Selection::read(&ws).is_err());
    assert!(profile.checked_dir(&ws).is_err());
    assert!(Selection::default().checked_dir(&ws).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        fs::remove_file(&marker)?;
        symlink(tmp.path().join("fake"), &marker)?;
        assert!(Selection::read(&ws).is_err());
        let dir = named(&ws, "Dev Tools")?;
        fs::rename(&dir, tmp.path().join("other"))?;
        symlink(tmp.path().join("other"), &dir)?;
        assert!(named(&ws, "Dev Tools").is_err());
    }
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
#[test]
fn routing_rejects_a_window_with_an_outdated_selection_or_enablement() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("workspace");
    let original = install(&root, "demo", "1.0.0", "fixture")?;
    let local = Selection::read(&root)?;
    let disabled = Disabled::new();
    local.check_window(&root, std::slice::from_ref(&original), &disabled)?;
    let named = choose(&root, create(true))?;
    assert!(local.check_window(&root, &[original], &disabled).is_err());
    let dir = named.checked_dir(&root)?;
    let paths = list(&dir)?;
    named.check_window(&root, &paths, &disabled)?;
    enablement::change(&dir, &disabled, "local.demo", false)?;
    assert!(named.check_window(&root, &paths, &disabled).is_err());
    Ok(())
}
