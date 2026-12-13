use super::*;

struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    other: PathBuf,
    origin: PathBuf,
}

use super::fixture::{run, seed, write};

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let base = crate::workspace::canonicalize(temp.path()).unwrap();
        let (root, other, origin) = seed(&base);
        Self {
            _temp: temp,
            root,
            other,
            origin,
        }
    }

    fn plan(&self, action: Action) -> Plan {
        Plan::prepare(&self.root, action).unwrap()
    }
    fn head(&self) -> String {
        run(&self.root, &["rev-parse", "HEAD"])
    }
    fn remote(&self) -> String {
        run(&self.origin, &["rev-parse", "refs/heads/main"])
    }
    fn advance(&self, text: &str) -> String {
        let next = write(&self.other, text);
        run(&self.other, &["push", "origin", "main"]);
        next
    }
}

#[test]
fn fetch_advances_tracking_only_pull_fast_forwards_and_push_uses_only_the_reviewed_branch()
-> Result<()> {
    let repo = Fixture::new();
    let old = repo.head();
    let head = repo.advance("upstream");
    let f = repo.plan(Action::Fetch);
    assert!(f.review(0)?.contains(repo.origin.to_str().unwrap()));
    f.run(0)?;
    assert_eq!(repo.head(), old);
    assert_eq!(
        run(&repo.root, &["rev-parse", "refs/remotes/origin/main"]),
        head
    );
    assert_eq!(fs::read_to_string(repo.root.join("file"))?, "initial");
    repo.plan(Action::Pull).run(0)?;
    assert_eq!(repo.head(), head);
    assert_eq!(fs::read_to_string(repo.root.join("file"))?, "upstream");
    let pushed = write(&repo.root, "local");
    run(&repo.root, &["tag", "private-tag"]);
    run(&repo.root, &["branch", "private-branch"]);
    run(&repo.root, &["config", "push.followTags", "true"]);
    run(&repo.root, &["config", "remote.origin.mirror", "true"]);
    let p = repo.plan(Action::Push);
    assert!(p.review(0)?.contains(&pushed));
    p.run(0)?;
    assert_eq!(repo.remote(), pushed);
    assert_eq!(run(&repo.root, &["rev-parse", "origin/main"]), pushed);
    assert_eq!(
        run(&repo.origin, &["for-each-ref", "--format=%(refname)"]),
        "refs/heads/main"
    );
    Ok(())
}

#[test]
fn diverged_branches_never_force_push_or_create_a_merge() {
    let repo = Fixture::new();
    let remote = repo.advance("theirs");
    let local = write(&repo.root, "ours");
    assert!(repo.plan(Action::Push).run(0).is_err());
    assert!(repo.plan(Action::Pull).run(0).is_err());
    assert_eq!(repo.head(), local);
    assert_eq!(repo.remote(), remote);
    assert_eq!(fs::read_to_string(repo.root.join("file")).unwrap(), "ours");
}

#[test]
fn rejects_changed_tips_rewritten_tracking_and_remote_replacement() {
    let repo = Fixture::new();
    let old = repo.head();
    let p = repo.plan(Action::Push);
    let local = write(&repo.root, "new");
    assert!(p.run(0).is_err());
    assert_eq!(repo.remote(), old);
    run(
        &repo.root,
        &["update-ref", "refs/remotes/origin/main", &local],
    );
    assert!(repo.plan(Action::Fetch).run(0).is_err());
    assert_eq!(
        run(&repo.root, &["rev-parse", "refs/remotes/origin/main"]),
        local
    );
    let p = repo.plan(Action::Push);
    run(
        &repo.root,
        &["remote", "set-url", "origin", repo.other.to_str().unwrap()],
    );
    assert!(p.run(0).is_err());
    assert_eq!(repo.remote(), old);
}

#[test]
fn rejects_unsafe_or_multiple_urls_without_printing_the_secret() {
    let repo = Fixture::new();
    for url in [
        "https://name:private-value@example.invalid/project",
        "ext::private-value",
        "../private-value",
        "https://example.invalid/project?key=private-value",
        "ssh://other@example.invalid/private-value",
    ] {
        run(&repo.root, &["remote", "set-url", "origin", url]);
        let err = Plan::prepare(&repo.root, Action::Fetch).unwrap_err();
        assert!(!format!("{err:#}").contains("private-value"));
    }
    run(
        &repo.root,
        &["remote", "set-url", "origin", repo.origin.to_str().unwrap()],
    );
    run(
        &repo.root,
        &[
            "remote",
            "set-url",
            "--add",
            "--push",
            "origin",
            repo.origin.to_str().unwrap(),
        ],
    );
    run(
        &repo.root,
        &[
            "remote",
            "set-url",
            "--add",
            "--push",
            "origin",
            repo.other.to_str().unwrap(),
        ],
    );
    assert!(Plan::prepare(&repo.root, Action::Push).is_err());
}

