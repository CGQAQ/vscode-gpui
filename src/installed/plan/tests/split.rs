//! One wish of the user brings packages to two computers.
use super::*;

fn chosen(dir: &Path, names: &[(&str, &str, &[&str])]) -> Result<Plan> {
    let ids: Vec<_> = names
        .iter()
        .map(|(name, ..)| format!("local.{name}"))
        .collect();
    let plan = Plan::chosen_with(dir, &[], Default::default(), &ids, |id, dir| {
        let mut names = names.iter();
        let (name, version, needs) = names
            .find(|(name, ..)| id == format!("local.{name}"))
            .unwrap();
        Ok(Some((stage(dir, name, version, needs)?, "test".into())))
    })?;
    Ok(plan.unwrap())
}

#[test]
fn a_plan_keeps_what_belongs_on_its_side() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut plan = chosen(
        dir.path(),
        &[("theme", "1.0.0", &[]), ("tool", "1.0.0", &["local.base"])],
    )?;
    plan.keep(|id| id != "local.theme");
    assert_eq!(plan.root_ids().collect::<Vec<_>>(), ["local.tool"]);
    assert_eq!(plan.staged_version("local.theme"), None);
    assert_eq!(plan.missing()?, ["local.base"]);
    plan.keep(|_| false);
    assert_eq!(plan.roots(), 0);
    Ok(())
}

#[test]
fn a_plan_for_another_computer_knows_what_it_has() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let known = |version: &str| {
        let known = [("local.tool", version), ("local.base", "1.0.0")];
        known
            .map(|(id, version)| (id.to_owned(), version.to_owned()))
            .into()
    };
    let tool = |version| chosen(dir.path(), &[("tool", version, &["local.base"])]);
    let mut plan = tool("2.0.0")?;
    plan.send_there(&known("1.0.0"))?;
    // What it needs is there already.
    assert!(plan.missing()?.is_empty());
    assert_eq!(plan.previous(), Some("1.0.0"));
    for version in ["2.0.0", "3.0.0"] {
        let error = tool("2.0.0")?.send_there(&known(version)).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("local.tool {version} is installed there, and 2.0.0 is not newer.")
        );
    }
    Ok(())
}
