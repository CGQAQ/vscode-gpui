use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::io::Write;
use zip::{ZipWriter, write::SimpleFileOptions};

const ROOT: &str = "local.demo";

fn package(dir: &Path, name: &str, version: &str, deps: &[&str]) -> Result<Staged> {
    let mut file = NamedTempFile::new_in(dir)?;
    let mut zip = ZipWriter::new(file.as_file_mut());
    zip.start_file("extension/package.json", SimpleFileOptions::default())?;
    serde_json::to_writer(
        &mut zip,
        &serde_json::json!({
            "publisher": "local", "name":name, "version":version, "engines":{"vscode":"*"},
            "extensionDependencies":deps, "extensionPack":["other.optional"]
        }),
    )?;
    zip.start_file("extension/code.js", SimpleFileOptions::default())?;
    zip.write_all(b"fixture")?;
    zip.finish()?;
    inspect(file)
}

fn install(dir: &Path, package: Staged) -> Result<()> {
    let plan = Plan::new(
        dir,
        &list(dir)?,
        Default::default(),
        package,
        "source string or path must never be persisted".into(),
        None,
    )?;
    plan.commit(|_, _| true)?;
    Ok(())
}

fn fixture() -> Result<tempfile::TempDir> {
    fixture_in(tempfile::tempdir()?)
}

fn fixture_in(tmp: tempfile::TempDir) -> Result<tempfile::TempDir> {
    let dir = tmp.path();
    install(dir, package(dir, "helper", "1.0.0", &[])?)?;
    install(dir, package(dir, "demo", "1.0.0", &["local.helper"])?)?;
    install(dir, package(dir, "demo", "2.0.0", &[])?)?;
    Ok(tmp)
}

fn catalog(dir: &Path) -> Result<Catalog> {
    Catalog::read(dir, ROOT, &dir.join("local.demo.vsix"))
}

fn restore(dir: &Path) -> Result<Plan> {
    catalog(dir)?.plan(0, dir, &list(dir)?, Default::default())
}

#[test]
fn rollback_and_forward_review_exact_bytes_dependencies_and_disabled_state() -> Result<()> {
    let tmp = fixture()?;
    let dir = tmp.path();
    let current = dir.join("local.demo.vsix");
    let prior = fs::read(Index::read(dir)?.previous[0].path(dir))?;
    let newer = fs::read(&current)?;
    let disabled = enablement::change(dir, &Default::default(), "local.helper", false)?;
    let disabled = enablement::change(dir, &disabled, ROOT, false)?;
    let mut plan = restore(dir)?;
    assert!(plan.missing()?.is_empty());
    assert_eq!(plan.optional_members()?, ["other.optional"]);
    let summary = plan.summary();
    assert!(summary.contains("2.0.0 → 1.0.0 · Disabled"));
    assert!(summary.contains("local.helper 1.0.0 · Disabled"));
    assert!(summary.contains("Local VSIX · No verified signature"));
    assert!(summary.contains(&Index::read(dir)?.previous[0].hash));
    assert!(
        !fs::read_to_string(dir.join(".offline-versions/index.json"))?.contains("source string")
    );
    let trial = plan.testing_paths()?;
    let (_disabled, copies) =
        profiles::Selection::default().launch(dir, &trial, plan.offline_trial())?;
    assert_eq!(copies.unwrap().len(), 2);
    // Host rejection does not consume the old version or change the live one.
    assert!(plan.commit(|id, _| id != "local.helper").is_err());
    assert_eq!(fs::read(&current)?, newer);
    restore(dir)?.commit(|_, _| true)?;
    assert_eq!(fs::read(&current)?, prior);
    assert_eq!(enablement::read(dir)?, disabled);
    let forward = restore(dir)?;
    assert!(forward.summary().contains("1.0.0 → 2.0.0"));
    forward.commit(|_, _| true)?;
    assert_eq!(fs::read(&current)?, newer);
    assert_eq!(enablement::read(dir)?, disabled);
    forget(dir, ROOT)?;
    assert!(catalog(dir).is_err());
    assert!(Index::read(dir)?.previous.is_empty());
    Ok(())
}

