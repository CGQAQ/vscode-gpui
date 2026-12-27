//! `extensions.allowed` in a plan. A test keeps its list until it ends.
use super::*;
use crate::installed::{allowed, policy::tests::choose};
use serde_json::json;

fn list_of(value: serde_json::Value) {
    choose(json!({allowed::SETTING: value}));
}

fn start(dir: &Path, package: Staged) -> Result<Plan> {
    Plan::new(
        dir,
        &list(dir)?,
        Default::default(),
        package,
        "local".into(),
        None,
    )
}

#[test]
fn only_allowed_packages_come_in_and_their_requirements_count() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let dir = dir.path();
    let refusal = |list: serde_json::Value| {
        list_of(list);
        let started = start(dir, stage(dir, "root", "1.0.0", &[])?);
        anyhow::Ok(started.err().map(|error| error.to_string()))
    };
    let no = "local.root cannot be installed because it is not in the allowed list.";
    assert_eq!(refusal(json!({"other": true}))?.as_deref(), Some(no));
    let version = refusal(json!({"local.root": ["2.0.0"]}))?.unwrap();
    assert!(version.contains("the version 1.0.0"), "{version}");
    assert_eq!(refusal(json!({"Local": true}))?, None);

    list_of(json!({"local.root": true}));
    let mut plan = start(dir, stage(dir, "root", "1.0.0", &["local.needed"])?)?;
    let missing = plan.missing()?;
    let fetch = |_: &str, dir: &Path| Ok((stage(dir, "needed", "1.0.0", &[])?, "local".into()));
    let error = plan.download_with(&missing, fetch).unwrap_err();
    let error = format!("{error:#}");
    assert!(
        error.contains("local.needed cannot be installed"),
        "{error}"
    );
    assert!(list(dir)?.is_empty());
    Ok(())
}

#[test]
fn members_of_a_pack_that_are_not_allowed_are_left_out() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let dir = dir.path();
    list_of(json!({"local": true, "local.no": false, "local.some": ["9.0.0"]}));
    let members = ["local.yes", "local.no", "local.some", "other.one"];
    let mut plan = start(dir, pack(dir, "root", "1.0.0", &[], &members)?)?;
    assert!(plan.missing()?.is_empty());
    assert_eq!(plan.optional_members()?, ["local.some", "local.yes"]);
    Ok(())
}

#[test]
fn a_list_that_changed_after_the_review_still_counts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let dir = dir.path();
    let mut plan = start(dir, stage(dir, "root", "1.0.0", &[])?)?;
    assert!(plan.missing()?.is_empty() && plan.is_current());
    list_of(json!({"local.root": false}));
    assert!(!plan.is_current());
    assert!(plan.testing_paths().is_err());
    assert!(plan.commit(|_, _| true).is_err() && list(dir)?.is_empty());
    Ok(())
}

#[test]
fn quiet_updates_need_the_list_and_a_check_of_signatures() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let dir = dir.path();
    let installed = [stage(dir, "root", "1.0.0", &[])?.install()?];
    let find = |settings: serde_json::Value| {
        choose(settings);
        let off = Default::default();
        Plan::quiet(dir, &installed, Default::default(), &off, |_, _, dir| {
            Ok(Some((stage(dir, "root", "2.0.0", &[])?, "local".into())))
        })
    };
    for (settings, reason) in [
        (json!({}), "Open VSX has no signature for it."),
        (
            json!({crate::installed::policy::VERIFY: false}),
            "Signatures are not checked.",
        ),
        (
            json!({allowed::SETTING: {"local.root": ["1.0.0"]}}),
            "It cannot be installed because the version 2.0.0 of this extension is not in the allowed list.",
        ),
    ] {
        let (plan, left) = find(settings)?;
        assert!(plan.is_none());
        assert_eq!(left, [("local.root".to_owned(), reason.to_owned())]);
    }
    Ok(())
}

#[test]
fn updates_for_another_computer_say_why_they_wait() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (dir, copy) = (dir.path().join("own"), dir.path().join("copy"));
    fs::create_dir_all(&dir)?;
    fs::create_dir_all(&copy)?;
    let kept = json!({"publisher": "local", "name": "root", "version": "1.0.0", "main": "a.js", "engines": {"vscode": "*"}});
    fs::write(copy.join("package.json"), kept.to_string())?;
    let known = BTreeMap::from([("local.root".to_owned(), ("1.0.0".to_owned(), copy))]);
    let find = |needs: &[&str]| {
        choose(json!({}));
        let present = BTreeSet::from(["local.root".to_owned(), "local.base".to_owned()]);
        Plan::quiet_there(&dir, &known, &present, |id, dir| {
            assert_eq!(id, "local.root");
            Ok(Some((stage(dir, "root", "2.0.0", needs)?, "local".into())))
        })
    };
    for (needs, reason) in [
        (&["local.base"][..], "Open VSX has no signature for it."),
        (
            &["local.other"][..],
            "It needs another extension that is not installed.",
        ),
    ] {
        let (plan, left) = find(needs)?;
        assert!(plan.is_none());
        assert_eq!(left, [("local.root".to_owned(), reason.to_owned())]);
    }

    // The user can still ask for it, and then sees the old version.
    let versions = BTreeMap::from([("local.root".to_owned(), "1.0.0".to_owned())]);
    let update = |version: &'static str| {
        Plan::updates_there(&dir, &versions, |_, current, dir| {
            assert_eq!(current.to_string(), "1.0.0");
            Ok(Some((stage(dir, "root", version, &[])?, "local".into())))
        })
    };
    let mut plan = update("2.0.0")?.unwrap();
    plan.send_there(&versions)?;
    let change = ("local.root", "1.0.0", "2.0.0");
    let change = (change.0.into(), change.1.into(), change.2.into());
    assert_eq!(plan.changes(), [change]);
    assert!(update("1.0.0").is_err() && list(&dir)?.is_empty());
    let nothing = Plan::updates_there(&dir, &versions, |_, _, _| Ok(None))?;
    assert!(nothing.is_none());
    Ok(())
}

#[test]
fn an_installed_package_says_who_it_is_by_its_manifest() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let dir = dir.path();
    let staged = stage(dir, "root", "1.0.0", &[])?;
    let list = allowed::Allowed::new(&json!({"local.root": ["1.0.0"]}));
    // Its file has a temporary name.
    assert_eq!(list.refusal_of(staged.file.path()), None);
    let other = allowed::Allowed::new(&json!({"local.root": ["1.1.0"]}));
    let (id, _) = other.refusal_of(staged.file.path()).unwrap();
    assert_eq!(id, "local.root");
    let broken = dir.join("local.broken.vsix");
    fs::write(&broken, "no package")?;
    assert_eq!(list.refusal_of(&broken).unwrap().0, "local.broken");
    assert_eq!(allowed::Allowed::All.refusal_of(&broken), None);
    Ok(())
}
