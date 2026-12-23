//! Branches, tags and stashes: what lists say about them, and what Git does
//! with them.
use super::{tool::*, *};
use std::ffi::OsStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Kind {
    Branch,
    Remote,
    Tag,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Ref {
    pub kind: Kind,
    /// Such as `main`, `origin/main` or `v1`.
    pub name: String,
    pub commit: String,
    pub author: String,
    pub subject: String,
    pub time: i64,
    /// The full name of the branch that this one follows.
    pub upstream: String,
    /// How many commits only the other branch has, and how many this one.
    pub apart: Option<[usize; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Stash {
    pub commit: String,
    pub parents: Vec<String>,
    pub branch: String,
    pub text: String,
    pub time: i64,
}

/// A tag with a message is an object of its own, which names the commit.
const FORMAT: &str = "--format=%(refname)%00%(objectname)%00%(*objectname)\
    %00%(authorname)%00%(*authorname)%00%(committerdate:unix)%00%(*committerdate:unix)\
    %00%(subject)%00%(*subject)%00%(upstream)%00%(upstream:track)";

fn apart(track: &str) -> Option<[usize; 2]> {
    let count = |word: &str| {
        let (_, rest) = track.split_once(word)?;
        let digits = rest.trim_start().split([',', ']']).next()?;
        digits.parse().ok()
    };
    let found = [count("behind"), count("ahead")];
    (track != "[gone]").then_some(found.map(Option::unwrap_or_default))
}

fn parse_ref(line: &str) -> Option<Ref> {
    let fields: Vec<_> = line.split('\0').collect();
    let &[
        full,
        id,
        inner_id,
        author,
        inner_author,
        time,
        inner_time,
        subject,
        inner_subject,
        upstream,
        track,
    ] = fields.as_slice()
    else {
        return None;
    };
    let (kind, name) = [
        (Kind::Branch, "refs/heads/"),
        (Kind::Remote, "refs/remotes/"),
        (Kind::Tag, "refs/tags/"),
    ]
    .into_iter()
    .find_map(|(kind, start)| Some((kind, full.strip_prefix(start)?)))?;
    let inner = !inner_id.is_empty();
    let pick = |own: &str, other: &str| if inner { other } else { own }.to_owned();
    Some(Ref {
        kind,
        name: name.into(),
        commit: pick(id, inner_id),
        author: pick(author, inner_author),
        subject: pick(subject, inner_subject),
        time: pick(time, inner_time).parse().unwrap_or_default(),
        upstream: upstream.into(),
        apart: apart(track).filter(|_| !upstream.is_empty()),
    })
}

fn parse_stash(record: &str) -> Option<Stash> {
    let mut lines = record.splitn(4, '\n');
    let mut next = || lines.next();
    let (commit, parents, time, about) = (next()?, next()?, next()?, next()?);
    let known = ["WIP on ", "On "]
        .iter()
        .find_map(|start| about.strip_prefix(start)?.split_once(':'));
    let (branch, text) = known.unwrap_or(("", about));
    let text = text.trim();
    Some(Stash {
        commit: commit.into(),
        parents: parents.split_whitespace().map(str::to_owned).collect(),
        branch: branch.into(),
        text: if about.starts_with("WIP ") {
            format!("WIP ({text})")
        } else {
            text.into()
        },
        time: time.parse().unwrap_or_default(),
    })
}

/// How long ago something was. The long form is for places with more room.
pub(in crate::workbench) fn age(now: i64, time: i64, long: bool) -> String {
    let seconds = now - time;
    if (-30..30).contains(&seconds) {
        return "now".into();
    }
    let (count, short_word, long_word) = match seconds.abs() {
        n @ 0..60 => (n, "sec", "second"),
        n @ 60..3600 => (n / 60, "min", "minute"),
        n @ 3600..86400 => (n / 3600, "hr", "hour"),
        n @ 86400..604800 => (n / 86400, "day", "day"),
        n @ 604800..2592000 => (n / 604800, "wk", "week"),
        n @ 2592000..31536000 => (n / 2592000, "mo", "month"),
        n => (n / 31536000, "yr", "year"),
    };
    let future = seconds < 0;
    let word = if long && !future {
        long_word
    } else {
        short_word
    };
    let text = format!("{count} {word}{}", if count == 1 { "" } else { "s" });
    match (future, long) {
        (true, _) => format!("in {text}"),
        (_, true) => format!("{text} ago"),
        _ => text,
    }
}

impl Ref {
    /// Only the name of the branch that a remote starts with.
    pub fn is_remote_head(&self) -> bool {
        self.kind == Kind::Remote && self.name.ends_with("/HEAD")
    }

    /// The remote and its branch.
    pub fn remote(&self) -> Option<(&str, &str)> {
        let named = (self.kind == Kind::Remote).then(|| self.name.split_once('/'));
        named.flatten()
    }
}

/// Say what a merge, a rebase or a stash left behind.
fn stopped(error: Failure) -> Failure {
    let conflict = (error.stdout.lines()).any(|line| line.starts_with("CONFLICT ("));
    if conflict {
        error.because(Reason::Conflict)
    } else {
        error
    }
}

impl Tool {
    pub fn refs(&self, alphabetical: bool) -> Done<Vec<Ref>> {
        let mut args = vec!["for-each-ref"];
        if !alphabetical {
            args.push("--sort=-committerdate");
        }
        args.extend([FORMAT, "refs/heads", "refs/remotes", "refs/tags"]);
        let text = self.run(&args)?;
        Ok(text.lines().filter_map(parse_ref).collect())
    }

    /// Nobody can mean an option when they name a branch or a commit.
    pub(super) fn named<'a>(&self, name: &'a str) -> Done<&'a str> {
        if name.is_empty() || name.starts_with('-') {
            let text = format!("'{name}' is not a valid name");
            return Err(Failure::new(String::new(), text));
        }
        Ok(name)
    }

    pub fn checkout(&self, target: &str, how: &[&str]) -> Done {
        let target = self.named(target)?;
        let args = [
            &["checkout", "-q", "--no-overwrite-ignore"],
            how,
            &[target, "--"],
        ]
        .concat();
        self.run(&args).map(|_| ()).map_err(|error| {
            if error.stderr.contains("is already used by worktree at")
                || error.stderr.contains("is already checked out at")
            {
                error.because(Reason::InWorktree)
            } else {
                error
            }
        })
    }

    pub fn create_branch(&self, name: &str, from: &str) -> Done {
        // A file that Git ignores can be the only copy of what is in it.
        let how = [
            "--no-overwrite-ignore",
            "--no-track",
            "-b",
            self.named(name)?,
        ];
        let args = [&["checkout", "-q"], &how[..], &[self.named(from)?]].concat();
        self.run(&args).map(|_| ())
    }

    pub fn rename_branch(&self, name: &str) -> Done {
        let done = self.run(&["branch", "-m", self.named(name)?]);
        done.map(|_| ()).map_err(|error| {
            if error.stderr.contains("is not a valid branch name") {
                error.because(Reason::BadName)
            } else if error.stderr.contains("already exists") {
                error.because(Reason::NameTaken)
            } else {
                error
            }
        })
    }

    pub fn delete_branch(&self, name: &str, force: bool) -> Done {
        let how = if force { "-D" } else { "-d" };
        let done = self.run(&["branch", how, self.named(name)?]);
        done.map(|_| ()).map_err(|error| {
            if error.stderr.contains("is not fully merged") {
                error.because(Reason::NotMerged)
            } else {
                error
            }
        })
    }

    pub fn merge(&self, other: &str, sign: bool) -> Done {
        let mut args = vec!["merge"];
        if sign {
            args.push("-S");
        }
        args.push(self.named(other)?);
        let done = self.run(&args).map(|_| ());
        done.map_err(|error| self.explain(stopped(error)))
    }

    pub fn rebase(&self, onto: &str) -> Done {
        let done = self.run(&["rebase", self.named(onto)?]);
        done.map(|_| ())
            .map_err(|error| self.explain(stopped(error)))
    }

    pub fn cherry_pick(&self, commit: &str) -> Done {
        let done = self.run(&["cherry-pick", self.named(commit)?]);
        done.map(|_| ()).map_err(|error| {
            if (error.stderr).contains("The previous cherry-pick is now empty") {
                let _ = self.abort("cherry-pick");
                error.because(Reason::PickEmpty)
            } else if self
                .run(&["rev-parse", "-q", "--verify", "CHERRY_PICK_HEAD"])
                .is_ok()
            {
                error.because(Reason::PickConflict)
            } else {
                self.explain(error)
            }
        })
    }

    /// Give up a merge, a rebase or a cherry-pick.
    pub fn abort(&self, what: &str) -> Done {
        self.run(&[what, "--abort"]).map(|_| ())
    }

    pub fn create_tag(&self, name: &str, message: &str) -> Done {
        let name = self.named(name)?;
        let done = if message.is_empty() {
            self.run(&["tag", name])
        } else {
            self.run(&["tag", "-a", name, "-m", message])
        };
        done.map(|_| ()).map_err(|error| self.explain(error))
    }

    pub fn delete_tag(&self, name: &str) -> Done {
        self.run(&["tag", "-d", self.named(name)?]).map(|_| ())
    }

    pub fn stashes(&self) -> Done<Vec<Stash>> {
        let args = [
            "-c",
            "i18n.logOutputEncoding=UTF-8",
            "-c",
            "log.showSignature=false",
            "stash",
            "list",
            "-z",
            "--format=%H%n%P%n%ct%n%gs",
        ];
        let text = self.run(&args)?;
        let records = text.split('\0').filter(|record| !record.is_empty());
        Ok(records.filter_map(parse_stash).collect())
    }

    pub fn stash(&self, message: &str, untracked: bool, staged: bool) -> Done {
        let mut args = vec!["stash", "push"];
        for (wanted, arg) in [(untracked, "-u"), (staged, "-S")] {
            if wanted {
                args.push(arg);
            }
        }
        if !message.is_empty() {
            args.extend(["-m", message]);
        }
        self.run(&args)
            .map(|_| ())
            .map_err(|error| self.explain(error))
    }

    /// Bring back what the stash holds, and drop it if `pops`. The place of
    /// a stash changes with others, so its commit says whether it is there.
    pub fn unstash(&self, stash: &Stash, pops: bool) -> Done {
        let how = if pops { "pop" } else { "apply" };
        let place = self.place_of(stash)?;
        self.run(&["stash", how, &place])
            .map(|_| ())
            .map_err(|error| {
                let error = stopped(error);
                match error.reason {
                    Reason::Conflict => error.because(Reason::StashConflict),
                    _ => error,
                }
            })
    }

    pub fn drop_stash(&self, stash: &Stash) -> Done {
        let place = self.place_of(stash)?;
        self.run(&["stash", "drop", &place]).map(|_| ())
    }

    pub fn drop_stashes(&self) -> Done {
        self.run(&["stash", "clear"]).map(|_| ())
    }

    fn place_of(&self, stash: &Stash) -> Done<String> {
        let mut all = self.stashes()?.into_iter();
        let place = all.position(|other| other.commit == stash.commit);
        place.map(|ix| format!("stash@{{{ix}}}")).ok_or_else(|| {
            let text = "This stash is not there any more.".into();
            Failure::new(String::new(), text)
        })
    }

    /// The files of a stash. Files that Git did not know are in a commit of
    /// their own, which has nothing before it.
    pub fn stash_files(&self, stash: &Stash) -> Done<Vec<Revision>> {
        let list = |args: &[&str]| {
            let args: Vec<_> = args.iter().map(OsStr::new).collect();
            let names = self.bytes(&args, None, false)?;
            let names = names.split(|&byte| byte == 0).filter(|p| !p.is_empty());
            let paths = names.filter_map(|name| Some(file_path(name).ok()?.to_owned()));
            Done::Ok(paths.collect::<Vec<_>>())
        };
        let mut files = vec![];
        if let Some(base) = stash.parents.first() {
            let args = ["diff-tree", "-r", "-z", "--name-only", "--no-renames"];
            let paths = list(&[&args[..], &[base, &stash.commit]].concat())?;
            files.extend((paths.into_iter()).map(|path| {
                Revision::of_file(self.top(), path, &stash.commit, Some(base), stash.time)
            }));
        }
        if let Some(new) = stash.parents.get(2) {
            let paths = list(&["ls-tree", "-r", "-z", "--name-only", new])?;
            files.extend(
                (paths.into_iter())
                    .map(|path| Revision::of_file(self.top(), path, new, None, stash.time)),
            );
        }
        Ok(files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::{run, write};

    fn names(refs: &[Ref]) -> Vec<&str> {
        refs.iter().map(|item| item.name.as_str()).collect()
    }

    fn branch(root: &Path) -> String {
        Repository::load(root).branch
    }

    fn file(root: &Path) -> String {
        fs::read_to_string(root.join("file")).unwrap()
    }

    #[test]
    fn ages_have_words_that_fit() {
        let day = 86400;
        let long = |seconds: i64| age(100_000_000, 100_000_000 - seconds, true);
        let short = |seconds: i64| age(100_000_000, 100_000_000 - seconds, false);
        assert_eq!((long(29), short(-29)), ("now".into(), "now".into()));
        assert_eq!(long(30), "30 seconds ago");
        assert_eq!(
            (long(60), short(60)),
            ("1 minute ago".into(), "1 min".into())
        );
        assert_eq!(
            (long(7200), short(7200)),
            ("2 hours ago".into(), "2 hrs".into())
        );
        assert_eq!(
            (long(day), short(3 * day)),
            ("1 day ago".into(), "3 days".into())
        );
        assert_eq!(
            (long(8 * day), short(15 * day)),
            ("1 week ago".into(), "2 wks".into())
        );
        assert_eq!(
            (long(61 * day), short(31 * day)),
            ("2 months ago".into(), "1 mo".into())
        );
        assert_eq!(
            (long(400 * day), short(800 * day)),
            ("1 year ago".into(), "2 yrs".into())
        );
        assert_eq!(long(-120), "in 2 mins");
    }

    #[test]
    fn a_line_says_how_far_two_branches_are_apart() {
        assert_eq!(apart("[ahead 2, behind 13]"), Some([13, 2]));
        assert_eq!(apart("[ahead 2]"), Some([0, 2]));
        assert_eq!(apart("[behind 1]"), Some([1, 0]));
        assert_eq!(apart(""), Some([0, 0]));
        assert_eq!(apart("[gone]"), None);
    }

    #[test]
    fn stashes_say_where_they_come_from() {
        let parse = |about: &str| parse_stash(&format!("a\nb c d\n12\n{about}")).unwrap();
        let stash = parse("WIP on main: 1234567 One: two");
        assert_eq!(
            (&*stash.branch, &*stash.text),
            ("main", "WIP (1234567 One: two)")
        );
        assert_eq!((stash.parents.len(), stash.time), (3, 12));
        let stash = parse("On fix/a: My text");
        assert_eq!((&*stash.branch, &*stash.text), ("fix/a", "My text"));
        let stash = parse("Kept by hand");
        assert_eq!((&*stash.branch, &*stash.text), ("", "Kept by hand"));
        assert_eq!(parse_stash("a\nb"), None);
    }

    #[test]
    fn branches_and_tags_come_with_their_last_commits() {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::workspace::canonicalize(dir.path()).unwrap();
        let (root, ..) = fixture::seed(&base);
        let git = Tool::new(&root).unwrap();
        git.create_branch("topic", "HEAD").unwrap();
        write(&root, "two");
        run(&root, &["branch", "--set-upstream-to", "origin/main"]);
        git.create_tag("v1", "With a message").unwrap();
        git.create_tag("light", "").unwrap();
        let head = run(&root, &["rev-parse", "HEAD"]);

        let refs = git.refs(true).unwrap();
        assert_eq!(
            names(&refs),
            ["main", "topic", "origin/main", "light", "v1"]
        );
        let topic = &refs[1];
        assert_eq!((&*topic.commit, &*topic.subject), (&*head, "two"));
        assert_eq!((&*topic.author, topic.apart), ("Synthetic", Some([0, 1])));
        assert_eq!(topic.upstream, "refs/remotes/origin/main");
        assert_eq!(refs[2].remote(), Some(("origin", "main")));
        // A tag with a message has an own object, but means the commit.
        assert_eq!((&*refs[4].commit, refs[4].kind), (&*head, Kind::Tag));
        assert_eq!((refs[4].subject.as_str(), refs[4].time > 0), ("two", true));

        git.delete_tag("v1").unwrap();
        assert!(!names(&git.refs(true).unwrap()).contains(&"v1"));
    }

    #[test]
    fn branches_are_created_renamed_and_deleted() {
        let (_dir, root, git) = tool::tests::repo();
        write(&root, "one");
        git.create_branch("topic", "main").unwrap();
        assert_eq!(branch(&root), "topic");
        assert_eq!(git.upstream("topic"), None);
        write(&root, "two");
        let error = git.rename_branch("main").unwrap_err();
        assert_eq!(error.reason, Reason::NameTaken);
        assert_eq!(
            git.rename_branch("a..b").unwrap_err().reason,
            Reason::BadName
        );
        git.rename_branch("other").unwrap();
        git.checkout("main", &[]).unwrap();
        assert_eq!((branch(&root), file(&root)), ("main".into(), "one".into()));
        let error = git.delete_branch("other", false).unwrap_err();
        assert_eq!(error.reason, Reason::NotMerged);
        git.delete_branch("other", true).unwrap();
        assert_eq!(names(&git.refs(false).unwrap()), ["main"]);
        // These names would be options.
        assert!(git.checkout("-f", &[]).is_err());
        assert!(git.create_branch("--orphan", "HEAD").is_err());
        assert!(git.merge("--abort", false).is_err());

        let head = run(&root, &["rev-parse", "HEAD"]);
        git.checkout(&head, &["--detach"]).unwrap();
        assert_eq!(Repository::load(&root).own_branch(), None);
        let aside = root.with_file_name("aside");
        run(
            &root,
            &["worktree", "add", "-q", aside.to_str().unwrap(), "main"],
        );
        let error = git.checkout("main", &[]).unwrap_err();
        assert_eq!(error.reason, Reason::InWorktree);
    }

    /// `main` and `topic` have changed the same line.
    fn apart_by_a_line() -> (tempfile::TempDir, PathBuf, Tool) {
        let (dir, root, git) = tool::tests::repo();
        write(&root, "one");
        git.create_branch("topic", "HEAD").unwrap();
        write(&root, "two");
        git.checkout("main", &[]).unwrap();
        write(&root, "three");
        (dir, root, git)
    }

    #[test]
    fn a_merge_a_rebase_and_a_cherry_pick_stop_at_conflicts() {
        let (_dir, root, git) = apart_by_a_line();
        let progress = || Repository::load(&root).progress;
        assert_eq!(
            git.merge("topic", false).unwrap_err().reason,
            Reason::Conflict
        );
        assert!(progress().merging);
        git.abort("merge").unwrap();
        assert_eq!((progress().merging, file(&root)), (false, "three".into()));

        assert_eq!(git.rebase("topic").unwrap_err().reason, Reason::Conflict);
        assert_eq!(progress().rebasing.as_deref(), Some("three"));
        git.abort("rebase").unwrap();
        assert_eq!(progress().rebasing, None);

        let error = git.cherry_pick("topic").unwrap_err();
        assert_eq!(error.reason, Reason::PickConflict);
        assert!(progress().picking);
        git.abort("cherry-pick").unwrap();
        assert!(!progress().picking);
        // The same change is there already.
        let error = git.cherry_pick("HEAD").unwrap_err();
        assert_eq!(error.reason, Reason::PickEmpty);
        assert!(!progress().picking);
        let error = git.cherry_pick("0123456").unwrap_err();
        assert_eq!(error.reason, Reason::Other);
    }

    #[test]
    fn a_stash_keeps_what_was_staged_and_new_files() {
        let (_dir, root, git) = tool::tests::repo();
        let error = git.stash("", false, false).unwrap_err();
        assert!(
            error
                .stderr
                .contains("You do not have the initial commit yet")
        );
        write(&root, "one");
        fs::write(root.join("file"), "two").unwrap();
        fs::write(root.join("new.txt"), "new").unwrap();
        git.stash("My text", true, false).unwrap();
        assert_eq!(file(&root), "one");
        assert!(!root.join("new.txt").exists());
        fs::write(root.join("file"), "three").unwrap();
        run(&root, &["add", "file"]);
        git.stash("", false, true).unwrap();

        let stashes = git.stashes().unwrap();
        let texts: Vec<_> = stashes.iter().map(|stash| stash.text.as_str()).collect();
        assert_eq!(texts.len(), 2);
        assert!(texts[0].starts_with("WIP (") && texts[0].ends_with(" one)"));
        assert_eq!((texts[1], &*stashes[1].branch), ("My text", "main"));
        let files = git.stash_files(&stashes[1]).unwrap();
        let shown = |file: &Revision| {
            let (before, after) = file.compare_as(Encoding::Utf8).unwrap();
            (file.description(), before, after)
        };
        let shown: Vec<_> = files.iter().map(shown).collect();
        let row = |name: &str, a: &str, b: &str| (name.into(), a.into(), b.into());
        assert_eq!(
            shown,
            [row("file", "one", "two"), row("new.txt", "", "new")]
        );

        // The older one is still the older one after the other is gone.
        git.drop_stash(&stashes[0]).unwrap();
        assert!(git.drop_stash(&stashes[0]).is_err());
        write(&root, "four");
        let error = git.unstash(&stashes[1], true).unwrap_err();
        assert_eq!(error.reason, Reason::StashConflict);
        run(&root, &["reset", "--hard"]);
        fs::remove_file(root.join("new.txt")).unwrap();
        run(&root, &["reset", "--hard", "HEAD~"]);
        git.unstash(&stashes[1], false).unwrap();
        assert_eq!(
            (file(&root), git.stashes().unwrap().len()),
            ("two".into(), 1)
        );
        git.drop_stashes().unwrap();
        assert!(git.stashes().unwrap().is_empty());
    }
}
