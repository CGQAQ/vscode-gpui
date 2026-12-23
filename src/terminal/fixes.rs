//! What can be tried after a command that did not do what someone wanted. The
//! rules are those of VS Code, which look for the words of git and PowerShell.
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    Run(String),
    /// Show a page in the browser.
    Open(String),
}

impl Fix {
    pub fn label(&self) -> String {
        match self {
            Self::Run(command) => format!("Run: {}", command.replace('\n', " ")),
            Self::Open(link) => format!("Create PR {link}"),
        }
    }
}

/// When a rule is asked.
#[derive(Clone, Copy, PartialEq)]
enum Ended {
    Well,
    Badly,
}

struct Rule {
    command: &'static str,
    ended: Ended,
    /// How many of the last lines to look at.
    lines: usize,
    words: &'static str,
    /// Gets the command, those lines and what was found in one of them.
    fixes: fn(&str, &[&str], &regex::Captures) -> Vec<Fix>,
}

static RULES: LazyLock<Vec<(Regex, Regex, Rule)>> = LazyLock::new(|| {
    let rules = [
        Rule {
            command: "git",
            ended: Ended::Badly,
            lines: 10,
            words: "most similar commands? (is|are)",
            fixes: similar,
        },
        Rule {
            command: "git",
            ended: Ended::Badly,
            lines: 2,
            words: r"error: did you mean `--(.+)` \(with two dashes\)\?",
            fixes: |command, _, found| {
                let name = &found[1];
                vec![Fix::Run(command.replacen(
                    &format!(" -{name}"),
                    &format!(" --{name}"),
                    1,
                ))]
            },
        },
        Rule {
            command: "git",
            ended: Ended::Well,
            lines: 8,
            words: "and can be fast-forwarded",
            fixes: |_, _, _| vec![Fix::Run("git pull".into())],
        },
        Rule {
            command: r"git\s+push",
            ended: Ended::Badly,
            lines: 8,
            words: r"git push --set-upstream origin (\S+)",
            fixes: |_, _, found| {
                let branch = &found[1];
                vec![Fix::Run(format!("git push --set-upstream origin {branch}"))]
            },
        },
        Rule {
            command: r"git\s+push",
            ended: Ended::Well,
            lines: 16,
            words: r"remote:\s*(https://github\.com/.+/.+/pull/new/.+)",
            fixes: |_, _, found| vec![Fix::Open(found[1].trim_end().into())],
        },
        Rule {
            command: ".",
            ended: Ended::Badly,
            lines: 10,
            words: r"Suggestion \[General\]:",
            fixes: general,
        },
        Rule {
            command: ".",
            ended: Ended::Badly,
            lines: 10,
            words: r"Suggestion \[cmd-not-found\]:",
            fixes: not_found,
        },
    ];
    rules
        .into_iter()
        .filter_map(|rule| {
            let words = Regex::new(rule.words).ok()?;
            Some((Regex::new(rule.command).ok()?, words, rule))
        })
        .collect()
});

/// The lines after the one with these words.
fn after<'a>(lines: &'a [&'a str], words: &str) -> impl Iterator<Item = &'a str> {
    let words = words.to_owned();
    let rest = lines.iter().skip_while(move |line| !line.contains(&words));
    rest.skip(1).map(|line| line.trim())
}

/// git names commands that are written almost like this one.
fn similar(command: &str, lines: &[&str], found: &regex::Captures) -> Vec<Fix> {
    static NAME: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"git\s+\S+").ok());
    let names = after(lines, &found[0]).filter(|name| !name.is_empty());
    let Some(old) = NAME.as_ref().and_then(|name| name.find(command)) else {
        return vec![];
    };
    let (before, rest) = (&command[..old.start()], &command[old.end()..]);
    names
        .map(|name| Fix::Run(format!("{before}git {name}{rest}")))
        .collect()
}

/// PowerShell 7 names some too.
fn general(_: &str, lines: &[&str], found: &regex::Captures) -> Vec<Fix> {
    let line = after(lines, &found[0]).next().unwrap_or_default();
    let names = line.split_once("The most similar commands are: ");
    let names = names.map_or("", |(_, names)| names.trim_end_matches('.'));
    let names = names.split(", ").filter(|name| !name.is_empty());
    names.map(|name| Fix::Run(name.into())).collect()
}

