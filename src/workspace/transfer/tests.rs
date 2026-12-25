use super::*;
use std::fs::File;

#[test]
fn moves_go_back_to_different_folders_together() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let base = canonicalize(dir.path())?;
    let roots = ["one", "two"].map(|name| base.join(name));
    for folder in ["one/a", "one/b", "two"] {
        fs::create_dir_all(base.join(folder))?;
    }
    for file in ["one/b/x", "one/b/y", "one/b/z"] {
        fs::write(base.join(file), file)?;
    }
    let project = Project::open(roots.to_vec())?;
    let pair = |from: &str, to: &str| (base.join(from), base.join(to));
    let pairs = [
        pair("one/b/x", "one/a/x"),
        pair("one/b/y", "two/y"),
        pair("one/b/z", "one/a/z"),
    ];
    let plan = Plan::moves(&project, &pairs)?;
    assert_eq!(plan.folders().count(), 2);
    assert_eq!(plan.folder(), base.join("one/a"));
    // A name that is taken by now stops everything.
    fs::write(base.join("one/a/z"), "other")?;
    assert!(plan.commit(&project, None).is_err());
    assert!(base.join("one/b/x").exists() && !base.join("two/y").exists());
    assert!(Plan::moves(&project, &pairs).is_err());
    fs::remove_file(base.join("one/a/z"))?;
    plan.commit(&project, None)?;
    assert_eq!(fs::read_to_string(base.join("two/y"))?, "one/b/y");
    assert_eq!(base.join("one/b").read_dir()?.count(), 0);
    // The folder that it came from is gone.
    fs::remove_dir(base.join("one/b"))?;
    let back = [pair("two/y", "one/b/y")];
    assert!(Plan::moves(&project, &back).is_err());
    Ok(())
}

struct Fixture {
    _scratch: tempfile::TempDir,
    first: PathBuf,
    second: PathBuf,
    third: PathBuf,
    project: Project,
}

fn fixture() -> Result<Fixture> {
    let scratch = tempfile::tempdir()?;
    let path = canonicalize(scratch.path())?;
    let [first, second, third] = ["First root", "日本語", "third"].map(|s| path.join(s));
    for p in [&first, &second, &third] {
        fs::create_dir(p)?;
    }
    let project = Project::open(vec![first.clone(), second.clone(), third.clone()])?;
    Ok(Fixture {
        _scratch: scratch,
        first,
        second,
        third,
        project,
    })
}

fn copy(plan: &Plan, project: &Project) -> Result<Vec<Replaced>> {
    let staged = plan.stage(&AtomicBool::new(false))?;
    Ok(plan.commit(project, Some(staged))?.replaced)
}

#[test]
fn grouped_moves_keep_existing_names_and_skip_explicitly_excluded_files() -> Result<()> {
    let f = fixture()?;
    let left = f.first.join("same.txt");
    let right = f.third.join("same.txt");
    let skip = f.first.join("stay");
    let nested = f.first.join("lib");
    fs::create_dir(&nested)?;
    fs::write(nested.join("child"), "inside")?;
    for (path, bytes) in [
        (&left, "first"),
        (&right, "third"),
        (&skip, "skipped"),
        (&f.second.join("same.txt"), "existing"),
        (&f.second.join("same copy.txt"), "existing too"),
    ] {
        fs::write(path, bytes)?;
    }
    let paths = [
        left.clone(),
        right.clone(),
        nested.join("child"),
        nested.clone(),
        skip.clone(),
    ];
    let selection = Selection::capture(&f.project, Action::Move, &paths)?;
    let mut review = selection.plan(&f.project, &f.second, Naming::Simple)?;
    assert_eq!(review.entries.len(), 4);
    assert!(review.entries[0].conflict && review.entries[1].conflict);
    assert!(!review.entries[2].conflict);
    review.entries.retain(|item| item.from() != skip);
    assert_eq!(f.second.read_dir()?.count(), 2);
    review.commit(&f.project, None)?;
    assert_eq!(fs::read_to_string(f.second.join("same.txt"))?, "existing");
    assert_eq!(
        fs::read_to_string(f.second.join("same copy.txt"))?,
        "existing too"
    );
    assert_eq!(
        fs::read_to_string(f.second.join("same copy 2.txt"))?,
        "first"
    );
    assert_eq!(
        fs::read_to_string(f.second.join("same copy 3.txt"))?,
        "third"
    );
    assert_eq!(fs::read_to_string(f.second.join("lib/child"))?, "inside");
    assert_eq!(fs::read_to_string(skip)?, "skipped");
    assert!(!left.exists() && !right.exists() && !nested.exists());
    assert!(
        selection
            .plan(&f.project, &f.second, Naming::Simple)
            .is_err()
    );
    Ok(())
}

