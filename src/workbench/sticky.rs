//! Per-pane Sticky Scroll models. Indexing is lazy, so a document that is
//! never scrolled does not activate a symbol provider or start another parse.
use super::*;
use gpui::{Bounds, Pixels};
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
}
impl Sticky {
    pub fn clear(&mut self) {
        // Keep the counter monotonic across extension host restarts.
        self.panes.clear();
    }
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
    fn parse(text: &str, language: &str, options: Options) -> Self {
        let indent = folding::indent_candidates(text, options.tab_size);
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
            if self.groups.maximized() && self.groups.focused() != group {
                continue;
            }
            let Some(ix) = self.groups.selected(group) else {
                continue;
            };
            let Some(tab) = self.tabs.get(ix) else {
                continue;
            };
            let Some(editor) = tab.editor() else { continue };
            let (path, language, text, version, tab_size) = match tab {
                Tab::Doc(_) | Tab::Linked(_) => {
                    let Some(doc) = self.model_index(ix).and_then(|i| self.tabs[i].doc()) else {
                        continue;
                    };
                    (
                        doc.path.as_deref(),
                        doc.language(),
                        &doc.text,
                        doc.version,
                        doc.indent.tab_size,
                    )
                }
                Tab::Virtual(doc) => (
                    None,
                    doc.language.as_str(),
                    &doc.text,
                    doc.version,
                    self.settings
                        .indentation(None, &doc.language)
                        .style
                        .tab_size,
                ),
                _ => continue,
            };
            let Some(options) = Options::read(&self.settings, path, language, tab_size) else {
                continue;
            };
            if let Some(index) = old.iter().position(|pane| {
                &pane.editor == editor
                    && pane.version == version
                    && pane.language == language
                    && pane.path.as_deref() == path
                    && pane.options == options
            }) {
                self.sticky.panes.push(old.swap_remove(index));
                continue;
            }
            self.sticky.next += 1;
            self.sticky.panes.push(Pane {
                session: self.sticky.next,
                editor: editor.clone(),
                focus: cx.focus_handle(),
                frame: Default::default(),
                source: Default::default(),
                outline: Default::default(),
                options,
                path: path.map(Path::to_owned),
                version,
                language: language.to_owned(),
                text: text.clone(),
                task: None,
                observing: false,
            });
        }
        for pane in old {
            if pane.observing
                && let Some(host) = &self.host
            {
                host.send(json!({"type":"dismissStickyOutline","session":pane.session}));
            }
        }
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
                let source=cx.background_spawn(async move { Source::parse(&text,&language,options) }).await;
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
                    self.sticky_goto(session, header.start, false, false, w, cx);
                }
                _ => {}
            }
        }
        cx.notify();
        Ok(())
    }

    pub(super) fn sticky_goto(
        &mut self,
        session: u64,
        line: usize,
        end: bool,
        fold: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.sticky.panes.iter().find(|p| p.session == session) else {
            return;
        };
        let Some(ix) = self
            .tabs
            .iter()
            .position(|tab| tab.editor() == Some(&pane.editor))
        else {
            return;
        };
        let Some(header) = pane
            .frame
            .borrow()
            .rows
            .iter()
            .find(|row| row.start == line)
            .cloned()
        else {
            return;
        };
        let revision = self
            .model_index(ix)
            .and_then(|i| self.tabs[i].doc())
            .map(|d| d.version)
            .or_else(|| match &self.tabs[ix] {
                Tab::Virtual(d) => Some(d.version),
                _ => None,
            });
        if revision != Some(pane.version) || !self.groups.visible(ix) {
            return;
        }
        let destination = if end { header.end } else { line };
        self.activate(ix, true, w, cx);
        let Some(editor) = self.tabs.get(self.active).and_then(Tab::editor).cloned() else {
            return;
        };
        let line = destination.min(editor.read(cx).text().lines_len().saturating_sub(1));
        let pos = Pos { line, character: 0 };
        self.set_selection(self.active, pos, pos, cx);
        editor.update(cx, |state, cx| {
            if fold {
                state.set_folded(line, true, cx);
            }
            let row = state.display_map().buffer_line_to_display_row(line);
            let height = state.line_height().unwrap_or(gpui::px(20.));
            let margin = (f32::from(state.input_bounds().size.height) * 0.4).max(0.);
            state.set_scroll_y_f64(
                -(row as f64 * f64::from(f32::from(height)) - f64::from(margin)).max(0.),
                cx,
            );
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
