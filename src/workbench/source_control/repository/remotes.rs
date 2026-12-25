//! What goes from and to other repositories.
use super::{tool::*, *};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Remote {
    pub name: String,
    /// Where it is, only to be shown, so without its password.
    pub url: String,
    pub push_url: String,
}

/// The branch of a remote that the current one follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Upstream {
    pub remote: String,
    pub branch: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) struct Pull {
    pub rebase: bool,
    pub tags: bool,
    pub auto_stash: bool,
    pub from: Option<Upstream>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Force {
    /// Only if the remote is as it was at the last fetch, and with
    /// `includes` only if somebody has seen what is there.
    Lease {
        includes: bool,
    },
    Always,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) struct Push {
    pub force: Option<Force>,
    /// The branch follows the one of the remote from now on.
    pub follow: bool,
    /// Tags with a message that the pushed commits have, or all tags.
    pub follow_tags: bool,
    pub tags: bool,
    pub remote: Option<String>,
    pub target: Option<String>,
}

/// Lists are on screen for others to see.
pub(in crate::workbench) fn without_password(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(mut parsed) if parsed.password().is_some() => {
            let _ = parsed.set_password(None);
            parsed.into()
        }
        _ => url.to_owned(),
    }
}

fn parse_remotes(text: &str) -> Vec<Remote> {
    let mut all: Vec<Remote> = vec![];
    for line in text.lines() {
        let (name, rest) = line.split_once('\t').unwrap_or((line, ""));
        // Git can name what it leaves out of a clone after the direction.
        let (url, direction) = rest.split_once(" (").unwrap_or((rest, ""));
        let url = without_password(url);
        match all.iter_mut().find(|remote| remote.name == name) {
            Some(known) if direction.starts_with("push") => known.push_url = url,
            None if !name.is_empty() => all.push(Remote {
                name: name.into(),
                push_url: url.clone(),
                url,
            }),
            _ => {}
        }
    }
    all
}

/// The remotes for what is only shown. If Git cannot tell, there are none.
pub(super) fn shown(repo: &Path) -> Vec<Remote> {
    let text = output(git(repo).args(["remote", "-v"]), 1024 * 1024);
    text.map_or_else(
        |_| vec![],
        |text| parse_remotes(&String::from_utf8_lossy(&text)),
    )
}

/// The tags here that are other commits than those of the remote.
pub(in crate::workbench) fn clashing_tags(stderr: &str) -> Vec<String> {
    let name = |line: &str| {
        let rest = line.trim_start().strip_prefix("! [rejected]")?;
        let named = rest
            .trim_end()
            .strip_suffix("(would clobber existing tag)")?;
        named.split_whitespace().next().map(str::to_owned)
    };
    stderr.lines().filter_map(name).collect()
}

fn pushed(error: Failure) -> Failure {
    let has = |text: &str| error.stderr.contains(text);
    let reason = if has("error: failed to push some refs to") {
        if has("(stale info)") || has("(remote ref updated since checkout)") {
            Reason::LeaseRejected
        } else {
            Reason::PushRejected
        }
    } else if has("has no upstream branch") {
        Reason::NoUpstream
    } else {
        return error;
    };
    error.because(reason)
}

fn pulled(error: Failure) -> Failure {
    let has = |text: &str| error.stderr.contains(text);
    let dirty = [
        "ull is not possible because you have unmerged files",
        "ulling is not possible because you have unmerged files",
        "annot pull with rebase: You have unstaged changes",
        "Your local changes to the following files would be overwritten",
        "commit your changes before you can merge",
    ];
    let conflict = (error.stdout.lines()).any(|line| line.starts_with("CONFLICT ("));
    let reason = if conflict {
        Reason::Conflict
    } else if has("Please tell me who you are.") {
        Reason::NoName
    } else if dirty.iter().any(|text| has(text)) {
        Reason::DirtyWorktree
    } else if has("(would clobber existing tag)") {
        Reason::TagClash
    } else {
        return error;
    };
    error.because(reason)
}

impl Tool {
    pub fn remotes(&self) -> Done<Vec<Remote>> {
        Ok(parse_remotes(&self.run(&["remote", "-v"])?))
    }