#[test]
fn dirty_and_ignored_files_survive_pull_rejection() -> Result<()> {
    let repo = Fixture::new();
    let old = repo.head();
    fs::write(repo.other.join("ignored"), "upstream")?;
    repo.advance("theirs");
    fs::create_dir_all(repo.root.join(".git/info"))?;
    fs::write(repo.root.join(".git/info/exclude"), "/ignored\n")?;
    fs::write(repo.root.join("ignored"), "mine")?;
    let p = repo.plan(Action::Pull);
    fs::write(repo.root.join("file"), "edited")?;
    assert!(p.run(0).is_err());
    assert!(Plan::prepare(&repo.root, Action::Pull).is_err());
    fs::write(repo.root.join("file"), "initial")?;
    assert!(repo.plan(Action::Pull).run(0).is_err());
    assert_eq!(repo.head(), old);
    assert_eq!(fs::read_to_string(repo.root.join("ignored"))?, "mine");
    Ok(())
}

#[test]
fn stash_detects_further_typing_and_restores_index_and_untracked_files_without_dropping()
-> Result<()> {
    let repo = Fixture::new();
    let file = repo.root.join("file");
    let loose = repo.root.join("untracked");
    fs::write(&file, "staged")?;
    run(&repo.root, &["add", "file"]);
    fs::write(&file, "edited")?;
    let stale = repo.plan(Action::Stash);
    fs::write(&file, "second")?;
    assert!(stale.run(0).is_err());
    fs::write(&loose, "extra")?;
    repo.plan(Action::Stash).run(0)?;
    assert_eq!(fs::read_to_string(&loose)?, "extra");
    assert_eq!(fs::read_to_string(&file)?, "initial");
    repo.plan(Action::StashUntracked).run(0)?;
    assert!(!loose.exists());
    let p = repo.plan(Action::Apply);
    assert_eq!(p.stashes.len(), 2);
    p.run(1)?;
    assert_eq!(run(&repo.root, &["show", ":file"]), "staged");
    assert_eq!(fs::read_to_string(&file)?, "second");
    assert!(p.run(0).is_err());
    assert_eq!(stashes(&repo.root)?, p.stashes);
    repo.plan(Action::Stash).run(0)?;
    assert!(p.run(0).is_err());
    repo.plan(Action::Apply).run(1)?;
    assert_eq!(fs::read_to_string(&loose)?, "extra");
    Ok(())
}

#[test]
fn stash_never_overwrites_an_ignored_replacement() -> Result<()> {
    let repo = Fixture::new();
    let path = repo.root.join("ignored");
    fs::write(&path, "new file")?;
    run(&repo.root, &["add", "ignored"]);
    repo.plan(Action::Stash).run(0)?;
    fs::create_dir_all(repo.root.join(".git/info"))?;
    fs::write(repo.root.join(".git/info/exclude"), "/ignored\n")?;
    fs::write(&path, "keep me")?;
    assert!(repo.plan(Action::Apply).run(0).is_err());
    assert_eq!(fs::read_to_string(path)?, "keep me");
    assert_eq!(stashes(&repo.root)?.len(), 1);
    Ok(())
}

#[test]
fn filtered_files_and_conflicting_operations_block_stash() -> Result<()> {
    let repo = Fixture::new();
    fs::write(repo.root.join("file"), "keep")?;
    fs::write(repo.root.join(".gitattributes"), "file filter=example\n")?;
    assert!(Plan::prepare(&repo.root, Action::Stash).is_err());
    fs::write(repo.root.join(".gitattributes"), "")?;
    let plan = repo.plan(Action::Stash);
    fs::write(repo.root.join(".git/MERGE_HEAD"), repo.head())?;
    assert!(plan.run(0).is_err());
    assert_eq!(fs::read_to_string(repo.root.join("file"))?, "keep");
    Ok(())
}
