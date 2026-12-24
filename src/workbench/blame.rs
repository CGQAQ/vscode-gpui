//! Git blame follows the primary caret. A lookup is valid only for one
//! editor revision, line and set of preferences. No editor text goes to Git.
use super::*;
use gpui::EntityId;
use jiff::{Timestamp, tz::TimeZone};
use source_control::{
    Blame, Repository,
    cards::{Facts, Subject},
};

const STATUS: &str = "git.blame.statusBarItem.enabled";
const INLINE: &str = "git.blame.editorDecoration.enabled";

#[derive(Clone, PartialEq, Eq)]
struct Target {
    editor: EntityId,
    root: PathBuf,
    path: PathBuf,
    version: u64,
    line: usize,
    ignore: bool,
    status: Option<String>,
    inline: Option<String>,
    hover: bool,
    hash_length: usize,
}

#[derive(Default)]
pub(super) struct LineBlame {
    target: Option<Target>,
    task: Option<Task<()>>,
    result: Option<Blame>,
    pub status: Option<String>,
    pub inline: Option<String>,
    pub tooltip: String,
    pub generation: u64,
    #[cfg(feature = "smoke")]
    pub bounds: Option<gpui::Bounds<gpui::Pixels>>,
}

fn stamps(dir: &Path) -> [Option<document::Stamp>; 3] {
    ["HEAD", "index", "logs/HEAD"].map(|file| document::Stamp::read(&dir.join(file)))
}

pub(crate) fn age(now: i64, timestamp: i64) -> String {
    let seconds = now.saturating_sub(timestamp);
    let (count, unit) = match seconds.unsigned_abs() {
        0..30 => return "now".into(),
        n @ 30..60 => (n, "sec"),
        n @ 60..3600 => (n / 60, "min"),
        n @ 3600..86400 => (n / 3600, "hr"),
        n @ 86400..604800 => (n / 86400, "day"),
        n @ 604800..2592000 => (n / 604800, "wk"),
        n @ 2592000..31536000 => (n / 2592000, "mo"),
        n => (n / 31536000, "yr"),
    };
    let plural = if unit == "day" && count > 1 { "s" } else { "" };
    if seconds < 0 {
        format!("in {count} {unit}{plural}")
    } else {
        format!("{count} {unit}{plural} ago")
    }
}

