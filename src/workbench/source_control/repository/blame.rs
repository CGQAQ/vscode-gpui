//! Map the editor through the index to an immutable commit. In particular,
//! `git blame --contents -` may invoke a repository-defined clean filter on
//! unsaved text even with --no-textconv. Keep local edits in memory instead.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Blame {
    Uncommitted {
        staged: bool,
    },
    Commit {
        author: String,
        email: String,
        subject: String,
        hash: String,
        short_hash: String,
        /// Author time in Unix seconds.
        timestamp: i64,
        /// Historical path, for Git object lookup only.
        path: PathBuf,
        original_line: usize,
    },
}

impl Repository {
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn blame_fixture_index(root: &Path, add: bool) {
        // This disposable project is initialized by timeline_fixture.
        let mut cmd = git(root);
        if add {
            cmd.arg("add");
        } else {
            cmd.args(["update-index", "--force-remove"]);
        }
        output(cmd.args(["--", "notes.txt"]), 4096).unwrap();
    }

    pub(in crate::workbench) fn blame_directory(root: &Path) -> Option<PathBuf> {
        let repo = Self::worktree(root)?;
        let dir = repo.join(".git");
        let meta = files::symlink_metadata(&dir).ok()?;
        if meta.is_dir() {
            return Some(dir);
        }
        if !meta.is_file() {
            return None;
        }
        // Linked worktrees store HEAD and the index in their own gitdir.
        let raw = output(
            git(repo).args(["rev-parse", "--absolute-git-dir"]),
            64 * 1024,
        )
        .ok()?;
        let dir = ground::named(repo, std::str::from_utf8(raw.strip_suffix(b"\n")?).ok()?);
        (dir.is_absolute() || remote::is(&dir)).then_some(dir)
    }

    #[cfg(test)]
    pub(super) fn blame(
        root: &Path,
        path: &Path,
        text: &str,
        line: usize,
        ignore_whitespace: bool,
    ) -> Result<Option<Blame>> {
        Self::blame_as(root, path, text, line, ignore_whitespace, Encoding::Utf8)
    }

    /// Both editor and porcelain coordinates are one-based. An untracked
    /// path, an empty buffer and the virtual line after EOF have no owner.
    pub(in crate::workbench) fn blame_as(
        root: &Path,
        path: &Path,
        text: &str,
        line: usize,
        ignore_whitespace: bool,
        fallback: Encoding,
    ) -> Result<Option<Blame>> {
        ahead::reading("blame", path, || {
            let Some(repo) = Self::worktree(root) else {
                return Ok(None);
            };
            ensure!(
                text.len() <= LIMIT && !text.contains('\0'),
                "Unsupported editor content"
            );
            if line == 0 || text.lines().nth(line - 1).is_none() {
                return Ok(None);
            }
            ensure!(
                path.starts_with(root)
                    && files::symlink_metadata(path)?.is_file()
                    && files::canonicalize(path)? == path
                    && !files::symlink_metadata(repo.join(".git"))?.is_symlink(),
                "Unsafe Git path"
            );
            let relative = file_path(path.strip_prefix(repo)?.as_os_str().as_encoded_bytes())?;
            let Some(index) = Self::index_entry(repo, relative)? else {
                return Ok(None);
            };
            let indexed = read_blob(repo, Some(&index), fallback)?;
            let Some(mut line) = map_line(&indexed, text, line, ignore_whitespace)? else {
                return Ok(Some(Blame::Uncommitted { staged: false }));
            };

            // Pin HEAD so that a concurrent checkout cannot change the line
            // mapping between tree lookup and the one-line blame request.
            let raw = output(git(repo).args(["rev-parse", "--revs-only", "HEAD"]), 128)?;
            if raw.is_empty() {
                return Ok(Some(Blame::Uncommitted { staged: true })); // Unborn branch.
            }
            let head = timeline::oid(std::str::from_utf8(&raw)?.trim())?;
            let (path, committed) =
                if let Some(entry) = Revision::tree_entry(repo, &head, relative)? {
                    (relative.to_owned(), entry)
                } else if let Some(old) = staged_rename(repo, &head, relative)? {
                    let entry = Revision::tree_entry(repo, &head, &old)?
                        .context("Missing rename source")?;
                    (old, entry)
                } else {
                    return Ok(Some(Blame::Uncommitted { staged: true }));
                };
            if committed.oid != index.oid {
                let base = read_blob(repo, Some(&committed), fallback)?;
                let Some(mapped) = map_line(&base, &indexed, line, ignore_whitespace)? else {
                    return Ok(Some(Blame::Uncommitted { staged: true }));
                };
                line = mapped;
            }

            // Incremental output is porcelain metadata without the source line,
            // which itself could be many MiB. Only follow the requested range.
            let mut cmd = git(repo);
            cmd.args([
                "blame",
                "--incremental",
                "--no-progress",
                "--no-ext-diff",
                "--no-textconv",
                "--ignore-revs-file=",
                "--encoding=UTF-8",
            ]);
            if ignore_whitespace {
                cmd.arg("-w");
            }
            let data = output(
                cmd.arg("-L")
                    .arg(format!("{line},{line}"))
                    .args([&head, "--"])
                    .arg(path),
                256 * 1024,
            )?;
            Ok(Some(parse(repo, line, &data)?))
        })
    }
}

