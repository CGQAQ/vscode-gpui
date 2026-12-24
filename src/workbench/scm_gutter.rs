//! Which lines of the visible files differ from source control. A file has one
//! session, however many editors show it. The marks beside the text are drawn
//! by `view::change_marks`; they are independent of breakpoints, diagnostics
//! and extension decoration handles.
use super::*;
use gpui::{App, px, rgba};
use gpui_kit::component::input::{
    GutterDecorationCollection, OverviewRulerDecoration, OverviewRulerLane, Rope,
};
use std::{ops::Range, rc::Rc, sync::Arc};

mod marks;
mod preferences;
use marks::destination;
pub(super) use marks::{Kind, Look, Mark, compare};
pub(super) use preferences::preferences;

#[derive(Default)]
pub(super) struct Gutters {
    next: u64,
    visible: Vec<Session>,
}

/// An editor that shows the file.
struct Pane {
    editor: Entity<EditorState>,
    /// It only keeps the space for the marks.
    strip: Option<GutterDecorationCollection>,
    ruler: Option<ruler::Ruler>,
}

impl Pane {
    fn dispose(&mut self, cx: &mut App) {
        if let Some(strip) = self.strip.take() {
            strip.dispose(cx);
        }
        if let Some(ruler) = self.ruler.take() {
            ruler.dispose(cx);
        }
    }
}

pub(super) struct Session {
    /// Each version of the text has an id of its own, so that late answers
    /// can be told apart.
    id: u64,
    path: PathBuf,
    version: u64,
    text: SharedString,
    look: Look,
    pub marks: Rc<[Mark]>,
    /// The version in source control, if there is one.
    pub original: Option<Arc<str>>,
    /// Who knows it.
    pub label: SharedString,
    /// The address of the original, and the menu that extensions add.
    origin: (Option<String>, Option<usize>),
    /// Counts the comparisons.
    pub serial: u64,
    /// The marks are about an older text, and have moved with the edits.
    pub stale: bool,
    attached: bool,
    git: bool,
    task: Option<Task<()>>,
    panes: Vec<Pane>,
}

impl Session {
    fn matches(&self, doc: &Document) -> bool {
        self.version == doc.version && doc.path.as_ref() == Some(&self.path)
    }

    pub fn text(&self) -> &SharedString {
        &self.text
    }

    /// Whether the local repository has the original.
    pub fn is_git(&self) -> bool {
        self.git
    }

    /// What extensions add above the comparison of a change.
    pub fn spot(&self, index: usize) -> menus::MenuSpot {
        let ranges: Vec<_> = self.marks.iter().map(Mark::lines).collect();
        let (resource, menu) = match &self.origin {
            // The host knows only what it has compared.
            _ if self.git => (None, Some(0)),
            (resource, menu) => (resource.as_ref(), *menu),
        };
        let target = json!({"path":self.path, "resource":resource, "ranges":ranges, "index":index});
        menus::MenuSpot::new("scm/change/title", menu, target)
    }

    fn dispose(&mut self, cx: &mut App) {
        for pane in &mut self.panes {
            pane.dispose(cx);
        }
    }

    /// Keep the marks at their lines until there are new ones.
    fn follow(&mut self, doc: &Document) {
        let between;
        if !self.marks.is_empty() {
            let edits = if doc.edits.fits(&self.text, &doc.text) {
                &doc.edits
            } else {
                between = document::Tracked::between(&self.text, &doc.text);
                &between
            };
            let text = Rope::from(doc.text.as_ref());
            let marks = self.marks.iter().filter_map(|m| m.follow(edits, &text));
            self.marks = marks.collect();
        }
        self.text = doc.text.clone();
        self.version = doc.version;
        self.stale = true;
    }

    fn replace(&mut self, ranges: Vec<[usize; 4]>, cx: &mut App) {
        self.marks = Rc::default();
        if !ranges.is_empty() {
            let text = Rope::from(self.text.as_ref());
            let marks = ranges
                .into_iter()
                .filter_map(|lines| Mark::from_lines(lines, &text));
            self.marks = marks.collect();
        }
        self.stale = false;
        self.serial += 1;
        self.paint(cx);
    }

    fn paint(&mut self, cx: &mut App) {
        // Files in source control keep the space, so that the text stays
        // where it is when the first line changes.
        let strip = self.look.has_gutter() && self.original.is_some();
        let ruler = self.look.has_overview() && !self.marks.is_empty();
        let marks: Vec<_> = if ruler {
            let marks = self.marks.iter().map(|mark| {
                OverviewRulerDecoration::new(mark.bytes.clone())
                    .with_lane(OverviewRulerLane::Left)
                    .with_color(rgba(mark.kind.overview(cx)).into())
            });
            marks.collect()
        } else {
            vec![]
        };
        for pane in &mut self.panes {
            if !strip && let Some(strip) = pane.strip.take() {
                strip.dispose(cx);
            }
            if let Some(ruler) = pane.ruler.take() {
                ruler.dispose(cx);
            }
            let has_strip = pane.strip.is_some();
            let (added, ruler) = pane.editor.update(cx, |state, cx| {
                if strip {
                    state.set_gutter_decorations_width(px(self.look.width), cx);
                }
                let added = (strip && !has_strip)
                    .then(|| state.create_gutter_decorations_collection(vec![], cx));
                let ruler = ruler.then(|| ruler::Ruler::new(state, marks.clone(), cx));
                (added, ruler)
            });
            pane.strip = pane.strip.take().or(added);
            pane.ruler = ruler;
        }
    }
}