#[test]
fn cache_and_live_changes_block_picker_trial_and_publish() -> Result<()> {
    for point in [
        "picker",
        "review",
        "publish",
        "live",
        "dependency",
        "disabled",
    ] {
        let tmp = fixture()?;
        let dir = tmp.path();
        let current = dir.join("local.demo.vsix");
        let before = fs::read(&current)?;
        let cached = Index::read(dir)?.previous[0].path(dir);
        let menu = catalog(dir)?;
        if point == "picker" {
            fs::write(&cached, b"tampered")?;
            assert!(menu.plan(0, dir, &list(dir)?, Default::default()).is_err());
        } else {
            let mut plan = menu.plan(0, dir, &list(dir)?, Default::default())?;
            if point == "publish" {
                plan.testing_paths()?;
            }
            match point {
                "live" => {
                    fs::write(&current, b"replaced")?;
                    assert!(plan.testing_paths().is_err());
                    assert!(catalog(dir).is_err());
                    continue;
                }
                "dependency" => fs::write(dir.join("local.helper.vsix"), b"changed")?,
                "disabled" => {
                    enablement::change(dir, &Default::default(), ROOT, false)?;
                }
                _ => fs::write(&cached, b"replaced")?,
            }
            if point == "publish" {
                assert!(plan.commit(|_, _| true).is_err());
            } else {
                assert!(plan.testing_paths().is_err());
            }
        }
        assert_eq!(fs::read(&current)?, before);
    }
    Ok(())
}

#[test]
fn never_resolve_missing_requirements_or_session_overrides_online() -> Result<()> {
    let tmp = fixture()?;
    let dir = tmp.path();
    for id in [ROOT, "local.helper"] {
        assert!(
            catalog(dir)?
                .plan(0, dir, &list(dir)?, BTreeSet::from([id.into()]))
                .is_err()
        );
    }
    fs::remove_file(dir.join("local.helper.vsix"))?;
    let error = restore(dir).err().unwrap().to_string();
    assert!(error.contains("local.helper") && error.contains("Offline restore requires"));
    Ok(())
}

#[test]
fn selection_changes_and_unapproved_named_profile_updates_do_not_grant_offline_restore()
-> Result<()> {
    let parent = tempfile::tempdir()?;
    let tmp = fixture_in(tempfile::tempdir_in(parent.path())?)?;
    let ws = tmp.path();
    let before = profiles::Selection::default();
    let mut review = profiles::Review::prepare(
        ws,
        &before,
        profiles::Source::Create {
            name: "Shared".into(),
            copy: true,
        },
    )?;
    let _lock = before.lock(ws)?;
    let pending = restore(ws)?;
    review.publish(ws)?;
    before.replace(ws, &review.next)?;
    let dir = review.next.checked_dir(ws)?;
    assert!(pending.candidate(ws, &before).is_err());
    assert!(pending.candidate(ws, &review.next).is_err());
    assert!(catalog(&dir).is_err());
    assert!(!dir.join(".offline-versions").exists());
    let next = Plan::new(
        &dir,
        &list(&dir)?,
        Default::default(),
        package(&dir, "demo", "3.0.0", &[])?,
        "local".into(),
        None,
    )?;
    let approval = next.candidate(ws, &review.next)?;
    review.next.replace(ws, &approval)?;
    next.commit(|_, _| true)?;
    let mut plan = restore(&dir)?;
    let reverted = plan.candidate(ws, &approval)?;
    assert!(plan.offline_trial() == reverted.approved());
    let trial = plan.testing_paths()?;
    approval.launch(ws, &trial, plan.offline_trial())?;
    approval.replace(ws, &reverted)?;
    plan.commit(|_, _| true)?;
    assert!(approval.checked_dir(ws).is_err());
    assert!(reverted.checked_dir(ws).is_ok());
    assert_eq!(
        details::manifest(&ws.join("local.demo.vsix"))?.version,
        "2.0.0"
    );
    Ok(())
}

