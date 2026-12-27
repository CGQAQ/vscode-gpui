//! Per-pane Sticky Scroll models. Indexing is lazy, so a document that is
//! never scrolled does not activate a symbol provider or start another parse.
use super::*;
use gpui::{Bounds, Modifiers, Pixels};
use gpui_kit::component::input::{FoldRange, RopeExt};
use std::{cell::RefCell, ops::Range, rc::Rc};

pub(super) const TOGGLE: &str = "editor.action.toggleStickyScroll";
pub(super) const FOCUS: &str = "editor.action.focusStickyScroll";
pub(super) const NEXT: &str = "editor.action.selectNextStickyScrollLine";
pub(super) const PREV: &str = "editor.action.selectPreviousStickyScrollLine";
pub(super) const GOTO: &str = "editor.action.goToFocusedStickyScrollLine";
pub(super) const BACK: &str = "editor.action.selectEditor";
const ENABLED: &str = "editor.stickyScroll.enabled";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Model {
    Outline,
    Folding,
    Indentation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Options {
    model: Model,
    pub limit: usize,
    pub horizontal: bool,
    pub tab_size: usize,
}

impl Options {
    fn read(
        settings: &settings::Settings,
        path: Option<&Path>,
        language: &str,
        tab_size: usize,
    ) -> Option<Self> {
        let get = |key| settings.at(path, key, language);
        (get(ENABLED) != false).then(|| Self {
            model: match get("editor.stickyScroll.defaultModel").as_str() {
                Some("indentationModel") => Model::Indentation,
                Some("foldingProviderModel") => Model::Folding,
                _ => Model::Outline,
            },
            limit: get("editor.stickyScroll.maxLineCount")
                .as_i64()
                .unwrap_or(5)
                .clamp(1, 20) as usize,
            horizontal: get("editor.stickyScroll.scrollWithEditor") != false,
            tab_size: tab_size.clamp(1, 128),
        })
    }
}

#[derive(Default)]
pub(super) struct Sticky {
    next: u64,
    pub panes: Vec<Pane>,
    over: Option<Over>,
}
impl Sticky {
    pub fn clear(&mut self) {
        // Keep the counter monotonic across extension host restarts.
        self.panes.clear();
        self.over = None;
    }

    /// Whether the last line of a block takes the place of its first one.
    pub fn shows_end(&self, session: u64, line: usize) -> bool {
        let over = self.over.as_ref();
        over.is_some_and(|over| over.shift && (over.session, over.line) == (session, line))
    }

    /// The name below the mouse, if a click with the key for links follows it.
    pub fn link(&self, session: u64) -> Option<Range<usize>> {
        let over = self.over.as_ref().filter(|over| over.session == session)?;
        over.name.clone().filter(|_| over.places > 0)
    }
}

/// Where a click on a line that stays in view leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Aim {
    Start,
    /// A place in the text.
    At(usize),
    End,
    Fold,
}

/// What the mouse is on.
struct Over {
    session: u64,
    /// The first line of its block.
    line: usize,
    at: Option<usize>,
    shift: bool,
    /// The name there, while the key for links is down.
    name: Option<Range<usize>>,
    /// How many places it leads to, once they are known.
    places: usize,
    _task: Option<Task<()>>,
}

#[derive(Clone)]
pub(super) struct Header {
    pub start: usize,
    pub end: usize,
    pub bounds: Bounds<Pixels>,
}

#[derive(Default)]
pub(super) struct Frame {
    pub rows: Vec<Header>,
    pub selected: usize,
}

#[derive(Default)]
pub(super) struct Source {
    indent: Vec<FoldRange>,
    pub highlights: Vec<(Range<usize>, String)>,
}

