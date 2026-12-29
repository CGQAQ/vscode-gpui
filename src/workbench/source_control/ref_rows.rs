//! Branches, tags, stashes and remotes as rows of a list to choose from.
use super::*;
use crate::workbench::locale::{phrase, say};
use host::PickItem;
use repository::{
    refs::{Kind, Ref, Stash},
    remotes::Remote,
};

const CLOUD: char = '\u{ebaa}';
const TAG: char = '\u{ea66}';

/// How the rows look, which settings decide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Look {
    /// Who made the last commit, when, and what it says.
    pub details: bool,
    /// How much of the ID of a commit is shown.
    pub length: usize,
    pub now: i64,
}

fn glyph(kind: Kind) -> &'static [u8] {
    match kind {
        Kind::Branch => icons::GIT_BRANCH,
        Kind::Remote => icons::drawn(CLOUD),
        Kind::Tag => icons::drawn(TAG),
    }
}

pub(super) fn joined(parts: &[String]) -> String {
    let parts: Vec<_> = parts.iter().filter(|part| !part.is_empty()).collect();
    let parts: Vec<_> = parts.iter().map(|part| part.as_str()).collect();
    parts.join(" • ")
}

impl Look {
    pub fn short<'a>(&self, commit: &'a str) -> &'a str {
        commit.get(..self.length).unwrap_or(commit)
    }

    fn about(&self, item: &Ref) -> String {
        let short = self.short(&item.commit);
        let counts = item.apart.filter(|_| item.kind == Kind::Branch);
        let counts = counts.map(|[behind, ahead]| format!("{behind}↓ {ahead}↑"));
        let rest = if self.details && item.time > 0 {
            ages::of_git(self.now, item.time, true)
        } else {
            match item.kind {
                Kind::Branch => short.to_owned(),
                Kind::Remote => phrase(&format!("Remote branch at {short}")).into_owned(),
                Kind::Tag => phrase(&format!("Tag at {short}")).into_owned(),
            }
        };
        joined(&[counts.unwrap_or_default(), rest])
    }

    pub fn row(&self, handle: usize, item: &Ref) -> PickItem {
        let known = !item.author.is_empty() && !item.subject.is_empty();
        let detail = (self.details && known).then(|| {
            let short = self.short(&item.commit).to_owned();
            joined(&[item.author.clone(), short, item.subject.clone()])
        });
        PickItem {
            handle,
            glyph: Some(glyph(item.kind)),
            label: item.name.clone(),
            description: Some(self.about(item)),
            detail,
            ..Default::default()
        }
    }

    /// Rows with a name above each kind. The kinds come in the given order.
    pub fn rows(&self, refs: &[Ref], kinds: &[Kind], fits: impl Fn(&Ref) -> bool) -> Vec<PickItem> {
        let mut rows = vec![];
        for kind in kinds {
            let group = match kind {
                Kind::Branch => "branches",
                Kind::Remote => "remote branches",
                Kind::Tag => "tags",
            };
            let of_kind = refs
                .iter()
                .enumerate()
                .filter(|(_, item)| item.kind == *kind);
            rows.extend(
                of_kind
                    .filter(|(_, item)| fits(item))
                    .map(|(ix, item)| PickItem {
                        group: Some(group.into()),
                        ..self.row(ix, item)
                    }),
            );
        }
        rows
    }

    pub fn stash(&self, handle: usize, stash: &Stash) -> PickItem {
        let time = ages::of_git(self.now, stash.time, false);
        PickItem {
            handle,
            label: format!("#{handle}: {}", stash.text),
            description: Some(joined(&[time, stash.branch.clone()])),
            ..Default::default()
        }
    }
}

/// Something to do that stands beside the rows whatever somebody types.
pub(super) fn command(handle: usize, label: &str, glyph: char) -> PickItem {
    PickItem {
        handle,
        label: say(label).into(),
        glyph: Some(icons::drawn(glyph)),
        always_show: true,
        ..Default::default()
    }
}

pub(super) fn remotes(all: &[Remote]) -> Vec<PickItem> {
    let row = |(handle, remote): (usize, &Remote)| PickItem {
        handle,
        label: remote.name.clone(),
        glyph: Some(icons::drawn(CLOUD)),
        description: Some(remote.url.clone()),
        ..Default::default()
    };
    all.iter().enumerate().map(row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(kind: Kind, name: &str) -> Ref {
        Ref {
            kind,
            name: name.into(),
            commit: "0123456789abcdef".into(),
            author: "Lee".into(),
            subject: "Do it".into(),
            time: 1_000_000,
            upstream: String::new(),
            apart: None,
        }
    }

    #[test]
    fn rows_say_where_a_branch_is_and_who_was_there() {
        let mut look = Look {
            details: true,
            length: 7,
            now: 1_000_000 + 7200,
        };
        let mut branch = some(Kind::Branch, "main");
        let row = look.row(3, &branch);
        assert_eq!((row.handle, row.label.as_str()), (3, "main"));
        assert_eq!(row.description.as_deref(), Some("2 hours ago"));
        assert_eq!(row.detail.as_deref(), Some("Lee • 0123456 • Do it"));
        branch.apart = Some([1, 2]);
        assert_eq!(look.about(&branch), "1↓ 2↑ • 2 hours ago");
        look.details = false;
        assert_eq!(look.about(&branch), "1↓ 2↑ • 0123456");
        assert_eq!(look.row(0, &branch).detail, None);
        look.length = 64;
        assert_eq!(
            look.about(&some(Kind::Tag, "v1")),
            "Tag at 0123456789abcdef"
        );
    }

    #[test]
    fn groups_come_in_their_order_and_keep_their_places() {
        let refs = [
            some(Kind::Tag, "v1"),
            some(Kind::Branch, "main"),
            some(Kind::Remote, "origin/main"),
            some(Kind::Branch, "topic"),
        ];
        let look = Look {
            details: false,
            length: 7,
            now: 0,
        };
        let kinds = [Kind::Branch, Kind::Tag];
        let rows = look.rows(&refs, &kinds, |item| item.name != "topic");
        let found: Vec<_> = (rows.iter())
            .map(|row| (row.handle, row.group.as_deref().unwrap()))
            .collect();
        assert_eq!(found, [(1, "branches"), (0, "tags")]);
    }
}