#[test]
fn recursive_copy_and_same_folder_duplicate_preserve_binary_data_and_empty_directories()
-> Result<()> {
    let f = fixture()?;
    let path = f.first.join("lib.js");
    let second = f.first.join(".env");
    fs::create_dir_all(path.join("deep/empty"))?;
    fs::write(path.join("deep/data.bin"), [0, 255, 128, 0])?;
    fs::write(&second, "abc")?;
    let selection = Selection::capture(&f.project, Action::Copy, &[path.clone(), second])?;
    let plan = selection.plan(&f.project, &f.second, Naming::Simple)?;
    copy(&plan, &f.project)?;
    copy(
        &selection.plan(&f.project, &f.first, Naming::Simple)?,
        &f.project,
    )?;
    for dir in [path, f.first.join("lib.js copy"), f.second.join("lib.js")] {
        assert!(dir.join("deep/empty").is_dir());
        assert_eq!(fs::read(dir.join("deep/data.bin"))?, [0, 255, 128, 0]);
    }
    assert_eq!(fs::read_to_string(f.first.join(".env copy"))?, "abc");
    assert_eq!(f.second.read_dir()?.count(), 2);
    Ok(())
}

#[test]
fn cancellation_and_staging_failure_clean_up_without_publishing() -> Result<()> {
    let f = fixture()?;
    let a = f.first.join("first.txt");
    let b = f.first.join("second");
    fs::write(&a, "first")?;
    fs::create_dir(&b)?;
    let plan = Selection::capture(&f.project, Action::Copy, &[a.clone(), b.clone()])?.plan(
        &f.project,
        &f.second,
        Naming::Simple,
    )?;
    assert!(plan.stage(&AtomicBool::new(true)).is_err());
    assert_eq!(f.second.read_dir()?.count(), 0);
    drop(plan.stage(&AtomicBool::new(false))?); // window closed after staging
    assert_eq!(f.second.read_dir()?.count(), 0);
    fs::create_dir(b.join(".git"))?;
    assert!(plan.stage(&AtomicBool::new(false)).is_err());
    assert_eq!(f.second.read_dir()?.count(), 0);
    assert_eq!(fs::read_to_string(a)?, "first");
    assert!(b.join(".git").is_dir());
    Ok(())
}

#[test]
fn late_failure_rolls_back_published_files_in_reverse_order() -> Result<()> {
    let f = fixture()?;
    let paths = ["one", "two", "three"].map(|name| f.first.join(name));
    for path in &paths {
        fs::write(path, "saved")?;
    }
    let plan = Selection::capture(&f.project, Action::Copy, &paths)?.plan(
        &f.project,
        &f.second,
        Naming::Simple,
    )?;
    let staged = plan.stage(&AtomicBool::new(false))?;
    fs::remove_file(&staged.top[2].as_ref().unwrap().0)?; // final publish fails after two successful moves
    assert!(plan.commit(&f.project, Some(staged)).is_err());
    for path in paths {
        assert_eq!(fs::read_to_string(path)?, "saved");
    }
    assert_eq!(f.second.read_dir()?.count(), 0);
    Ok(())
}