/// A file that some editors show.
struct Shown<'a> {
    doc: &'a Document,
    path: &'a PathBuf,
    look: Look,
    editors: Vec<&'a Entity<EditorState>>,
}

impl Gutters {
    pub(super) fn minimap(&self, doc: &Document, cx: &App) -> Vec<(Range<usize>, u32)> {
        self.visible
            .iter()
            .find(|s| s.look.has_minimap() && s.matches(doc))
            .into_iter()
            .flat_map(|s| s.marks.iter().take(1024))
            .map(|m| (m.rows.clone(), m.kind.minimap(cx)))
            .collect()
    }

    /// The session of a file.
    pub(super) fn of(&self, path: &Path) -> Option<&Session> {
        self.visible.iter().find(|s| s.path == path)
    }

    /// The marks to draw beside the text of an editor.
    pub(super) fn beside(&self, editor: &Entity<EditorState>) -> Option<(Rc<[Mark]>, Look)> {
        let is_shown = |s: &&Session| s.panes.iter().any(|pane| pane.editor == *editor);
        let session = self.visible.iter().find(is_shown)?;
        (session.look.has_gutter() && !session.marks.is_empty())
            .then(|| (session.marks.clone(), session.look))
    }

    #[cfg(feature = "smoke")]
    pub(super) fn check_layers(&self, cx: &App, gutter: usize, overview: usize) -> bool {
        self.visible.iter().any(|s| {
            let is_shown = s.look.has_gutter() && s.panes.iter().all(|p| p.strip.is_some());
            !s.stale
                && s.marks
                    .iter()
                    .map(|m| m.kind)
                    .eq([Kind::Added, Kind::Modified, Kind::Deleted])
                && if is_shown { s.marks.len() } else { 0 } == gutter
                && s.panes.iter().all(|pane| {
                    let ruler = pane.ruler.as_ref();
                    ruler.map_or(0, |r| r.get_ranges(cx).len()) == overview
                })
        })
    }

    #[cfg(feature = "smoke")]
    pub(super) fn git_changes(&self, path: &Path, rows: &[usize]) -> bool {
        self.visible.iter().any(|s| {
            s.git
                && !s.stale
                && s.path == path
                && s.panes.iter().any(|pane| pane.strip.is_some())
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
            session.paint(cx);
        }
        self.repaint_quick_diff(cx);
    }

    fn shown_files(&self) -> Vec<Shown<'_>> {
        let mut files = Vec::<Shown>::new();
        if !self.trust.trusted {
            return files;
        }
        let tabs = (0..self.groups.len()).filter_map(|group| self.groups.selected(group));
        let tabs = tabs.filter(|&ix| matches!(self.tabs[ix], Tab::Doc(_) | Tab::Linked(_)));
        let here = tabs.filter_map(|ix| {
            let doc = self.model_index(ix).and_then(|ix| self.tabs[ix].doc())?;
            let other = self.mirrored(ix).map(|view| &view.editor);
            Some((doc, self.tabs[ix].editor()?, other))
        });
        let windows = (self.window_texts()).map(|(doc, editor)| (doc, editor, None));
        for (doc, editor, other) in here.chain(windows) {
            let Some(path) = &doc.path else {
                continue;
            };
            if let Some(file) = files.iter_mut().find(|file| file.path == path) {
                file.editors.extend(std::iter::once(editor).chain(other));
            } else if let Some(look) = Look::read(&self.settings, path, doc.language()) {
                files.push(Shown {
                    doc,
                    path,
                    look,
                    editors: std::iter::once(editor).chain(other).collect(),
                });
            }
        }
        files
    }