// Use the same bounded line comparison as the diff editor. Its ranges are
// one-based and half-open, so a pure deletion only shifts subsequent rows.
fn map_line(before: &str, after: &str, line: usize, ignore: bool) -> Result<Option<usize>> {
    if before == after {
        return Ok(Some(line));
    }
    let normalize = |text: &str| {
        if !ignore {
            return text.replace("\r\n", "\n");
        }
        let mut normalized = String::with_capacity(text.len());
        for row in text.lines() {
            normalized.extend(row.chars().filter(|c| !c.is_ascii_whitespace()));
            normalized.push('\n');
        }
        normalized
    };
    let (before, after) = (normalize(before), normalize(after));
    if before == after {
        return Ok(Some(line));
    }
    let changes = crate::workbench::diff::line_changes(before, after);
    // Oversized diffs intentionally report no ranges. Never infer equality.
    ensure!(
        !changes.is_empty(),
        "File exceeds the line comparison limit"
    );
    let mut source = line;
    for [_, old_end, start, end] in changes {
        if line < start {
            break;
        }
        if line < end {
            return Ok(None);
        }
        source = old_end + (line - end);
    }
    Ok(Some(source))
}

// Only a path absent from HEAD needs a repository-wide rename lookup.
// Compare the index to the commit, never the working tree.
fn staged_rename(repo: &Path, head: &str, relative: &Path) -> Result<Option<PathBuf>> {
    let data = output(
        git(repo).args([
            "diff-index",
            "--cached",
            "--name-status",
            "-z",
            "--diff-filter=R",
            "--find-renames=50%",
            "-l1000",
            "--ignore-submodules=all",
            "--no-ext-diff",
            "--no-textconv",
            head,
            "--",
        ]),
        LIMIT,
    )?;
    let mut fields = data.split(|&b| b == 0);
    while let Some(code) = fields.next().filter(|c| !c.is_empty()) {
        ensure!(code.starts_with(b"R"), "Unexpected Git rename status");
        let old = told(fields.next().context("Missing rename source")?)?;
        let new = told(fields.next().context("Missing rename destination")?)?;
        if new == relative {
            return Ok(Some(old.to_owned()));
        }
    }
    Ok(None)
}