    pub fn add_remote(&self, name: &str, url: &str) -> Done {
        self.run(&["remote", "add", "--", name, url]).map(|_| ())
    }

    pub fn remove_remote(&self, name: &str) -> Done {
        // Older versions of Git take "--" for the name here.
        self.run(&["remote", "remove", name]).map(|_| ())
    }

    pub fn upstream(&self, branch: &str) -> Option<Upstream> {
        let read = |key: &str| {
            let value = self.run(&["config", "--get", &format!("branch.{branch}.{key}")]);
            value.ok().map(|value| value.trim_end().to_owned())
        };
        let target = read("merge")?;
        Some(Upstream {
            // A branch can also follow another one that is here.
            remote: read("remote").filter(|remote| remote != ".")?,
            branch: target.strip_prefix("refs/heads/")?.to_owned(),
        })
    }

    /// From one remote, or else from where the current branch follows.
    pub fn fetch(&self, from: Option<&str>, branch: Option<&str>, prune: bool) -> Done {
        let mut args = vec!["fetch"];
        args.extend(from);
        args.extend(branch);
        if prune {
            args.push("--prune");
        }
        self.run(&args).map(|_| ())
    }

    pub fn fetch_all(&self, prune: bool) -> Done {
        let args = ["fetch", "--all", "--prune"];
        self.run(&args[..if prune { 3 } else { 2 }]).map(|_| ())
    }

    /// Take the tags of the remote in place of those that are here.
    pub fn replace_tags(&self, remote: &str, tags: &[String]) -> Done {
        let specs: Vec<_> = (tags.iter())
            .map(|tag| format!("refs/tags/{tag}:refs/tags/{tag}"))
            .collect();
        let mut args = vec!["fetch", "--force", remote];
        args.extend(specs.iter().map(String::as_str));
        self.run(&args).map(|_| ())
    }

    pub fn pull(&self, how: &Pull) -> Done {
        let mut args = vec!["pull"];
        for (wanted, arg) in [
            (how.tags, "--tags"),
            (how.auto_stash, "--autostash"),
            (how.rebase, "-r"),
        ] {
            if wanted {
                args.push(arg);
            }
        }
        if let Some(from) = &how.from {
            args.extend([from.remote.as_str(), &from.branch]);
        }
        self.run(&args).map(|_| ()).map_err(pulled)
    }

    pub fn push(&self, how: &Push) -> Done {
        let mut args = vec!["push"];
        match how.force {
            Some(Force::Lease { includes }) => {
                args.push("--force-with-lease");
                if includes {
                    args.push("--force-if-includes");
                }
            }
            Some(Force::Always) => args.push("--force"),
            None => {}
        }
        for (wanted, arg) in [
            (how.follow, "-u"),
            (how.follow_tags, "--follow-tags"),
            (how.tags, "--tags"),
        ] {
            if wanted {
                args.push(arg);
            }
        }
        args.extend(how.remote.as_deref());
        args.extend(how.target.as_deref());
        self.run(&args).map(|_| ()).map_err(pushed)
    }

    /// Delete a branch or a tag of a remote. A branch can have the same name
    /// as a tag, so Git gets the whole name.
    pub fn delete_remote_ref(&self, remote: &str, full: &str) -> Done {
        let done = self.run(&["push", remote, "--delete", full]);
        done.map(|_| ()).map_err(pushed)
    }

    /// Names and commits of the tags that a remote has.
    pub fn remote_tags(&self, remote: &str) -> Done<Vec<(String, String)>> {
        let text = self.run(&["ls-remote", "--tags", "--refs", remote])?;
        let tag = |line: &str| {
            let (commit, name) = line.split_once('\t')?;
            Some((name.strip_prefix("refs/tags/")?.into(), commit.into()))
        };
        Ok(text.lines().filter_map(tag).collect())
    }

    /// Commits here that the remote does not have.
    pub fn is_ahead(&self, upstream: &Upstream) -> bool {
        let other = format!("{}/{}..HEAD", upstream.remote, upstream.branch);
        let count = self.run(&["rev-list", "--count", &other]);
        count.map_or(true, |count| count.trim() != "0")
    }