/// PowerShell 7 on Linux tells how to install a program.
fn not_found(_: &str, lines: &[&str], found: &regex::Captures) -> Vec<Fix> {
    let mut fixes = vec![];
    let mut listed = false;
    for line in after(lines, &found[0]).take_while(|line| !line.is_empty()) {
        let other = line
            .strip_prefix("You also have ")
            .and_then(|rest| rest.split_once(" installed, you can run '"))
            .and_then(|(_, rest)| rest.split_once("' instead"));
        if let Some((command, _)) = other {
            fixes.push(Fix::Run(command.into()));
            listed = false;
        } else if line.starts_with("Command '")
            && line.ends_with("not found, but can be installed with:")
        {
            listed = true;
        } else if listed {
            fixes.push(Fix::Run(line.into()));
        }
    }
    fixes
}

/// What may help after a command with this output.
pub fn find(command: &str, code: Option<i32>, output: &str) -> Vec<Fix> {
    let ended = match code {
        Some(0) => Ended::Well,
        _ => Ended::Badly,
    };
    let lines: Vec<_> = output.trim_end().lines().collect();
    let mut fixes = vec![];
    for (typed, words, rule) in &*RULES {
        if rule.ended != ended || !typed.is_match(command) {
            continue;
        }
        let lines = &lines[lines.len().saturating_sub(rule.lines)..];
        if let Some(found) = lines.iter().rev().find_map(|line| words.captures(line)) {
            for fix in (rule.fixes)(command, lines, &found) {
                if !fixes.contains(&fix) {
                    fixes.push(fix);
                }
            }
        }
    }
    fixes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(commands: &[&str]) -> Vec<Fix> {
        commands
            .iter()
            .map(|command| Fix::Run((*command).into()))
            .collect()
    }

    #[test]
    fn git_names_similar_commands() {
        let one = "git: 'sttatus' is not a git command. See 'git --help'.\n\n\
            The most similar command is\n\tstatus\n";
        assert_eq!(
            find("cd a && git sttatus -s", Some(1), one),
            run(&["cd a && git status -s"])
        );
        assert_eq!(find("git sttatus", Some(0), one), []);
        assert_eq!(find("hg sttatus", Some(1), one), []);
        let two = "git: 'pu' is not a git command. See 'git --help'.\n\n\
            The most similar commands are\n\tpull\n\tpush\n";
        assert_eq!(find("git pu", None, two), run(&["git pull", "git push"]));
    }

    #[test]
    fn git_wants_other_dashes_a_pull_or_an_upstream() {
        let dashes = "error: did you mean `--amend` (with two dashes)?\n";
        assert_eq!(
            find("git commit -amend", Some(129), dashes),
            run(&["git commit --amend"])
        );
        let behind = "Switched to branch 'main'\n\
            Your branch is behind 'origin/main' by 2 commits, and can be fast-forwarded.\n  \
            (use \"git pull\" to update your local branch)\n";
        assert_eq!(
            find("git checkout main", Some(0), behind),
            run(&["git pull"])
        );
        let upstream = "fatal: The current branch test has no upstream branch.\n\
            To push the current branch and set the remote as upstream, use\n\n    \
            git push --set-upstream origin test\n\n\
            To have this happen automatically for branches without a tracking\n\
            upstream, see 'push.autoSetupRemote' in 'git help config'.\n\n";
        let expected = run(&["git push --set-upstream origin test"]);
        assert_eq!(find("git  push", Some(128), upstream), expected);
        assert_eq!(find("git status", Some(128), upstream), []);
        assert_eq!(
            expected[0].label(),
            "Run: git push --set-upstream origin test"
        );
    }

    #[test]
    fn a_new_branch_offers_its_page() {
        let output = "Total 0 (delta 0), reused 0 (delta 0), pack-reused 0\nremote:\n\
            remote: Create a pull request for 'my_branch' on GitHub by visiting:\n\
            remote:      https://github.com/a/b/pull/new/my_branch  \nremote:\n\
            To https://github.com/a/b\n * [new branch]              my_branch -> my_branch\n";
        let link = "https://github.com/a/b/pull/new/my_branch";
        let fixes = find("git push", Some(0), output);
        assert_eq!(fixes, [Fix::Open(link.into())]);
        assert_eq!(fixes[0].label(), format!("Create PR {link}"));
        assert_eq!(find("git push", Some(1), output), []);
    }

    #[test]
    fn powershell_suggests_commands() {
        let general = "a : The term 'a' is not recognized\n\nSuggestion [General]:\n  \
            The most similar commands are: python, npm.\n";
        assert_eq!(find("a", Some(1), general), run(&["python", "npm"]));
        let missing = "Suggestion [cmd-not-found]:\n  \
            Command 'python' not found, but can be installed with:\n  sudo apt install python3\n  \
            You also have python3 installed, you can run 'python3' instead.\n\nmore\n";
        assert_eq!(
            find("python", Some(1), missing),
            run(&["sudo apt install python3", "python3"])
        );
        assert_eq!(RULES.len(), 7);
    }
}