fn parse(repo: &Path, requested: usize, data: &[u8]) -> Result<Blame> {
    let mut rows = data.split(|&b| b == b'\n');
    let header = std::str::from_utf8(rows.next().context("Missing Git blame header")?)?;
    let mut parts = header.split_whitespace();
    let hash = timeline::oid(parts.next().context("Missing Git commit")?)?;
    let original_line = parts
        .next()
        .context("Missing original line")?
        .parse::<usize>()?;
    ensure!(
        original_line > 0
            && parts
                .next()
                .context("Missing editor line")?
                .parse::<usize>()?
                == requested
            && parts.next() == Some("1")
            && parts.next().is_none(),
        "Unexpected Git blame range"
    );
    let field = |name: &[u8]| {
        rows.clone()
            .find_map(|row| row.strip_prefix(name))
            .context("Incomplete Git blame entry")
    };
    let label = |raw: &[u8]| {
        String::from_utf8_lossy(raw)
            .chars()
            .filter(|c| !c.is_control())
            .take(512)
            .collect()
    };
    let mail = field(b"author-mail ")?;
    let email = mail
        .strip_prefix(b"<")
        .and_then(|s| s.strip_suffix(b">"))
        .unwrap_or(mail);
    Ok(Blame::Commit {
        author: label(field(b"author ")?),
        email: label(email),
        subject: label(field(b"summary ")?),
        short_hash: hash[..7].to_owned(),
        hash,
        timestamp: std::str::from_utf8(field(b"author-time ")?)?.parse()?,
        path: repo.join(filename(field(b"filename ")?)?),
        original_line,
    })
}

// Unlike log -z, blame C-quotes paths with control bytes, quotes, backslashes
// or non-ASCII bytes. Decode octal bytes before interpreting the native path.
fn filename(raw: &[u8]) -> Result<PathBuf> {
    let Some(quoted) = raw.strip_prefix(b"\"") else {
        return Ok(told(raw)?.to_owned());
    };
    let quoted = quoted
        .strip_suffix(b"\"")
        .context("Unterminated Git path")?;
    let mut input = quoted.iter().copied();
    let mut bytes = Vec::with_capacity(quoted.len());
    while let Some(b) = input.next() {
        if b != b'\\' {
            bytes.push(b);
            continue;
        }
        bytes.push(match input.next().context("Incomplete Git path escape")? {
            b'a' => 7,
            b'b' => 8,
            b't' => b'\t',
            b'n' => b'\n',
            b'v' => 11,
            b'f' => 12,
            b'r' => b'\r',
            c @ (b'\\' | b'"') => c,
            c @ b'0'..=b'3' => {
                let mut byte = c - b'0';
                for _ in 0..2 {
                    let next = input
                        .next()
                        .filter(|x| (b'0'..=b'7').contains(x))
                        .context("Invalid octal path escape")?;
                    byte = byte * 8 + (next - b'0');
                }
                byte
            }
            _ => bail!("Unknown Git path escape"),
        });
    }
    ensure!(!bytes.contains(&0), "Invalid Git path");
    Ok(told(&bytes)?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_incremental_metadata_and_decodes_paths() -> Result<()> {
        let root = Path::new("/repo");
        let data = format!(
            "{} 9 3 1\nauthor A\nauthor-mail <a@x>\nauthor-time 42\nsummary Title\nfilename \"a\\303\\251.txt\"\n",
            "f".repeat(64)
        );
        assert!(
            matches!(parse(root, 3, data.as_bytes())?, Blame::Commit { path, hash, .. } if path == root.join("aé.txt") && hash.len() == 64)
        );
        #[cfg(unix)]
        assert_eq!(
            filename(br#""raw\377""#)?.as_os_str().as_encoded_bytes(),
            b"raw\xff"
        );
        assert!(parse(root, 4, data.as_bytes()).is_err());
        assert!(parse(root, 3, b"invalid 9 3 1\n").is_err());
        for path in [
            "../unsafe",
            ".git/index",
            r#""..\057outside""#,
            r#""\000bad""#,
            r#""\77""#,
        ] {
            assert!(filename(path.as_bytes()).is_err());
        }
        Ok(())
    }

    #[test]
    fn refuses_to_guess_when_the_line_diff_is_truncated() {
        let mut text = "a\n".repeat(crate::workbench::diff::LINE_LIMIT + 1);
        let before = text.clone();
        text.insert_str(0, "b\n");
        assert!(map_line(&before, &text, 1, false).is_err());
    }
}