    /// Whether the remote has the same changes in other commits.
    pub fn looks_rebased(&self, branch: &str) -> bool {
        let sides = format!("{branch}...{branch}@{{upstream}}");
        let log = self.run(&["log", "--oneline", "--cherry", &sides, "--"]);
        log.is_ok_and(|text| text.starts_with('='))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::*;
    use std::fs;

    fn to(branch: &str) -> Push {
        Push {
            remote: Some("origin".into()),
            target: Some(branch.into()),
            ..Default::default()
        }
    }

    fn base() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::workspace::canonicalize(dir.path()).unwrap();
        let (root, other, origin) = seed(&base);
        for path in [&root, &other] {
            run(path, &["config", "user.name", "Test"]);
            run(path, &["config", "user.email", "test@example.invalid"]);
            run(path, &["config", "pull.rebase", "false"]);
        }
        (dir, root, other, origin)
    }

    #[test]
    fn remotes_are_listed_once_and_without_passwords() {
        let text = "origin\thttps://me:secret@example.invalid/a.git (fetch) [blob:none]\n\
            origin\thttps://example.invalid/a.git (push)\n\
            two\tgit@example.invalid:b (c).git (fetch)\n";
        let all = parse_remotes(text);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].url, "https://me@example.invalid/a.git");
        assert_eq!(all[0].push_url, "https://example.invalid/a.git");
        assert_eq!(
            (&*all[1].name, &*all[1].url),
            ("two", "git@example.invalid:b")
        );
    }

    #[test]
    fn only_tags_that_clash_are_named() {
        let text = "From ../bare\n * [new tag]         v0         -> v0\n \
            ! [rejected]        v1         -> v1  (would clobber existing tag)\n \
            ! [rejected]        main       -> main  (non-fast-forward)\n";
        assert_eq!(clashing_tags(text), ["v1"]);
    }

    #[test]
    fn pushes_and_pulls_a_local_remote() {
        let (_dir, root, other, _) = base();
        let git = Tool::new(&root).unwrap();
        assert_eq!(git.remotes().unwrap()[0].name, "origin");
        let upstream = git.upstream("main").unwrap();
        assert_eq!((&*upstream.remote, &*upstream.branch), ("origin", "main"));
        assert!(!git.is_ahead(&upstream));
        write(&root, "two");
        assert!(git.is_ahead(&upstream));
        git.push(&to("main:main")).unwrap();
        assert!(!git.is_ahead(&upstream));

        run(&other, &["commit", "--allow-empty", "-m", "Three"]);
        let behind = Tool::new(&other).unwrap();
        let error = behind.push(&to("main:main")).unwrap_err();
        assert_eq!(error.reason, Reason::PushRejected);
        let how = Pull {
            from: Some(upstream),
            ..Default::default()
        };
        behind.pull(&how).unwrap();
        behind.push(&to("main:main")).unwrap();
        run(&other, &["switch", "-c", "topic"]);
        let error = behind.push(&Push::default()).unwrap_err();
        assert_eq!(error.reason, Reason::NoUpstream);
        let publish = Push {
            follow: true,
            ..to("topic")
        };
        behind.push(&publish).unwrap();
        assert!(behind.upstream("topic").is_some());
        git.fetch(None, None, false).unwrap();
        behind
            .delete_remote_ref("origin", "refs/heads/topic")
            .unwrap();
        let has_topic = || {
            let refs = git.refs(false).unwrap();
            refs.iter().any(|item| item.name == "origin/topic")
        };
        git.fetch(None, None, false).unwrap();
        assert!(has_topic());
        git.fetch_all(true).unwrap();
        assert!(!has_topic());
    }

    #[test]
    fn a_forced_push_only_replaces_what_somebody_has_seen() {
        let (_dir, root, other, origin) = base();
        write(&other, "theirs");
        run(&other, &["push", "origin", "main"]);
        write(&root, "ours");
        let git = Tool::new(&root).unwrap();
        let force = |force| Push {
            force: Some(force),
            ..to("main:main")
        };
        let lease = Force::Lease { includes: false };
        let error = git.push(&force(lease)).unwrap_err();
        assert_eq!(error.reason, Reason::LeaseRejected);
        // Now Git knows the commit, but nobody has had it in this branch.
        git.fetch(None, None, false).unwrap();
        let careful = Force::Lease { includes: true };
        let error = git.push(&force(careful)).unwrap_err();
        assert_eq!(error.reason, Reason::LeaseRejected);
        git.push(&force(lease)).unwrap();
        assert_eq!(run(&origin, &["show", "main:file"]), "ours");
        run(&other, &["commit", "--amend", "-m", "Again"]);
        Tool::new(&other)
            .unwrap()
            .push(&force(Force::Always))
            .unwrap();
        assert_eq!(run(&origin, &["show", "main:file"]), "theirs");
    }

    #[test]
    fn tags_go_to_the_remote_and_replace_older_ones() {
        let (_dir, root, other, _) = base();
        let (git, second) = (Tool::new(&root).unwrap(), Tool::new(&other).unwrap());
        git.create_tag("v1", "First", None).unwrap();
        write(&root, "two");
        git.create_tag("light", "", None).unwrap();
        let follow = Push {
            follow_tags: true,
            ..to("main:main")
        };
        git.push(&follow).unwrap();
        let names = || {
            let tags = git.remote_tags("origin").unwrap().into_iter();
            tags.map(|(name, _)| name).collect::<Vec<_>>()
        };
        assert_eq!(names(), ["v1"]);
        let all = Push {
            tags: true,
            ..Default::default()
        };
        git.push(&all).unwrap();
        assert_eq!(names(), ["light", "v1"]);

        run(&other, &["tag", "v1"]);
        let how = Pull {
            tags: true,
            from: second.upstream("main"),
            ..Default::default()
        };
        let error = second.pull(&how).unwrap_err();
        assert_eq!(error.reason, Reason::TagClash);
        let tags = clashing_tags(&error.stderr);
        assert_eq!(tags, ["v1"]);
        second.replace_tags("origin", &tags).unwrap();
        second.pull(&how).unwrap();
        assert_eq!(
            run(&other, &["rev-parse", "v1^{}"]),
            run(&root, &["rev-parse", "v1^{}"])
        );
        git.delete_remote_ref("origin", "refs/tags/light").unwrap();
        assert_eq!(names(), ["v1"]);
    }

    #[test]
    fn a_rebased_branch_is_noticed_and_changes_come_back_after_a_pull() {
        let (_dir, root, other, _) = base();
        fs::write(other.join("theirs"), "1").unwrap();
        run(&other, &["add", "."]);
        run(&other, &["commit", "-m", "Theirs"]);
        run(&other, &["push", "origin", "main"]);
        let git = Tool::new(&root).unwrap();
        fs::write(root.join("file"), "draft").unwrap();
        let how = Pull {
            rebase: true,
            auto_stash: true,
            from: git.upstream("main"),
            ..Default::default()
        };
        let error = git.pull(&Pull {
            auto_stash: false,
            ..how.clone()
        });
        assert_eq!(error.unwrap_err().reason, Reason::DirtyWorktree);
        git.pull(&how).unwrap();
        assert!(root.join("theirs").exists());
        assert_eq!(fs::read_to_string(root.join("file")).unwrap(), "draft");
        assert!(!git.looks_rebased("main"));
        run(&root, &["commit", "--amend", "-m", "Theirs, again"]);
        assert!(git.looks_rebased("main"));
    }

    #[test]
    fn remotes_can_be_added_and_removed() {
        let (_dir, root, _, origin) = base();
        let git = Tool::new(&root).unwrap();
        git.add_remote("second", origin.to_str().unwrap()).unwrap();
        git.fetch(Some("second"), None, false).unwrap();
        let refs = git.refs(true).unwrap();
        assert!(refs.iter().any(|item| item.name == "second/main"));
        git.remove_remote("second").unwrap();
        assert_eq!(git.remotes().unwrap().len(), 1);
    }
}
