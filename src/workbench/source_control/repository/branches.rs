//! Resolve local heads only. Keep both commit IDs with the review so that a
//! concurrent checkout or a moved target invalidates the proposed switch.
use super::*;

pub(in crate::workbench) struct Branches {
    pub root: PathBuf,
    pub current: String,
    head: String,
    pub items: Vec<(String, String)>,
}

impl Branches {
    pub(in crate::workbench) fn load(workspace: &Path) -> Result<Self> {
        let root = workspace.canonicalize()?;
        let root = root
            .ancestors()
            .find(|dir| dir.join(".git").exists())
            .context("Open a Git repository first.")?
            .to_owned();
        let status = Repository::status(&root, Path::new("."))?;
        let raw = output(
            git(&root).args([
                "for-each-ref",
                "--sort=-committerdate",
                "--format=%(objectname) %(refname:strip=2)",
                "refs/heads/",
            ]),
            LIMIT,
        )?;
        let mut items = vec![];
        for line in std::str::from_utf8(&raw)?.lines() {
            let (oid, name) = line.split_once(' ').context("Invalid local branch")?;
            ensure!(
                matches!(oid.len(), 40 | 64) && oid.bytes().all(|b| b.is_ascii_hexdigit()),
                "Invalid branch object ID"
            );
            items.push((name.to_owned(), oid.to_owned()));
        }
        Ok(Self {
            root,
            current: status.branch,
            head: status.head,
            items,
        })
    }

    fn tip(&self, name: &str) -> Option<&str> {
        self.items
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, id)| id.as_str())
    }

    pub(in crate::workbench) fn switch(&self, name: &str, create: bool) -> Result<()> {
        let valid = output(
            git(&self.root).args(["check-ref-format", "--branch", name]),
            4096,
        )
        .context("Invalid local branch name.")?;
        ensure!(
            valid.strip_suffix(b"\n") == Some(name.as_bytes()) && name != "@",
            "Enter a literal branch name."
        );
        let current = Self::load(&self.root)?;
        ensure!(
            current.root == self.root
                && current.current == self.current
                && current.head == self.head,
            "The current branch changed. Review the branch list again."
        );
        if create {
            ensure!(current.tip(name).is_none(), "This branch already exists.");
        } else {
            ensure!(
                self.tip(name).is_some() && self.tip(name) == current.tip(name),
                "The selected branch changed. Review the branch list again."
            );
        }
        let mut cmd = git_process(&self.root);
        cmd.args([
            "switch",
            "--no-guess",
            "--no-overwrite-ignore",
            "--no-recurse-submodules",
        ]);
        if create {
            cmd.args(["-c", name]);
        } else {
            cmd.args(["--", name]);
        }
        run_mutation(&mut cmd, "switch")
    }
}