impl Source {
    fn parse(text: &str, language: &str, options: Options, rules: &folding::Rules) -> Self {
        let indent = folding::indent_candidates(text, options.tab_size, rules);
        let mut highlights = Vec::new();
        let mut start = 0;
        syntax_tokens::visit(language, text, 0..text.len(), |span, name, _| {
            let end = start + span.len();
            if !name.is_empty() {
                highlights.push((start..end, name.to_owned()));
            }
            start = end;
            (highlights.len() <= 50000).then_some(())
        });
        Self { indent, highlights }
    }
}

pub(super) struct Pane {
    pub session: u64,
    pub editor: Entity<EditorState>,
    pub focus: FocusHandle,
    pub frame: Rc<RefCell<Frame>>,
    pub options: Options,
    pub outline: Rc<Vec<FoldRange>>,
    pub source: Rc<Source>,
    path: Option<PathBuf>,
    version: u64,
    language: String,
    text: SharedString,
    task: Option<Task<()>>,
    observing: bool,
}

impl Pane {
    pub fn candidates<'a>(&'a self, state: &'a EditorState) -> &'a [FoldRange] {
        if self.options.model == Model::Outline && !self.outline.is_empty() {
            &self.outline
        } else if self.options.model != Model::Indentation && !state.fold_candidates().is_empty() {
            state.fold_candidates()
        } else {
            &self.source.indent
        }
    }
}

// Selection starts give the declaration line, excluding leading comments.
// The outline's closing line replaces its sticky header. For fold ranges
// the host and GPUI already supply an exclusive end.
fn outline(mut ranges: Vec<(usize, usize)>, count: usize) -> Vec<FoldRange> {
    ranges.retain(|&(start, end)| start < end && end < count);
    ranges.sort_unstable_by_key(|&(start, end)| (start, std::cmp::Reverse(end)));
    ranges.dedup_by_key(|pair| pair.0);
    let mut parents = Vec::new();
    let mut result = vec![];
    for (start, end) in ranges {
        while parents.last().is_some_and(|p| *p <= start) {
            parents.pop();
        }
        if parents.last().is_some_and(|p| *p < end) {
            continue;
        }
        result.push(FoldRange::new(start, end));
        parents.push(end);
    }
    result
}

impl Workbench {
    pub(super) fn sync_sticky(&mut self, cx: &mut Context<Self>) {
        let mut old = std::mem::take(&mut self.sticky.panes);
        for group in 0..self.groups.len() {
            if self.groups.hides(group) {
                continue;
            }
            let Some(ix) = self.groups.selected(group) else {
                continue;
            };
            let Some(tab) = self.tabs.get(ix) else {
                continue;
            };
            let other = self.mirrored(ix).map(|view| view.editor.clone());
            let own = tab.editor().filter(|_| tab.pane().is_none()).cloned();
            for editor in own.into_iter().chain(other) {
                self.sync_sticky_lines(ix, &editor, &mut old, cx);
            }
            if let Some(inner) = self.sticky_inside(ix)
                && let Some(editor) = self.tabs[inner].editor().cloned()
            {
                self.sync_sticky_lines(inner, &editor, &mut old, cx);
            }
        }
        for pane in old {
            if pane.observing
                && let Some(host) = &self.host
            {
                host.send(json!({"type":"dismissStickyOutline","session":pane.session}));
            }
        }
    }

    fn sync_sticky_lines(
        &mut self,
        ix: usize,
        editor: &Entity<EditorState>,
        old: &mut Vec<Pane>,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.text_of(ix).filter(|doc| !doc.large) else {
            return;
        };
        let (language, version) = (doc.language(), doc.version);
        let Some(options) =
            Options::read(&self.settings, doc.place(), language, doc.indent.tab_size)
        else {
            return;
        };
        if let Some(index) = old.iter().position(|pane| {
            pane.editor == *editor
                && pane.version == version
                && pane.language == language
                && pane.path.as_deref() == doc.key()
                && pane.options == options
        }) {
            self.sticky.panes.push(old.swap_remove(index));
            return;
        }
        let pane = Pane {
            session: self.sticky.next + 1,
            editor: editor.clone(),
            focus: cx.focus_handle(),
            frame: Default::default(),
            source: Default::default(),
            outline: Default::default(),
            options,
            path: doc.key().map(Path::to_owned),
            version,
            language: language.to_owned(),
            text: doc.text.clone(),
            task: None,
            observing: false,
        };
        self.sticky.next += 1;
        self.sticky.panes.push(pane);
    }