#[test]
fn offline_verification_rechecks_saved_signature_and_rejects_forged_evidence() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let mut signed = package(dir, "demo", "1.0.0", &[])?;
    let signer = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let bytes = fs::read(signed.file.path())?;
    let proof = serde_json::from_value(serde_json::json!({
        "key":signer.public_key().as_ref(), "signature":signer.sign(&bytes).as_ref()
    }))?;
    signed.origin = Origin::OpenVsx(Some(proof));
    install(dir, signed)?;
    let mut unsigned = package(dir, "demo", "2.0.0", &[])?;
    unsigned.origin = Origin::OpenVsx(None);
    install(dir, unsigned)?;
    assert!(restore(dir)?.summary().contains("Ed25519 signature"));
    let path = dir.join(".offline-versions/index.json");
    let mut index: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    index["previous"][0]["origin"]["OpenVsx"]["signature"] = serde_json::json!(vec![0; 64]);
    fs::write(path, serde_json::to_vec(&index)?)?;
    assert!(restore(dir).is_err());
    Ok(())
}

#[test]
fn late_cache_mutation_during_replacement_restores_the_original_version() -> Result<()> {
    let tmp = fixture()?;
    let dir = tmp.path();
    let live = dir.join("local.demo.vsix");
    let prior = fs::read(&live)?;
    let cached = Index::read(dir)?.previous[0].path(dir);
    let result = restore(dir)?.commit_with(
        |_, _| true,
        |file, path| {
            file.persist(path)?;
            fs::write(&cached, b"changed during publish")?;
            Ok(())
        },
    );
    assert!(result.is_err());
    assert_eq!(fs::read(live)?, prior);
    assert!(restore(dir).is_err());
    Ok(())
}

#[test]
fn failed_index_publication_restores_live_package_and_keeps_existing_cache() -> Result<()> {
    let tmp = fixture()?;
    let dir = tmp.path();
    let before = Index::read(dir)?;
    let hash = before
        .active
        .iter()
        .find(|r| r.id == ROOT)
        .unwrap()
        .hash
        .clone();
    let collision = dir.join(".offline-versions").join(format!("{hash}.vsix"));
    fs::write(&collision, b"other file")?;
    assert!(restore(dir)?.commit(|_, _| true).is_err());
    assert!(Index::read(dir)? == before);
    assert_eq!(fs::read(&collision)?, b"other file");
    assert_eq!(
        details::manifest(&dir.join("local.demo.vsix"))?.version,
        "2.0.0"
    );
    Ok(())
}

#[test]
fn retention_evicts_old_archives_and_never_scans_cache_as_installs() -> Result<()> {
    let tmp = fixture()?;
    let dir = tmp.path();
    for n in 3..=7 {
        install(dir, package(dir, "demo", &format!("{n}.0.0"), &[])?)?;
    }
    assert_eq!(list(dir)?.len(), 2);
    let versions = Index::read(dir)?
        .previous
        .into_iter()
        .map(|r| r.version)
        .collect::<Vec<_>>();
    assert_eq!(versions, ["6.0.0", "5.0.0", "4.0.0"]);
    assert_eq!(fs::read_dir(dir.join(".offline-versions"))?.count(), 4);
    Ok(())
}

#[cfg(unix)]
#[test]
fn linked_archives_and_unsafe_index_paths_fail_closed() -> Result<()> {
    let tmp = fixture()?;
    let dir = tmp.path();
    let cached = Index::read(dir)?.previous[0].path(dir);
    let alternate = dir.join("other");
    fs::rename(&cached, &alternate)?;
    std::os::unix::fs::symlink(&alternate, &cached)?;
    assert!(catalog(dir).is_err());
    let mut index = Index::read(dir)?;
    index.previous[0].hash = "../other".to_string();
    fs::write(
        dir.join(".offline-versions/index.json"),
        serde_json::to_vec(&index)?,
    )?;
    assert!(catalog(dir).is_err());
    assert!(forget(dir, ROOT).is_err());
    assert!(alternate.is_file());
    Ok(())
}
