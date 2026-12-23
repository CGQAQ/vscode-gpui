//! A visible text editor owns its gutter and overview collections. They are
//! independent of breakpoints, diagnostics and extension decoration handles.
use super::*;
use gpui::{App, Hsla};
use gpui_kit::component::input::{
    GutterDecoration, GutterDecorationCollection, OverviewRulerDecoration,
    OverviewRulerDecorationCollection, OverviewRulerLane, Rope, RopeExt,
};
use std::ops::Range;

#[derive(Default)]
pub(super) struct Gutters {
    next: u64,
    visible: Vec<Session>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    All,
    Gutter,
    Minimap,
    Overview,
}

fn mode(value: &Value) -> Option<Mode> {
    match value.as_str() {
        Some("none") => None,
        Some("minimap") => Some(Mode::Minimap),
        Some("gutter") => Some(Mode::Gutter),
        Some("overview") => Some(Mode::Overview),
        _ if value == false => None,
        _ => Some(Mode::All),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, PartialEq)]
struct Mark {
    kind: Kind,
    rows: Range<usize>,
    bytes: Range<usize>,
}

impl Mark {
    // Code - OSS supplies one-based, half-open line ranges. An empty range
    // tells GPUI to draw a boundary at the deletion, including at EOF.
    fn from_lines([a, b, c, d]: [usize; 4], text: &Rope) -> Option<Self> {
        let lines = text.lines_len();
        if a == 0 || c == 0 || b < a || d < c || (a == b && c == d) || d > lines + 1 {
            return None;
        }
        let kind = if c == d {
            Kind::Deleted
        } else if a == b {
            Kind::Added
        } else {
            Kind::Modified
        };
        let start = (c - 1).min(lines - 1);
        let offset = |n| {
            if n > lines {
                text.len()
            } else {
                text.line_start_offset(n - 1)
            }
        };
        Some(Self {
            kind,
            rows: start..(d - 1).max(start + 1),
            bytes: offset(c)..offset(d),
        })
    }

    fn color(&self, theme: Option<&theme::ColorTheme>) -> Hsla {
        let key = match self.kind {
            Kind::Added => "editorGutter.addedBackground",
            Kind::Modified => "editorGutter.modifiedBackground",
            Kind::Deleted => "editorGutter.deletedBackground",
        };
        decorations::color(key, theme)
            .or_else(|| decorations::color(key, None))
            .unwrap()
    }
}

fn destination(marks: &[Mark], line: usize, previous: bool) -> Option<usize> {
    let target = if previous {
        marks
            .iter()
            .rev()
            .find(|m| m.rows.end <= line)
            .or_else(|| marks.last())
    } else {
        marks
            .iter()
            .find(|m| m.rows.start > line)
            .or_else(|| marks.first())
    };
    target.map(|m| m.rows.start)
}

struct Session {
    id: u64,
    path: PathBuf,
    version: u64,
    editor: Entity<EditorState>,
    mode: Mode,
    marks: Vec<Mark>,
    attached: bool,
    git: bool,
    task: Option<Task<()>>,
    gutter: Option<GutterDecorationCollection>,
    ruler: Option<OverviewRulerDecorationCollection>,
}

impl Session {
    fn matches(&self, doc: &Document) -> bool {
        self.editor == doc.editor
            && self.version == doc.version
            && doc.path.as_ref() == Some(&self.path)
    }

    fn dispose(&mut self, cx: &mut App) {
        if let Some(layer) = self.gutter.take() {
            layer.dispose(cx);
        }
        if let Some(layer) = self.ruler.take() {
            layer.dispose(cx);
        }
    }

    fn replace(&mut self, ranges: Vec<[usize; 4]>, themes: &[theme::ColorTheme], cx: &mut App) {
        let text = self.editor.read(cx).text();
        self.marks = ranges
            .into_iter()
            .filter_map(|r| Mark::from_lines(r, text))
            .collect();
        self.paint(themes, cx);
    }

    fn paint(&mut self, themes: &[theme::ColorTheme], cx: &mut App) {
        self.dispose(cx);
        if self.marks.is_empty() || self.mode == Mode::Minimap {
            return;
        }
        let active = cx.global::<theme::Active>();
        let theme = themes.iter().find(|t| t.id == active.id);
        self.editor.update(cx, |state, cx| {
            if self.mode != Mode::Overview {
                let marks = self
                    .marks
                    .iter()
                    .map(|m| GutterDecoration::new(m.bytes.clone()).with_color(m.color(theme)))
                    .collect();
                self.gutter = Some(state.create_gutter_decorations_collection(marks, cx));
            }
            if self.mode != Mode::Gutter {
                let marks = self
                    .marks
                    .iter()
                    .map(|m| {
                        OverviewRulerDecoration::new(m.bytes.clone())
                            .with_lane(OverviewRulerLane::Left)
                            .with_color(m.color(theme))
                    })
                    .collect();
                self.ruler = Some(state.create_overview_ruler_decorations_collection(marks, cx));
            }
        });
    }
}