#[test]
fn stale_source_destination_and_project_abort_entire_move() -> Result<()> {
    let f = fixture()?;
    let paths = ["one", "two"].map(|name| f.first.join(name));
    for path in &paths {
        fs::write(path, "saved")?;
    }
    let selection = Selection::capture(&f.project, Action::Move, &paths)?;
    let plan = selection.plan(&f.project, &f.second, Naming::Simple)?;
    let limited = Project::single(f.first.clone());
    assert!(plan.commit(&limited, None).is_err());
    let conflict = f.second.join("two");
    fs::write(&conflict, "arrived later")?;
    assert!(plan.commit(&f.project, None).is_err());
    assert_eq!(fs::read_to_string(conflict)?, "arrived later");
    let plan = selection.plan(&f.project, &f.second, Naming::Simple)?;
    fs::write(&paths[1], "edited during review")?;
    assert!(plan.commit(&f.project, None).is_err());
    assert!(
        selection
            .plan(&f.project, &f.second, Naming::Simple)
            .is_err()
    );
    assert_eq!(f.second.read_dir()?.count(), 1);
    assert_eq!(fs::read_to_string(&paths[0])?, "saved");
    assert_eq!(fs::read_to_string(&paths[1])?, "edited during review");
    Ok(())
}

#[test]
fn roots_protected_names_workspace_files_and_recursive_destinations_fail_closed() -> Result<()> {
    let mut f = fixture()?;
    let source = f.first.join("folder");
    let nested = source.join("nested");
    let protected = f.first.join(".git");
    fs::create_dir_all(&nested)?;
    fs::create_dir(&protected)?;
    let capture =
        |project: &Project, p: &Path| Selection::capture(project, Action::Move, &[p.to_owned()]);
    for p in [&f.first, &protected, &f.second.join("../third")] {
        assert!(capture(&f.project, p).is_err());
    }
    let selection = capture(&f.project, &source)?;
    for target in [
        &nested,
        &source,
        &protected,
        &f.first,
        &f.second.join("../third"),
    ] {
        assert!(selection.plan(&f.project, target, Naming::Simple).is_err());
    }
    f.project.file = Some(source.join("open.code-workspace"));
    assert!(capture(&f.project, &source).is_err());
    let project = Project::open(vec![f.first.clone(), nested])?;
    assert!(capture(&project, &source).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn links_cannot_redirect_copy_reads_writes_or_cleanup() -> Result<()> {
    use std::os::unix::fs::symlink;
    let f = fixture()?;
    let source = f.first.join("src");
    fs::create_dir(&source)?;
    let outside = f.third.join("outside");
    fs::write(&outside, "keep")?;
    symlink(&outside, source.join("linked"))?;
    let target = f.second.join("folder");
    fs::create_dir(&target)?;
    let capture = |p: &Path| Selection::capture(&f.project, Action::Copy, &[p.to_owned()]);
    assert!(capture(&source.join("linked")).is_err());
    let selection = capture(&source)?;
    let plan = selection.plan(&f.project, &target, Naming::Simple)?;
    assert!(copy(&plan, &f.project).is_err());
    assert_eq!(target.read_dir()?.count(), 0);
    fs::remove_dir(&target)?;
    symlink(&f.third, &target)?;
    assert!(selection.plan(&f.project, &target, Naming::Simple).is_err());
    assert!(plan.validate(&f.project).is_err());
    assert_eq!(fs::read_to_string(&outside)?, "keep");
    assert_eq!(f.third.read_dir()?.count(), 1);
    Ok(())
}

#[test]
fn a_copy_never_publishes_over_a_late_collision_or_a_changed_source() -> Result<()> {
    let f = fixture()?;
    let path = f.first.join("original.txt");
    let destination = f.second.join("original.txt");
    fs::write(&path, "saved")?;
    let plan = Selection::capture(&f.project, Action::Copy, std::slice::from_ref(&path))?.plan(
        &f.project,
        &f.second,
        Naming::Simple,
    )?;
    let staged = plan.stage(&AtomicBool::new(false))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let copy = &staged.top[0].as_ref().unwrap().0;
        let private = copy.parent().unwrap().metadata()?;
        assert_eq!(private.permissions().mode() & 0o077, 0);
    }
    fs::write(&destination, "created after review")?;
    assert!(plan.commit(&f.project, Some(staged)).is_err());
    assert_eq!(fs::read_to_string(&destination)?, "created after review");
    assert_eq!(f.second.read_dir()?.count(), 1);
    fs::remove_file(destination)?;
    let staged = plan.stage(&AtomicBool::new(false))?;
    fs::write(&path, "changed while copying")?;
    assert!(plan.commit(&f.project, Some(staged)).is_err());
    assert_eq!(f.second.read_dir()?.count(), 0);
    assert_eq!(fs::read_to_string(path)?, "changed while copying");
    Ok(())
}

#[test]
fn files_from_other_programs_are_copied_and_never_moved() -> Result<()> {
    let f = fixture()?;
    let elsewhere = tempfile::tempdir()?;
    let folder = elsewhere.path().join("photos");
    fs::create_dir(&folder)?;
    fs::write(folder.join("one.png"), [1, 2, 3])?;
    let inside = f.first.join("notes");
    fs::write(&inside, "inside")?;
    let selection = Selection::outside(&f.project, &[folder.clone(), inside.clone()])?;
    copy(
        &selection.plan(&f.project, &f.second, Naming::Simple)?,
        &f.project,
    )?;
    assert_eq!(fs::read(f.second.join("photos/one.png"))?, [1, 2, 3]);
    assert_eq!(fs::read_to_string(f.second.join("notes"))?, "inside");
    assert!(folder.join("one.png").exists() && inside.exists());
    // The whole workspace cannot go into one of its own folders.
    let parent = f.first.parent().unwrap().to_owned();
    let all = Selection::outside(&f.project, &[parent])?;
    assert!(all.plan(&f.project, &f.second, Naming::Simple).is_err());
    assert!(Selection::outside(&f.project, &[]).is_err());
    Ok(())
}

#[test]
fn replaced_files_wait_under_another_name_and_return_after_a_failure() -> Result<()> {
    let f = fixture()?;
    let paths = ["one", "two"].map(|name| f.first.join(name));
    for path in &paths {
        fs::write(path, "new")?;
        fs::write(f.second.join(path.file_name().unwrap()), "old")?;
    }
    let selection = Selection::capture(&f.project, Action::Copy, &paths)?;
    let plan = selection.plan(&f.project, &f.second, Naming::Replace)?;
    assert!(
        plan.entries
            .iter()
            .all(|item| item.conflict && item.replaces())
    );
    let staged = plan.stage(&AtomicBool::new(false))?;
    fs::remove_file(&staged.top[1].as_ref().unwrap().0)?;
    assert!(plan.commit(&f.project, Some(staged)).is_err());
    let read = |name: &str| fs::read_to_string(f.second.join(name)).unwrap();
    assert_eq!([read("one"), read("two")], ["old", "old"]);
    assert_eq!(f.second.read_dir()?.count(), 2);
    let replaced = copy(&plan, &f.project)?;
    assert_eq!([read("one"), read("two")], ["new", "new"]);
    assert_eq!(replaced.len(), 2);
    for old in &replaced {
        assert_eq!(fs::read_to_string(old.path())?, "old");
    }
    // In its own folder, a copy still gets a name of its own.
    let plan = selection.plan(&f.project, &f.first, Naming::Replace)?;
    assert!(plan.entries.iter().all(|item| !item.replaces()));
    copy(&plan, &f.project)?;
    assert_eq!(fs::read_to_string(f.first.join("one copy"))?, "new");
    // A later change to the other file calls the replacement off.
    let plan = selection.plan(&f.project, &f.second, Naming::Replace)?;
    fs::write(f.second.join("two"), "edited meanwhile")?;
    assert!(copy(&plan, &f.project).is_err());
    assert_eq!(read("two"), "edited meanwhile");
    Ok(())
}

fn far(f: &Fixture) -> Result<PathBuf> {
    let far = f.second.join("another disk");
    fs::create_dir(&far)?;
    Ok(far)
}

#[test]
fn a_move_to_another_disk_copies_and_then_deletes_the_originals() -> Result<()> {
    let f = fixture()?;
    let far = far(&f)?;
    let (file, folder) = (f.first.join("notes.txt"), f.first.join("src"));
    fs::create_dir_all(folder.join("deep/empty"))?;
    let locked = folder.join("deep/read only");
    for path in [&file, &locked] {
        fs::write(path, "text")?;
    }
    let long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    let times = fs::FileTimes::new().set_modified(long_ago);
    File::options().write(true).open(&file)?.set_times(times)?;
    let mut mode = locked.metadata()?.permissions();
    mode.set_readonly(true);
    fs::set_permissions(&locked, mode)?;
    let paths = [file.clone(), folder.clone()];
    let selection = Selection::capture(&f.project, Action::Move, &paths)?;
    assert!(
        !selection
            .plan(&f.project, &f.second, Naming::Simple)?
            .needs_copies()
    );
    let plan = selection.plan(&f.project, &far, Naming::Simple)?;
    assert!(plan.needs_copies() && plan.entries.iter().all(|item| item.apart));
    assert!(plan.commit(&f.project, None).is_err());
    let left = plan.commit(&f.project, Some(plan.stage(&AtomicBool::new(false))?))?;
    assert_eq!(fs::read_to_string(far.join("notes.txt"))?, "text");
    assert_eq!(far.join("notes.txt").metadata()?.modified()?, long_ago);
    assert_eq!(fs::read_to_string(far.join("src/deep/read only"))?, "text");
    assert!(far.join("src/deep/empty").is_dir());
    assert_eq!(far.read_dir()?.count(), 2);
    assert!(left.replaced.is_empty() && !file.exists() && !folder.exists());
    assert_eq!(f.first.read_dir()?.count(), 2);
    for original in &left.originals {
        original.delete()?;
    }
    assert_eq!(f.first.read_dir()?.count(), 0);
    Ok(())
}

#[test]
fn a_failed_move_to_another_disk_leaves_everything_as_it_was() -> Result<()> {
    let f = fixture()?;
    let far = far(&f)?;
    let [one, two, near] = ["one", "two", "near"].map(|name| f.first.join(name));
    for path in [&one, &two, &near] {
        fs::write(path, "saved")?;
    }
    // What stays on the disk needs no copy.
    let pairs = [
        (near.clone(), f.third.join("near")),
        (one.clone(), far.join("one")),
        (two.clone(), far.join("two")),
    ];
    let plan = Plan::moves(&f.project, &pairs)?;
    assert_eq!(
        plan.entries.iter().map(|to| to.apart).collect::<Vec<_>>(),
        [false, true, true]
    );
    let staged = plan.stage(&AtomicBool::new(false))?;
    assert!(staged.top[0].is_none());
    fs::remove_file(&staged.top[2].as_ref().unwrap().0)?;
    assert!(plan.commit(&f.project, Some(staged)).is_err());
    for path in [&one, &two, &near] {
        assert_eq!(fs::read_to_string(path)?, "saved");
    }
    assert_eq!(f.first.read_dir()?.count(), 3);
    assert_eq!(far.read_dir()?.count() + f.third.read_dir()?.count(), 0);
    // An original that changed in the meantime stays, too.
    let staged = plan.stage(&AtomicBool::new(false))?;
    fs::write(&two, "newer than its copy")?;
    assert!(plan.commit(&f.project, Some(staged)).is_err());
    assert_eq!(fs::read_to_string(&two)?, "newer than its copy");
    assert_eq!(far.read_dir()?.count(), 0);
    Ok(())
}
