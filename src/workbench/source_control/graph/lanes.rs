//! Lines between the commits of the graph, as in Visual Studio Code: each row
//! knows the lines that enter it from above and that leave it below.
use crate::workbench::source_control::repository::graph::{Commit, Ref, Refs};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

pub(in crate::workbench) const HEIGHT: f32 = 22.;
pub(in crate::workbench) const WIDTH: f32 = 11.;
const CURVE: f32 = 5.;
/// Rows that stand for what was not pulled or pushed yet.
const INCOMING: &str = "scm-graph-incoming-changes";
const OUTGOING: &str = "scm-graph-outgoing-changes";
const COLORS: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::workbench) enum Color {
    Head,
    Remote,
    Base,
    Other(u8),
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Lane {
    /// The commit that the line goes to.
    pub to: Arc<str>,
    pub color: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Kind {
    Head,
    Commit,
    Incoming,
    Outgoing,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Node {
    pub commit: Commit,
    pub kind: Kind,
    pub above: Vec<Lane>,
    pub below: Vec<Lane>,
    /// Names with the color of their badge.
    pub names: Vec<(Ref, Option<Color>)>,
}

impl Node {
    /// The line that the circle is on.
    pub fn column(&self) -> usize {
        let own = |lane: &Lane| lane.to == self.commit.id;
        self.above.iter().position(own).unwrap_or(self.above.len())
    }

    pub fn color(&self) -> Color {
        let column = self.column();
        let lane = self.below.get(column).or(self.above.get(column));
        lane.map_or(Color::Head, |lane| lane.color)
    }

    pub fn width(&self) -> f32 {
        let lanes = self.above.len().max(self.below.len()).max(1);
        WIDTH * (lanes + 1) as f32
    }

    /// Whether it is a commit, not one of the rows for what differs.
    pub fn real(&self) -> bool {
        matches!(self.kind, Kind::Head | Kind::Commit)
    }
}

/// What the rows depend on besides the commits.
#[derive(Clone, Debug, Default)]
pub(in crate::workbench) struct Look {
    pub refs: Refs,
    /// The names that someone chose, or the current ones.
    pub shown: Vec<Ref>,
    /// Where the current branch and its remote one meet.
    pub common: Option<String>,
    pub incoming: bool,
    pub outgoing: bool,
}

impl Look {
    /// The color of names. Those without one get that of their line.
    fn colors(&self) -> BTreeMap<&str, Option<Color>> {
        let mut colors = BTreeMap::new();
        if self.refs.head.is_some() {
            let own = [
                (&self.refs.head, Color::Head),
                (&self.refs.remote, Color::Remote),
                (&self.refs.base, Color::Base),
            ];
            for (name, color) in own {
                if let Some(name) = name {
                    colors.insert(name.id.as_str(), Some(color));
                }
            }
        }
        for name in &self.shown {
            colors.entry(&name.id).or_insert(None);
        }
        colors
    }

    fn order(&self, name: &Ref, color: Option<Color>) -> u8 {
        let is = |other: &Option<Ref>| other.as_ref().is_some_and(|other| other.id == name.id);
        if is(&self.refs.head) {
            1
        } else if is(&self.refs.remote) {
            2
        } else if is(&self.refs.base) {
            3
        } else if color.is_some() {
            4
        } else {
            99
        }
    }
}

pub(in crate::workbench) fn nodes(commits: &[Commit], look: &Look) -> Vec<Node> {
    let colors = look.colors();
    let known: HashMap<&str, &Commit> = commits.iter().map(|c| (&*c.id, c)).collect();
    let label = |commit: &Commit| {
        let mut names = commit.refs.iter();
        names.find_map(|name| colors.get(name.id.as_str()).copied().flatten())
    };
    let mut last = COLORS - 1;
    let mut all: Vec<Node> = Vec::with_capacity(commits.len());
    for commit in commits {
        let head = look.refs.head.as_ref();
        let kind = if head.is_some_and(|head| head.commit == *commit.id) {
            Kind::Head
        } else {
            Kind::Commit
        };
        let above = all.last().map_or_else(Vec::new, |node| node.below.clone());
        let mut below = vec![];
        let mut first = false;
        // The line goes on to the first parent.
        if let Some(parent) = commit.parents.first() {
            for lane in &above {
                if lane.to != commit.id {
                    below.push(lane.clone());
                } else if !first {
                    first = true;
                    below.push(Lane {
                        to: parent.clone(),
                        color: label(commit).unwrap_or(lane.color),
                    });
                }
            }
        }
        for (ix, parent) in commit.parents.iter().enumerate().skip(usize::from(first)) {
            let color = if ix == 0 {
                label(commit)
            } else {
                known.get(&**parent).and_then(|parent| label(parent))
            };
            let color = color.unwrap_or_else(|| {
                last = (last + 1) % COLORS;
                Color::Other(last)
            });
            below.push(Lane {
                to: parent.clone(),
                color,
            });
        }
        let mut node = Node {
            commit: commit.clone(),
            kind,
            above,
            below,
            names: vec![],
        };
        let own = node.color();
        let named = commit.refs.iter().map(|name| {
            let color = colors.get(name.id.as_str());
            (name.clone(), color.map(|color| color.unwrap_or(own)))
        });
        node.names = named.collect();
        node.names
            .sort_by_key(|(name, color)| look.order(name, *color));
        all.push(node);
    }
    add_differences(&mut all, look);
    all
}

/// Rows for commits that only the remote branch or only this one has.
fn add_differences(nodes: &mut Vec<Node>, look: &Look) {
    let (Some(head), Some(common)) = (&look.refs.head, look.common.as_deref()) else {
        return;
    };
    let remote = look.refs.remote.as_ref();
    if remote.is_some_and(|remote| remote.commit == head.commit) {
        return;
    }
    // Without the name in the graph there is nothing that a row could lead to.
    let shown = |name: &Ref| look.shown.iter().any(|other| other.id == name.id);
    let row = |id: &str, title: &str, name: &Ref, parent: &str| Commit {
        id: id.into(),
        parents: vec![parent.into()],
        author: name.name.clone(),
        subject: title.into(),
        ..Default::default()
    };
    let behind = |remote: &&Ref| look.incoming && remote.commit != common && shown(remote);
    if let Some(remote) = remote.filter(behind) {
        let before = nodes
            .iter()
            .rposition(|node| node.below.iter().any(|lane| *lane.to == *common));
        let after = nodes.iter().position(|node| *node.commit.id == *common);
        if let (Some(before), Some(after)) = (before, after) {
            let parents = &nodes[before].commit.parents;
            let merged = parents.len() == 2 && parents.iter().any(|id| **id == *common);
            if !merged {
                let Node { above, below, .. } = &mut nodes[before];
                for lane in above.iter_mut().chain(below) {
                    if *lane.to == *common && lane.color == Color::Remote {
                        lane.to = INCOMING.into();
                    }
                }
                let node = Node {
                    commit: row(INCOMING, "Incoming Changes", remote, common),
                    kind: Kind::Incoming,
                    above: nodes[before].below.clone(),
                    below: nodes[after].above.clone(),
                    names: vec![],
                };
                nodes.insert(after, node);
            }
        }
    }
    if look.outgoing && head.commit != common && shown(head) {
        let Some(at) = nodes.iter().position(|node| node.kind == Kind::Head) else {
            return;
        };
        let above = nodes[at].above.clone();
        let own = Lane {
            to: head.commit.as_str().into(),
            color: Color::Head,
        };
        nodes[at].above.push(own);
        let node = Node {
            commit: row(OUTGOING, "Outgoing Changes", head, &head.commit),
            kind: Kind::Outgoing,
            below: nodes[at].above.clone(),
            above,
            names: vec![],
        };
        nodes.insert(at, node);
    }
}

/// How a line is drawn, in points from the top left of its row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Step {
    Move(f32, f32),
    Line(f32, f32),
    /// A quarter of a circle with this radius. True turns clockwise.
    Arc(f32, bool, f32, f32),
}
use Step::*;

/// The lines of a row, in the order in which they are drawn.
pub(in crate::workbench) fn strokes(node: &Node) -> Vec<(Color, Vec<Step>)> {
    let middle = HEIGHT / 2.;
    let x = |column: usize| WIDTH * (column + 1) as f32;
    let own = node.column();
    let entered = own < node.above.len();
    let mut lines = vec![];
    let mut out = 0;
    for (ix, lane) in node.above.iter().enumerate() {
        if lane.to == node.commit.id {
            if ix == own {
                out += 1;
            } else {
                lines.push((
                    lane.color,
                    vec![
                        Move(x(ix), 0.),
                        Arc(WIDTH, true, x(ix) - WIDTH, WIDTH),
                        Line(x(own), WIDTH),
                    ],
                ));
            }
        } else if node.below.get(out).is_some_and(|next| next.to == lane.to) {
            let steps = if ix == out {
                vec![Move(x(ix), 0.), Line(x(ix), HEIGHT)]
            } else {
                vec![
                    Move(x(ix), 0.),
                    Line(x(ix), 6.),
                    Arc(CURVE, true, x(ix) - CURVE, middle),
                    Line(x(out) + CURVE, middle),
                    Arc(CURVE, false, x(out), middle + CURVE),
                    Line(x(out), HEIGHT),
                ]
            };
            lines.push((lane.color, steps));
            out += 1;
        }
    }
    for parent in node.commit.parents.iter().skip(1) {
        let Some(ix) = node.below.iter().rposition(|lane| lane.to == *parent) else {
            continue;
        };
        let start = x(ix) - WIDTH;
        lines.push((
            node.below[ix].color,
            vec![
                Move(start, middle),
                Arc(WIDTH, true, x(ix), HEIGHT),
                Move(start, middle),
                Line(x(own), middle),
            ],
        ));
    }
    if entered {
        let color = node.above[own].color;
        lines.push((color, vec![Move(x(own), 0.), Line(x(own), middle)]));
    }
    if !node.commit.parents.is_empty() {
        let steps = vec![Move(x(own), middle), Line(x(own), HEIGHT)];
        lines.push((node.color(), steps));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::source_control::repository::graph::Kind as Named;

    fn name(id: &str, commit: &str) -> Ref {
        Ref {
            id: id.into(),
            name: id.into(),
            kind: Named::Branch,
            commit: commit.into(),
        }
    }

    fn commit(text: &str, names: &[&str]) -> Commit {
        let mut ids = text.split_whitespace();
        let id = ids.next().unwrap();
        Commit {
            id: id.into(),
            parents: ids.map(Into::into).collect(),
            refs: names.iter().map(|other| name(other, id)).collect(),
            ..Default::default()
        }
    }

    fn look(head: &str, remote: Option<&str>, common: Option<&str>) -> Look {
        let refs = Refs {
            head: Some(name("main", head)),
            remote: remote.map(|remote| name("origin", remote)),
            ..Default::default()
        };
        Look {
            shown: refs.current(),
            refs,
            common: common.map(Into::into),
            incoming: true,
            outgoing: true,
        }
    }

    fn lanes(lanes: &[Lane]) -> Vec<(&str, Color)> {
        lanes.iter().map(|lane| (&*lane.to, lane.color)).collect()
    }

    #[test]
    fn a_line_goes_on_to_the_first_parent() {
        let commits = [
            commit("a b", &["main", "origin"]),
            commit("b c", &[]),
            commit("c", &["old"]),
        ];
        let all = nodes(&commits, &look("a", Some("a"), Some("a")));
        assert_eq!(all.len(), 3);
        assert_eq!((all[0].kind, all[1].kind), (Kind::Head, Kind::Commit));
        assert!(all[0].above.is_empty());
        assert_eq!(lanes(&all[1].below), [("c", Color::Head)]);
        assert!(all[2].below.is_empty());
        let names: Vec<_> = all[0].names.iter().map(|(_, color)| *color).collect();
        assert_eq!(names, [Some(Color::Head), Some(Color::Remote)]);
        assert_eq!(all[2].names[0].1, None);
        assert_eq!(all[0].width(), 22.);
        assert_eq!(
            strokes(&all[1]),
            [
                (Color::Head, vec![Move(11., 0.), Line(11., 11.)]),
                (Color::Head, vec![Move(11., 11.), Line(11., 22.)]),
            ]
        );
    }

    #[test]
    fn a_merge_opens_a_line_and_closes_it() {
        let commits = [
            commit("a b c", &["main"]),
            commit("c d", &[]),
            commit("b d", &[]),
            commit("d", &["topic"]),
        ];
        let mut look = look("a", None, None);
        look.shown.push(name("topic", "d"));
        let all = nodes(&commits, &look);
        let other = Color::Other(0);
        assert_eq!(lanes(&all[0].below), [("b", Color::Head), ("c", other)]);
        assert_eq!((all[1].column(), all[1].color()), (1, other));
        assert_eq!(all[1].width(), 33.);
        // The first line passes, the second one has the circle.
        assert_eq!(strokes(&all[1])[0].1, [Move(11., 0.), Line(11., 22.)]);
        assert_eq!(all[2].column(), 0);
        assert_eq!(lanes(&all[3].above), [("d", Color::Head), ("d", other)]);
        // Both lines end in the last commit, the second one from the side.
        let end = &strokes(&all[3])[0];
        assert_eq!(end.0, other);
        assert_eq!(
            end.1,
            [Move(22., 0.), Arc(11., true, 11., 11.), Line(11., 11.)]
        );
        // A chosen name takes the color of its line.
        assert_eq!(all[3].names[0].1, Some(Color::Head));
        let start = &strokes(&all[0])[0];
        assert_eq!(start.0, other);
        assert_eq!(start.1[1], Arc(11., true, 22., 22.));
    }

    #[test]
    fn a_line_moves_over_when_one_ends() {
        let node = Node {
            commit: commit("a", &[]),
            kind: Kind::Commit,
            above: vec![
                Lane {
                    to: "a".into(),
                    color: Color::Head,
                },
                Lane {
                    to: "b".into(),
                    color: Color::Remote,
                },
            ],
            below: vec![],
            names: vec![],
        };
        // A commit without parents leaves no line at all.
        assert_eq!(strokes(&node).len(), 1);
        let commits = [
            commit("x a b", &["main"]),
            commit("a b", &[]),
            commit("b", &[]),
        ];
        let all = nodes(&commits, &look("x", None, None));
        assert_eq!(lanes(&all[1].below).len(), 2);
        assert_eq!(all[2].column(), 0);
        let moved = Node {
            above: vec![
                Lane {
                    to: "a".into(),
                    color: Color::Head,
                },
                Lane {
                    to: "a".into(),
                    color: Color::Base,
                },
                Lane {
                    to: "b".into(),
                    color: Color::Remote,
                },
            ],
            below: vec![
                Lane {
                    to: "c".into(),
                    color: Color::Head,
                },
                Lane {
                    to: "b".into(),
                    color: Color::Remote,
                },
            ],
            commit: commit("a c", &[]),
            ..node
        };
        let lines = strokes(&moved);
        assert_eq!(lines[1].0, Color::Remote);
        assert_eq!(lines[1].1.last(), Some(&Line(22., 22.)));
        assert_eq!(lines[1].1[2], Arc(5., true, 28., 11.));
    }

    #[test]
    fn rows_show_what_was_not_pulled_or_pushed() {
        let commits = [
            commit("l b", &["main"]),
            commit("r b", &["origin"]),
            commit("b", &[]),
        ];
        let kinds = |look: &Look| {
            let all = nodes(&commits, look);
            all.iter().map(|node| node.kind).collect::<Vec<_>>()
        };
        let mut look = look("l", Some("r"), Some("b"));
        let all = nodes(&commits, &look);
        use Kind::*;
        assert_eq!(kinds(&look), [Outgoing, Head, Commit, Incoming, Commit]);
        assert_eq!(all[0].commit.author, "main");
        assert_eq!(lanes(&all[1].above), [("l", Color::Head)]);
        assert_eq!(
            lanes(&all[3].above),
            [("b", Color::Head), (INCOMING, Color::Remote)]
        );
        assert_eq!((all[3].column(), all[3].color()), (1, Color::Remote));
        assert!(!all[3].real() && all[4].real());
        look.incoming = false;
        assert_eq!(kinds(&look), [Outgoing, Head, Commit, Commit]);
        look.outgoing = false;
        assert_eq!(kinds(&look), [Head, Commit, Commit]);
        // Someone chose other names.
        look.incoming = true;
        look.outgoing = true;
        look.shown = vec![name("topic", "l")];
        assert_eq!(kinds(&look), [Head, Commit, Commit]);
        look.shown = look.refs.current();
        // Nothing to tell without a common commit.
        look.common = None;
        look.outgoing = true;
        assert_eq!(kinds(&look).len(), 3);
    }
}