pub(super) fn local_date(timestamp: i64) -> String {
    Timestamp::from_second(timestamp)
        .map(|t| {
            t.to_zoned(TimeZone::system())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

fn label(template: &str, result: &Blame, hash_length: usize, now: i64) -> String {
    let Blame::Commit {
        hash,
        subject,
        author,
        email,
        timestamp,
        ..
    } = result
    else {
        return if matches!(result, Blame::Uncommitted { staged: true }) {
            "Not Committed Yet (Staged)"
        } else {
            "Not Committed Yet"
        }
        .into();
    };
    let since = age(now, *timestamp);
    let date = std::cell::LazyCell::new(|| local_date(*timestamp));
    // Substitute once so a literal template token in a subject stays literal.
    let mut rest = template;
    let mut out = String::new();
    while let Some((prefix, token)) = rest.split_once("${") {
        let Some((key, tail)) = token.split_once('}') else {
            break;
        };
        out.push_str(prefix);
        out.push_str(match key {
            "hash" => hash,
            "hashShort" => &hash[..hash_length.min(hash.len())],
            "subject" => subject,
            "authorName" => author,
            "authorEmail" => email,
            "authorDate" => &date,
            "authorDateAgo" => &since,
            _ => &rest[prefix.len()..rest.len() - tail.len()],
        });
        rest = tail;
        if out.len() > 2048 {
            break;
        }
    }
    out.push_str(rest);
    out.chars()
        .filter(|ch| !ch.is_control())
        .take(256)
        .collect()
}

impl LineBlame {
    pub fn committed(&self) -> bool {
        matches!(self.result, Some(Blame::Commit { .. }))
    }

    pub fn decoration(&self, editor: EntityId) -> Option<(usize, String, Option<String>)> {
        let target = self.target.as_ref()?;
        if target.editor != editor {
            return None;
        }
        Some((
            target.line,
            self.inline.clone()?,
            target.hover.then(|| self.tooltip.clone()),
        ))
    }

    fn render(&mut self, now: i64) {
        let (Some(target), Some(result)) = (&self.target, &self.result) else {
            self.inline = None;
            self.status = None;
            self.tooltip.clear();
            return;
        };
        let format = |template: &String| label(template, result, target.hash_length, now);
        self.status = target
            .status
            .as_ref()
            .map(format)
            .filter(|text| !text.is_empty());
        self.inline = target
            .inline
            .as_ref()
            .map(format)
            .filter(|text| !text.is_empty());
        self.tooltip = match result {
            Blame::Commit {
                author,
                email,
                short_hash,
                subject,
                timestamp,
                path,
                original_line,
                ..
            } => {
                let date = local_date(*timestamp);
                format!(
                    "{author} <{email}> · {date}\n{short_hash}  {subject}\nOpen Commit · {}:{original_line}",
                    name(path)
                )
            }
            _ => "Git Blame Information".into(),
        };
    }
}

impl Workbench {
    fn blame_target(&self) -> Option<Target> {
        if !self.trust.trusted {
            return None;
        }
        let Tab::Doc(doc) = self.tabs.get(self.active)? else {
            return None;
        };
        let path = doc.path.as_ref()?;
        let root = self.repository_of(path)?;
        if !self.git_enabled(root) {
            return None;
        }
        let setting = |key| self.settings.at(Some(path), key, doc.language());
        let status = setting(STATUS) != false;
        let inline = setting(INLINE) == true;
        if !status && !inline {
            return None;
        }
        let template = |key, default: &str| {
            setting(key)
                .as_str()
                .unwrap_or(default)
                .chars()
                .take(512)
                .collect()
        };
        Some(Target {
            editor: doc.editor.entity_id(),
            root: root.to_owned(),
            path: path.clone(),
            version: doc.version,
            line: doc.selection.1.line,
            ignore: setting("git.blame.ignoreWhitespace") == true,
            status: status.then(|| {
                template(
                    "git.blame.statusBarItem.template",
                    "${authorName} (${authorDateAgo})",
                )
            }),
            inline: inline.then(|| {
                template(
                    "git.blame.editorDecoration.template",
                    "${subject}, ${authorName} (${authorDateAgo})",
                )
            }),
            hover: setting("git.blame.editorDecoration.disableHover") != true,
            hash_length: setting("git.commitShortHashLength")
                .as_u64()
                .unwrap_or(7)
                .clamp(4, 64) as usize,
        })
    }

    fn refresh_blame_hint(&self, id: EntityId, cx: &mut Context<Self>) {
        if let Some(doc) = self
            .tabs
            .iter()
            .filter_map(Tab::doc)
            .find(|d| d.editor.entity_id() == id)
        {
            doc.editor.update(cx, |state, cx| state.refresh(cx));
        }
    }

    pub(super) fn sync_blame(&mut self, force: bool, cx: &mut Context<Self>) {
        let target = self.blame_target();
        if self.blame.target != target {
            let old = self.blame.target.take();
            self.blame.task = None;
            self.blame.result = None;
            self.blame.generation += 1;
            let clear = self.blame.inline.is_some();
            self.blame.render(0);
            if clear && let Some(old) = old {
                self.refresh_blame_hint(old.editor, cx);
            }
            self.blame.target = target;
        } else if !force {
            return;
        }
        let Some(target) = self.blame.target.clone() else {
            return;
        };
        let doc = self.tabs[self.active].doc().unwrap();
        let text = doc.text.clone();
        let fallback = doc.saved.format().fallback();
        self.blame.task = Some(cx.spawn(async move |owner, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(240))
                .await;
            if !owner
                .update(cx, |app, cx| {
                    app.blame_target().as_ref() == Some(&target) && app.require_trust(cx)
                })
                .unwrap_or(false)
            {
                return;
            }
            let query = target.clone();
            let (result, watch) = cx
                .background_spawn(async move {
                    let watch =
                        Repository::blame_directory(&query.root).map(|dir| (stamps(&dir), dir));
                    let result = Repository::blame_as(
                        &query.root,
                        &query.path,
                        &text,
                        query.line + 1,
                        query.ignore,
                        fallback,
                    )
                    .ok()
                    .flatten();
                    (result, watch)
                })
                .await;
            let valid = owner
                .update(cx, |app, cx| {
                    if app.blame_target().as_ref() != Some(&target)
                        || app.blame.target.as_ref() != Some(&target)
                    {
                        return false;
                    }
                    let state = &mut app.blame;
                    let old = state.inline.clone();
                    if state.result != result {
                        state.generation += 1;
                    }
                    state.result = result;
                    state.render(Timestamp::now().as_second());
                    if old != state.inline {
                        app.refresh_blame_hint(target.editor, cx);
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            // Follow external staging and commits without re-running Git on
            // an idle editor. The task is dropped when this target changes.
            let Some((before, dir)) = watch.filter(|_| valid) else {
                return;
            };
            loop {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let probe = dir.clone();
                let changed = cx
                    .background_spawn(async move { stamps(&probe) != before })
                    .await;
                let keep = owner.update(cx, |app, cx| {
                    if app.blame_target().as_ref() != Some(&target) {
                        return false;
                    }
                    if changed {
                        app.sync_blame(true, cx);
                        return false;
                    }
                    let state = &mut app.blame;
                    if state.committed() {
                        let old = (state.inline.clone(), state.status.clone());
                        state.render(Timestamp::now().as_second());
                        let inline_changed = state.inline != old.0;
                        if inline_changed || state.status != old.1 {
                            cx.notify();
                        }
                        if inline_changed {
                            app.refresh_blame_hint(target.editor, cx);
                        }
                    }
                    true
                });
                if !matches!(keep, Ok(true)) {
                    return;
                }
            }
        }));
    }

    /// The commit of the line that a card is about.
    pub(super) fn blame_subject(&self) -> Option<Subject> {
        let target = self.blame.target.as_ref()?;
        let Some(Blame::Commit {
            author,
            email,
            subject,
            hash,
            timestamp,
            ..
        }) = &self.blame.result
        else {
            return None;
        };
        let root = self.repository_of(&target.root.join(&target.path));
        Some(Subject {
            root: root.unwrap_or(&target.root).to_owned(),
            id: hash.clone(),
            facts: Facts {
                author: author.clone(),
                email: email.clone(),
                time: *timestamp,
                message: subject.clone(),
                counts: None,
            },
            names: vec![],
        })
    }

    pub(super) fn blame_command(&mut self, command: &str, w: &mut Window, cx: &mut Context<Self>) {
        let key = match command {
            "git.blame.toggleEditorDecoration" => INLINE,
            "git.blame.toggleStatusBarItem" => STATUS,
            "git.viewCommit" => {
                let (
                    Some(target),
                    Some(Blame::Commit {
                        hash,
                        path,
                        original_line,
                        ..
                    }),
                ) = (self.blame.target.clone(), self.blame.result.clone())
                else {
                    return self.message("info", "No committed change for the current line.", cx);
                };
                if self.blame_target().as_ref() != Some(&target) {
                    return;
                }
                let line = original_line.checked_sub(1);
                return self.view_commit(target.root, hash, Some((path, line)), w, cx);
            }
            _ => return,
        };
        let enabled = self
            .settings
            .get(key, "")
            .as_bool()
            .unwrap_or(key == STATUS);
        self.set_preference(
            self.settings.workspace.get(key).is_some(),
            key,
            json!(!enabled),
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_are_literal_bounded_and_do_not_expand_inserted_text() {
        let result = Blame::Commit {
            hash: "a".repeat(40),
            short_hash: "a".repeat(7),
            author: "Lee".into(),
            email: "lee@example.org".into(),
            subject: "Add ${hash}".into(),
            path: "notes.txt".into(),
            timestamp: 3600,
            original_line: 4,
        };
        assert_eq!(
            label(
                "${authorName} <${authorEmail}> ${hashShort} – ${subject} (${authorDateAgo}) ${unknown}\n",
                &result,
                9,
                7200
            ),
            "Lee <lee@example.org> aaaaaaaaa – Add ${hash} (1 hr ago) ${unknown}"
        );
        assert_eq!(
            label(&"😀".repeat(500), &result, 7, 7200).chars().count(),
            256
        );
        assert_eq!(age(30, 60), "in 30 sec");
        assert_eq!(age(172800, 0), "2 days ago");
    }

    #[test]
    fn staged_and_working_changes_have_distinct_labels() {
        for staged in [true, false] {
            let result = Blame::Uncommitted { staged };
            assert_eq!(
                label("${hash}", &result, 7, 0),
                if staged {
                    "Not Committed Yet (Staged)"
                } else {
                    "Not Committed Yet"
                }
            );
        }
    }
}