    pub(super) fn sync_gutters(&mut self, cx: &mut Context<Self>) {
        let attached = self.host.is_some();
        let mut gutters = std::mem::take(&mut self.gutters);
        let shown = self.shown_files();
        gutters.visible.retain_mut(|s| {
            if shown.iter().any(|file| *file.path == s.path) {
                return true;
            }
            s.dispose(cx);
            if let Some(host) = &self.host {
                host.send(json!({"type":"scmGutter","session":s.id,"path":s.path}));
            }
            false
        });
        let mut local = Vec::new();
        for file in shown {
            let doc = file.doc;
            let old = gutters.visible.iter().position(|s| s.path == *file.path);
            let is_new = old.is_none();
            let at = old.unwrap_or_else(|| {
                gutters.visible.push(Session {
                    id: 0,
                    path: file.path.clone(),
                    version: doc.version,
                    text: doc.text.clone(),
                    look: file.look,
                    marks: Rc::default(),
                    original: None,
                    label: SharedString::default(),
                    origin: Default::default(),
                    serial: 0,
                    stale: true,
                    attached,
                    git: false,
                    task: None,
                    panes: vec![],
                });
                gutters.visible.len() - 1
            });
            let s = &mut gutters.visible[at];
            let asks = is_new
                || s.version != doc.version
                || s.attached != attached
                || s.look.trims != file.look.trims;
            s.attached = attached;
            let mut repaints = s.look != file.look;
            s.look = file.look;
            if s.version != doc.version {
                s.follow(doc);
                repaints = true;
            }
            s.panes.retain_mut(|pane| {
                let is_shown = file.editors.contains(&&pane.editor);
                if !is_shown {
                    pane.dispose(cx);
                }
                is_shown
            });
            for editor in file.editors {
                if !s.panes.iter().any(|pane| pane.editor == *editor) {
                    s.panes.push(Pane {
                        editor: editor.clone(),
                        strip: None,
                        ruler: None,
                    });
                    repaints = true;
                }
            }
            if repaints {
                s.paint(cx);
            }
            if asks {
                gutters.next += 1;
                s.id = gutters.next;
                s.task = None;
                if let Some(host) = &self.host {
                    host.send(
                        json!({"type":"scmGutter","path":s.path,"session":s.id,"fresh":is_new,
                        "version":s.version,"ignoreTrimWhitespace":s.look.trims}),
                    );
                } else {
                    local.push(s.id);
                }
            }
        }
        self.gutters = gutters;
        for id in local {
            self.git_gutter(id, cx);
        }
    }

    /// The host has compared a file. It sends the original only when that is
    /// not the one that it has sent before.
    pub(super) fn receive_scm_gutter(
        &mut self,
        id: u64,
        ranges: Option<Vec<[usize; 4]>>,
        label: Option<String>,
        original: Option<String>,
        origin: (Option<String>, Option<usize>),
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.gutters.visible.iter_mut().find(|s| s.id == id) else {
            return;
        };
        if !self.tabs.iter().filter_map(Tab::doc).any(|d| s.matches(d)) {
            return;
        }
        s.task = None;
        if let Some(ranges) = ranges {
            if let Some(text) = original {
                s.original = Some(text.into());
            }
            s.label = label.unwrap_or_default().into();
            s.origin = origin;
            s.git = false;
            s.replace(ranges, cx);
            cx.notify();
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
        let root = self.repository_of(&s.path).map(Path::to_owned);
        if !self.trust.trusted {
            return;
        }
        let root = root.filter(|root| self.git_enabled(root));
        let Some(s) = self.gutters.visible.iter_mut().find(|s| s.id == id) else {
            return;
        };
        let Some(root) = root else {
            s.git = true;
            s.task = None;
            s.original = None;
            s.replace(vec![], cx);
            return cx.notify();
        };
        let Some(doc) = self.tabs.iter().filter_map(Tab::doc).find(|d| s.matches(d)) else {
            return;
        };
        let path = s.path.clone();
        let after = doc.text.clone();
        let fallback = doc.saved.format().fallback();
        let trims = s.look.trims;
        s.git = true;
        s.task = Some(cx.spawn(async move |owner, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            // This asks the disk, so not for every key.
            if !matches!(owner.update(cx, |app, cx| app.require_trust(cx)), Ok(true)) {
                return;
            }
            let found = cx
                .background_spawn(async move {
                    let before =
                        source_control::Repository::gutter_base(&root, &path, fallback).ok()?;
                    let lines = compare(&before, &after, trims);
                    Some((Arc::<str>::from(before), lines))
                })
                .await;
            let _ = owner.update(cx, |app, cx| {
                if let Some(s) = app.gutters.visible.iter_mut().find(|s| s.git && s.id == id)
                    && app.tabs.iter().filter_map(Tab::doc).any(|d| s.matches(d))
                {
                    let (original, lines) = found.unzip();
                    s.original = original;
                    s.label = "Git Local Changes (Working Tree)".into();
                    s.replace(lines.unwrap_or_default(), cx);
                    cx.notify();
                }
            });
        }));
    }

    /// The staged version of a file, for formatting only what changed since.
    pub(super) fn git_original(&self, request: u64, path: PathBuf, cx: &mut Context<Self>) {
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let root = self.repository_of(&path).map(Path::to_owned);
        let doc = self.index(&path).and_then(|ix| self.tabs[ix].doc());
        let fallback = doc.map(|doc| doc.saved.format().fallback());
        let trusted = self.trust.trusted;
        let root = root.filter(|root| self.git_enabled(root));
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
