//! Branches that nobody should commit to by mistake.
use super::*;
use flow::{Flow, Step};
use globset::GlobBuilder;

/// What happens before a commit to the current branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Guard {
    Nothing,
    Ask,
    NewBranch,
}

pub(super) fn fits(pattern: &str, name: &str) -> bool {
    let (wanted, pattern) = match pattern.strip_prefix('!') {
        Some(rest) => (false, rest),
        None => (true, pattern),
    };
    let glob = GlobBuilder::new(pattern).literal_separator(true).build();
    glob.is_ok_and(|glob| glob.compile_matcher().is_match(name) == wanted)
}

/// Whether one of the patterns in the setting has this name.
fn protects(setting: &Value, name: &str) -> bool {
    let patterns = match setting {
        Value::Array(all) => all.as_slice(),
        one => std::slice::from_ref(one),
    };
    let patterns = patterns.iter().filter_map(Value::as_str).map(str::trim);
    patterns
        .filter(|pattern| !pattern.is_empty())
        .any(|pattern| fits(pattern, name))
}

impl Flow {
    /// Before a commit to a branch that is protected.
    pub(super) async fn check_branch(&mut self) -> Step {
        let guard = self.app(|app, _, _| app.branch_guard())?;
        let text = "You are trying to commit to a protected branch. How would you like to proceed?";
        let buttons = ["Commit to a New Branch", "Commit Anyway"];
        let new = match guard {
            Guard::Nothing => false,
            Guard::NewBranch => true,
            Guard::Ask => self.ask(text, &buttons).await? == 0,
        };
        if new {
            self.new_branch(None, "HEAD").await?;
        }
        Ok(())
    }
}

impl Workbench {
    pub(in crate::workbench) fn protects_branch(&self, name: &str) -> bool {
        let own = (self.git.own_branch() == Some(name)).then(|| self.git.tracking.upstream());
        let remote = own.flatten().map(|(remote, _)| remote);
        self.protects_branch_in(self.git_root(), name, remote)
    }

    /// The settings can protect a branch, and extensions one that follows a
    /// remote.
    pub(super) fn protects_branch_in(&self, root: &Path, name: &str, remote: Option<&str>) -> bool {
        protects(self.git_setting_in(root, "branchProtection"), name)
            || self.git_api.protects(root, name, remote)
    }

    pub(in crate::workbench) fn branch_guard(&self) -> Guard {
        let branch = self.git.own_branch();
        if !branch.is_some_and(|branch| self.protects_branch(branch)) {
            return Guard::Nothing;
        }
        match self.git_setting("branchProtectionPrompt").as_str() {
            Some("alwaysCommit") => Guard::Nothing,
            Some("alwaysCommitToNewBranch") => Guard::NewBranch,
            _ => Guard::Ask,
        }
    }
}

#[test]
fn patterns_name_branches() {
    let is = |setting: Value, name| protects(&setting, name);
    assert!(is(json!(["main", "release/*"]), "main"));
    assert!(is(json!(["main", " release/* "]), "release/1"));
    assert!(!is(json!(["main", "release/*"]), "release/1/a"));
    assert!(is(json!(["release/**"]), "release/1/a"));
    assert!(is(json!(["{a,b}"]), "b"));
    assert!(is(json!(["!main"]), "topic") && !is(json!(["!main"]), "main"));
    assert!(is(json!("main"), "main"));
    for setting in [
        json!([]),
        json!([""]),
        json!(["["]),
        Value::Null,
        json!([1]),
    ] {
        assert!(!is(setting.clone(), "main"), "{setting}");
    }
}