    pub(super) fn observe_sticky(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for pane in &mut self.sticky.panes {
            if pane.focus.is_focused(w) && pane.frame.borrow().rows.is_empty() {
                w.focus(&pane.editor.focus_handle(cx), cx);
            }
            if pane.task.is_some() || pane.editor.read(cx).scroll_y_f64() >= 0. {
                continue;
            }
            let options = pane.options;
            let session = pane.session;
            let language = pane.language.clone();
            let text = pane.text.clone();
            let rules = self.language_rules.folding(&language);
            pane.task=Some(cx.spawn(async move |this,cx|{
                cx.background_executor().timer(Duration::from_millis(120)).await;
                let _=this.update(cx, |app,_| {
                    if let Some(p)=app.sticky.panes.iter_mut().find(|p| p.session==session)
                        && options.model==Model::Outline
                        && let (Some(path),Some(host))=(&p.path, &app.host) {
                        p.observing=true;
                        host.send(json!({"type":"stickyOutline", "session":session,"path":path,"version":p.version}));
                    }
                });
                let source=cx.background_spawn(async move { Source::parse(&text,&language,options,&rules) }).await;
                let _=this.update(cx, |app,cx| {
                    if let Some(p)=app.sticky.panes.iter_mut().find(|p| p.session==session) {
                        p.source=Rc::new(source);
                        cx.notify();
                    }
                });
            }));
        }
    }

    pub(super) fn receive_sticky_outline(
        &mut self,
        session: u64,
        path: &Path,
        version: u64,
        ranges: Vec<(usize, usize)>,
        cx: &mut Context<Self>,
    ) {
        if let Some(p) = self.sticky.panes.iter_mut().find(|p| {
            p.session == session
                && p.observing
                && p.version == version
                && p.path.as_deref() == Some(path)
        }) {
            p.outline = Rc::new(outline(ranges, p.editor.read(cx).text().lines_len()));
            cx.notify();
        }
    }

    fn active_sticky(&self) -> Option<&Pane> {
        let editor = self.tabs.get(self.active)?.editor()?;
        self.sticky.panes.iter().find(|p| &p.editor == editor)
    }

    /// These lines have their own clicks.
    pub(super) fn is_on_sticky(&self, at: gpui::Point<Pixels>) -> bool {
        self.active_sticky().is_some_and(|pane| {
            let frame = pane.frame.borrow();
            frame.rows.iter().any(|row| row.bounds.contains(&at))
        })
    }