impl Gutters {
    pub(super) fn minimap(&self, doc: &Document, cx: &App) -> Vec<(Range<usize>, u32)> {
        self.visible
            .iter()
            .find(|s| matches!(s.mode, Mode::All | Mode::Minimap) && s.matches(doc))
            .into_iter()
            .flat_map(|s| s.marks.iter().take(1024))
            .map(|m| {
                let (name, fallback) = match m.kind {
                    Kind::Added => ("minimapGutter.addedBackground", 0x2ea043ff),
                    Kind::Modified => ("minimapGutter.modifiedBackground", 0x0078d4ff),
                    Kind::Deleted => ("minimapGutter.deletedBackground", 0xf85149ff),
                };
                (m.rows.clone(), theme::ink(cx, name, fallback, fallback))
            })
            .collect()
    }

    #[cfg(feature = "smoke")]
    pub(super) fn check_layers(&self, cx: &App, gutter: usize, overview: usize) -> bool {
        self.visible.iter().any(|s| {
            s.marks
                .iter()
                .map(|m| m.kind)
                .eq([Kind::Added, Kind::Modified, Kind::Deleted])
                && s.gutter.as_ref().map_or(0, |g| g.get_ranges(cx).len()) == gutter
                && s.ruler.as_ref().map_or(0, |r| r.get_ranges(cx).len()) == overview
        })
    }

    #[cfg(feature = "smoke")]
    pub(super) fn git_changes(&self, path: &Path, rows: &[usize]) -> bool {
        self.visible.iter().any(|s| {
            s.git
                && s.path == path
                && s.gutter.is_some()
                && s.marks
                    .iter()
                    .map(|m| m.rows.start)
                    .eq(rows.iter().copied())
        })
    }

    #[cfg(feature = "smoke")]
    pub(super) fn idle(&self) -> bool {
        self.visible.is_empty()
    }

    pub(super) fn clear(&mut self, cx: &mut App) {
        for mut session in self.visible.drain(..) {
            session.dispose(cx);
        }
    }
}

impl Workbench {
    pub(super) fn repaint_gutters(&mut self, cx: &mut Context<Self>) {
        for session in &mut self.gutters.visible {
            session.paint(&self.themes, cx);
        }
    }

    pub(super) fn sync_gutters(&mut self, cx: &mut Context<Self>) {
        let docs: Vec<_> = (0..self.groups.len())
            .filter_map(|group| {
                let Tab::Doc(doc) = self.tabs.get(self.groups.selected(group)?)? else {
                    return None;
                };
                if !self.trust.trusted {
                    return None;
                }
                let path = doc.path.as_ref()?;
                let mode = mode(self.settings.at(
                    Some(path),
                    "scm.diffDecorations",
                    doc.language(),
                ))?;
                Some((doc.as_ref(), path, mode))
            })
            .collect();
        self.gutters.visible.retain_mut(|s| {
            if s.attached == self.host.is_some()
                && let Some((_, _, mode)) = docs.iter().find(|(doc, _, _)| s.matches(doc))
            {
                if s.mode != *mode {
                    s.mode = *mode;
                    s.paint(&self.themes, cx);
                }
                return true;
            }
            s.dispose(cx);
            if let Some(host) = &self.host {
                host.send(json!({"type":"scmGutter","session":s.id,"path":s.path}));
            }
            false
        });
        let mut local = Vec::new();
        for (doc, path, mode) in docs {
            if self.gutters.visible.iter().any(|s| s.matches(doc)) {
                continue;
            }
            self.gutters.next += 1;
            let id = self.gutters.next;
            self.gutters.visible.push(Session {
                id,
                path: path.clone(),
                version: doc.version,
                editor: doc.editor.clone(),
                mode,
                marks: vec![],
                attached: self.host.is_some(),
                git: false,
                task: None,
                gutter: None,
                ruler: None,
            });
            if let Some(host) = &self.host {
                host.send(
                    json!({"type":"scmGutter","path":path,"session":id,"version":doc.version}),
                );
            } else {
                local.push(id);
            }
        }
        for id in local {
            self.git_gutter(id, cx);
        }
    }

    pub(super) fn receive_scm_gutter(
        &mut self,
        id: u64,
        ranges: Option<Vec<[usize; 4]>>,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.gutters.visible.iter_mut().find(|s| s.id == id) else {
            return;
        };
        if !self.tabs.iter().filter_map(Tab::doc).any(|d| s.matches(d)) {
            return;
        }
        s.task = None;
        s.git = false;
        if let Some(ranges) = ranges {
            s.replace(ranges, &self.themes, cx);
        } else {
            self.git_gutter(id, cx);
        }
    }

    pub(super) fn refresh_git_gutters(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<_> = self
            .gutters
            .visible
            .iter()
            .filter(|s| s.git)
            .map(|s| s.id)
            .collect();
        for id in ids {
            self.git_gutter(id, cx);
        }
    }