    pub(super) fn sticky_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.active_sticky().is_some_and(|p| p.focus.is_focused(w))
            || event.keystroke.modifiers != gpui::Modifiers::default()
        {
            return false;
        }
        let cmd = match event.keystroke.key.as_str() {
            "escape" => BACK,
            "up" => PREV,
            "down" => NEXT,
            "enter" => GOTO,
            _ => return false,
        };
        let _ = self.sticky_command(cmd, w, cx);
        true
    }

    pub(super) fn sticky_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        if id == TOGGLE {
            if self.active_sticky().is_some_and(|p| p.focus.is_focused(w)) {
                self.focus_editor(w, cx);
            }
            return self.write_preference(
                self.settings.workspace.get(ENABLED).is_some(),
                ENABLED,
                json!(self.settings.get(ENABLED, "") == false),
                cx,
            );
        }
        let Some(pane) = self.active_sticky() else {
            return Ok(());
        };
        if id == BACK {
            if pane.focus.is_focused(w) {
                self.focus_editor(w, cx);
            }
            return Ok(());
        }
        let mut frame = pane.frame.borrow_mut();
        if frame.rows.is_empty() {
            return Ok(());
        }
        let last = frame.rows.len() - 1;
        if id == FOCUS {
            frame.selected = last;
            w.focus(&pane.focus, cx);
        } else if pane.focus.is_focused(w) {
            match id {
                NEXT => frame.selected = (frame.selected + 1).min(last),
                PREV => frame.selected = frame.selected.saturating_sub(1),
                GOTO => {
                    let header = frame.rows[frame.selected].clone();
                    let session = pane.session;
                    drop(frame);
                    self.sticky_goto(session, header.start, Aim::Start, w, cx);
                }
                _ => {}
            }
        }
        cx.notify();
        Ok(())
    }

    /// The mouse is on a line that stays in view, or a key went down there.
    pub(super) fn point_at_sticky(
        &mut self,
        (session, line): (u64, usize),
        at: Option<usize>,
        keys: Modifiers,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.sticky.panes.iter().find(|p| p.session == session) else {
            self.sticky.over = None;
            return;
        };
        let state = pane.editor.read(cx);
        let name = at.filter(|_| self.follows_links(keys, cx)).and_then(|at| {
            let (text, at) = (state.text(), Pos::at(state.text(), at));
            let rules = self.language_rules.get(&pane.language);
            let word = rules.word_at(&text.slice_line(at.line).to_string(), at.character)?;
            let [start, end] = [word.start, word.end].map(|character| {
                let line = at.line;
                Pos { line, character }.byte(text)
            });
            Some(start..end)
        });
        let shift = keys.shift;
        if let Some(over) = &mut self.sticky.over
            && (over.session, over.line, over.shift) == (session, line, shift)
            && over.name == name
        {
            over.at = at;
            return;
        }
        let provider = state.lsp().definition_provider.clone();
        let (text, asked) = (state.text().clone(), name.clone().zip(provider));
        let task = asked.map(|(name, provider)| {
            let places = provider.definitions(&text, name.start, w, cx);
            cx.spawn(async move |app, cx| {
                let count = places.await.map_or(0, |places| places.len());
                // The task ends when the mouse goes to another name.
                let _ = app.update(cx, |app, cx| {
                    if let Some(over) = &mut app.sticky.over {
                        over.places = count;
                        cx.notify();
                    }
                });
            })
        });
        self.sticky.over = Some(Over {
            session,
            line,
            at,
            shift,
            name,
            places: 0,
            _task: task,
        });
        cx.notify();
    }

    pub(super) fn sticky_modifiers(
        &mut self,
        keys: Modifiers,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(over) = &self.sticky.over {
            let (place, at) = ((over.session, over.line), over.at);
            self.point_at_sticky(place, at, keys, w, cx);
        }
    }

    pub(super) fn leave_sticky(&mut self, session: u64, cx: &mut Context<Self>) {
        let over = self.sticky.over.as_ref();
        if over.is_some_and(|over| over.session == session) {
            self.sticky.over = None;
            cx.notify();
        }
    }

    /// A click on such a line. `at` is the place in the text, unless the
    /// click was beside it.
    pub(super) fn click_sticky(
        &mut self,
        (session, line): (u64, usize),
        at: Option<usize>,
        keys: Modifiers,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if keys.control || keys.alt || keys.platform {
            let name = self.sticky.link(session);
            let Some(at) = at.filter(|at| name.is_some_and(|name| name.contains(at))) else {
                return;
            };
            // A list of places opens below the line.
            let many = self.sticky.over.take().is_some_and(|over| over.places > 1);
            let aim = if many { Aim::Start } else { Aim::At(at) };
            self.sticky_goto(session, line, aim, w, cx);
            self.go_to_name(at, keys.secondary(cx) && keys.alt, cx);
            return;
        }
        let aim = match at {
            _ if keys.shift => Aim::End,
            Some(at) => Aim::At(at),
            None => Aim::Start,
        };
        self.sticky.over = None;
        self.sticky_goto(session, line, aim, w, cx);
    }

    pub(super) fn sticky_goto(
        &mut self,
        session: u64,
        line: usize,
        aim: Aim,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.sticky.panes.iter().find(|p| p.session == session) else {
            return;
        };
        let limit = pane.options.limit;
        let Some(ix) = self
            .tabs
            .iter()
            .position(|tab| tab.editor() == Some(&pane.editor))
        else {
            return;
        };
        let frame = pane.frame.borrow();
        let Some(slot) = frame.rows.iter().position(|row| row.start == line) else {
            return;
        };
        let end = frame.rows[slot].end;
        drop(frame);
        let revision = self.text_of(ix).map(|d| d.version);
        if revision != Some(pane.version) || !self.groups.visible(self.groups.outer(ix)) {
            return;
        }
        self.activate(ix, w, cx);
        let Some(editor) = self.tabs.get(self.active).and_then(Tab::editor).cloned() else {
            return;
        };
        let text = editor.read(cx).text();
        let last = text.lines_len().saturating_sub(1);
        let pos = match aim {
            Aim::At(at) => Pos::at(text, at),
            Aim::End => Pos::at(text, text.line_start_offset(end.min(last))),
            Aim::Start | Aim::Fold => Pos::at(text, text.line_start_offset(line.min(last))),
        };
        // An arrow leaves the cursor where it is.
        if aim != Aim::Fold {
            self.set_selection(self.active, pos, pos, cx);
        }
        editor.update(cx, |state, cx| {
            if aim == Aim::Fold {
                state.set_folded(line, true, cx);
            }
            let row = state.display_map().buffer_line_to_display_row(pos.line);
            let height = f64::from(f32::from(state.line_height().unwrap_or(gpui::px(20.))));
            let page = f64::from(f32::from(state.input_bounds().size.height));
            let top = row as f64 * height;
            let shown = -state.scroll_y_f64();
            let above = match aim {
                // The end stays where it is if it is in sight.
                Aim::End if top >= shown + slot as f64 * height && top + height <= shown + page => {
                    return;
                }
                Aim::End => (page - height) / 2.,
                // Below the lines that will be above it, where the row was.
                Aim::Fold => slot as f64 * height,
                Aim::Start | Aim::At(_) => (limit as f64 * height).min(page / 2.),
            };
            state.set_scroll_y_f64(-(top - above.max(0.)).max(0.), cx);
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_outlines_drop_duplicates_invalid_and_crossing_ranges() {
        let scopes = outline(
            vec![(3, 7), (0, 8), (0, 9), (4, 8), (7, 9), (5, 5), (6, 11)],
            10,
        );
        assert_eq!(
            scopes,
            [
                FoldRange::new(0, 9),
                FoldRange::new(3, 7),
                FoldRange::new(7, 9)
            ]
        );
    }
    #[test]
    fn model_and_limit_follow_language_configuration() {
        let mut s = settings::Settings::default();
        let opts = Options::read(&s, None, "rust", 4).unwrap();
        assert_eq!(opts.limit, 5);
        assert!(opts.horizontal && opts.model == Model::Outline);
        s.user = json!({"editor.stickyScroll.enabled":false,"[rust]":{"editor.stickyScroll.enabled":true,
        "editor.stickyScroll.maxLineCount":56,"editor.stickyScroll.defaultModel":"indentationModel","editor.stickyScroll.scrollWithEditor":false}});
        assert!(Options::read(&s, None, "python", 4).is_none());
        let opts = Options::read(&s, None, "rust", 8).unwrap();
        assert_eq!(opts.limit, 20);
        assert_eq!(opts.model, Model::Indentation);
        assert!(!opts.horizontal);
    }
}