    fn git_gutter(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(s) = self.gutters.visible.iter().find(|s| s.id == id) else {
            return;
        };
        let Some(folder) = self.workspace.project.folder(&s.path) else {
            return;
        };
        let root = folder.path.clone();
        if !self.trust.trusted || !self.require_trust(cx) {
            return;
        }
        let Some(s) = self.gutters.visible.iter_mut().find(|s| s.id == id) else {
            return;
        };
        let Some(doc) = self.tabs.iter().filter_map(Tab::doc).find(|d| s.matches(d)) else {
            return;
        };
        let path = s.path.clone();
        let after = doc.text.clone();
        let fallback = doc.saved.format().fallback();
        s.git = true;
        s.task = Some(cx.spawn(async move |owner, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            let ranges = cx
                .background_spawn(async move {
                    source_control::Repository::gutter_base(&root, &path, fallback)
                        .map(|before| diff::line_changes(before, after.to_string()))
                        .unwrap_or_default()
                })
                .await;
            let _ = owner.update(cx, |app, cx| {
                if let Some(s) = app.gutters.visible.iter_mut().find(|s| s.git && s.id == id)
                    && app.tabs.iter().filter_map(Tab::doc).any(|d| s.matches(d))
                {
                    s.replace(ranges, &app.themes, cx);
                }
            });
        }));
    }

    /// The staged version of a file, for formatting only what changed since.
    pub(super) fn git_original(&self, request: u64, path: PathBuf, cx: &mut Context<Self>) {
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let root = self.workspace.project.folder(&path).map(|f| f.path.clone());
        let doc = self.index(&path).and_then(|ix| self.tabs[ix].doc());
        let fallback = doc.map(|doc| doc.saved.format().fallback());
        let trusted = self.trust.trusted;
        cx.background_spawn(async move {
            let text = root
                .zip(fallback)
                .filter(|_| trusted)
                .and_then(|(root, encoding)| {
                    source_control::Repository::gutter_base(&root, &path, encoding).ok()
                });
            let _ = sender.send(
                json!({"type":"result","requestId":request,"ok":text.is_some(),"value":text}),
            );
        })
        .detach();
    }

    pub(super) fn navigate_scm_change(&self, previous: bool, cx: &mut Context<Self>) {
        let Some(Tab::Doc(doc)) = self.tabs.get(self.active) else {
            return;
        };
        let Some(s) = self.gutters.visible.iter().find(|s| s.matches(doc)) else {
            return;
        };
        if let Some(line) = destination(&s.marks, doc.current_selection(cx).1.line, previous) {
            let pos = Pos { line, character: 0 };
            self.set_selection(self.active, pos, pos, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_changes_preserve_utf8_empty_lines_and_deletion_boundaries() {
        let text = Rope::from("😀\n\nend");
        let added = Mark::from_lines([1, 1, 1, 3], &text).unwrap();
        assert_eq!(added.kind, Kind::Added);
        assert_eq!(added.bytes, 0..6);
        let middle = Mark::from_lines([1, 2, 2, 3], &text).unwrap();
        assert_eq!(middle.kind, Kind::Modified);
        assert_eq!(middle.bytes, 5..6);
        for (row, offset) in [(1, 0), (3, 6), (4, 9)] {
            let removed = Mark::from_lines([1, 2, row, row], &text).unwrap();
            assert_eq!(removed.kind, Kind::Deleted);
            assert_eq!(removed.bytes, offset..offset);
        }
        assert!(Mark::from_lines([0, 1, 2, 2], &text).is_none());
        assert!(Mark::from_lines([1, 2, 3, usize::MAX], &text).is_none());
    }

    #[test]
    fn git_hunks_wrap_and_skip_the_current_changed_block() {
        let after = "before\nadded\nstable\nmodified\nmore\nend\n";
        let text = Rope::from(after);
        let ranges = diff::line_changes(
            "before\nstable\noriginal\nend\nremoved\n".into(),
            after.into(),
        );
        let marks: Vec<_> = ranges
            .into_iter()
            .map(|r| Mark::from_lines(r, &text).unwrap())
            .collect();
        assert_eq!(
            marks.iter().map(|m| m.kind).collect::<Vec<_>>(),
            [Kind::Added, Kind::Modified, Kind::Deleted]
        );
        assert_eq!(destination(&marks, 4, true), Some(1));
        assert_eq!(destination(&marks, 4, false), Some(6));
        assert_eq!(destination(&marks, 6, false), Some(1));
        assert_eq!(destination(&marks, 1, true), Some(6));
        assert_eq!(destination(&[], 0, false), None);
        assert_eq!(mode(&json!("none")), None);
        assert_eq!(mode(&json!("gutter")), Some(Mode::Gutter));
        assert_eq!(mode(&json!("overview")), Some(Mode::Overview));
        assert_eq!(mode(&json!("minimap")), Some(Mode::Minimap));
        assert_eq!(mode(&Value::Null), Some(Mode::All));
    }
}
