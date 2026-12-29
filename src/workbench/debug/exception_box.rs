//! The box below the line where an exception stopped the program. Every
//! editor with that line has it, until it is closed or the program goes on.
use super::*;
use gpui::{Bounds, EntityId, FocusHandle, Pixels, Point};
use links::Links;
use std::cell::{Cell, RefCell};

pub(crate) const CLOSE: &str = "editor.debug.action.closeExceptionWidget";
/// These work while there is a box.
pub(crate) const KEYS: [(&str, &str); 1] = [(CLOSE, "escape")];
/// The box and the text around it.
pub(crate) const CONTEXT: &str = "Exception";

#[derive(Clone, Debug, PartialEq)]
enum Source {
    File(PathBuf),
    /// The program made it.
    Virtual(String),
}

pub(in crate::workbench) struct ExceptionBox {
    source: Source,
    pub line: usize,
    pub title: String,
    pub description: Option<String>,
    pub trace: Option<SharedString>,
    pub links: Rc<Links>,
    pub focus: FocusHandle,
    /// It takes the keyboard once it is on the screen.
    pub takes_focus: Rc<Cell<bool>>,
    pub reveal: Rc<Cell<bool>>,
    /// Where it is, for each editor.
    areas: Areas,
    /// How many rows it needs in each editor. That depends on their widths.
    pub rows: Rows,
}

pub(in crate::workbench) type Areas = Rc<RefCell<HashMap<EntityId, Bounds<Pixels>>>>;
pub(in crate::workbench) type Rows = Rc<RefCell<HashMap<EntityId, usize>>>;

fn title(info: &host::debug::ExceptionInfo) -> String {
    match &info.exception_id {
        Some(id) => phrase(&format!("Exception has occurred: {id}")).into_owned(),
        None => say("Exception has occurred.").into(),
    }
}

impl ExceptionBox {
    /// All of it as text.
    pub(in crate::workbench) fn text(&self) -> String {
        let trace = self.trace.as_ref().map(SharedString::as_str);
        let parts = [
            Some(self.title.as_str()),
            self.description.as_deref(),
            trace,
        ];
        parts.into_iter().flatten().collect::<Vec<_>>().join("\n")
    }

    /// A guess until it was drawn.
    fn guess(&self) -> usize {
        self.text().lines().count() + 2
    }

    pub(in crate::workbench) fn areas(&self) -> Areas {
        self.areas.clone()
    }
}

impl Debugger {
    /// The frame that threw, if it is the one that the user looks at. Frames
    /// without a source and those that do not matter come before it.
    fn thrower(&self) -> Option<&Frame> {
        let mut frames = self.frames.iter();
        frames
            .find(|frame| !frame.skip && (frame.uri.is_some() || frame.path.is_some()))
            .filter(|frame| Some(frame.id) == self.selected)
    }
}

impl Workbench {
    /// The box belongs to one stop and to the frame that threw.
    pub(super) fn show_exception(&mut self, cx: &mut Context<Self>) {
        self.debug.exception_box = None;
        cx.notify();
        if self.debug.status != Status::Paused || self.debug.exception_pending {
            return;
        }
        let (Some(info), Some(frame)) = (&self.debug.exception_info, self.debug.thrower()) else {
            return;
        };
        let source = match (&frame.uri, &frame.path) {
            (Some(uri), _) => Source::Virtual(uri.clone()),
            (None, Some(path)) => Source::File(path.clone()),
            (None, None) => return,
        };
        let trace = info.details.first().and_then(|d| d.stack_trace.clone());
        let (links, _) = self.debug_links(trace.as_deref().unwrap_or_default());
        self.debug.exception_box = Some(ExceptionBox {
            source,
            line: frame.line.saturating_sub(1),
            title: title(info),
            description: info.description.clone(),
            trace: trace.map(Into::into),
            links: Rc::new(links),
            focus: cx.focus_handle(),
            takes_focus: Rc::new(Cell::new(self.stop_takes_focus())),
            reveal: Rc::new(Cell::new(true)),
            areas: Rc::default(),
            rows: Rc::default(),
        });
    }

    /// Files that the trace names are known by now.
    pub(super) fn link_exception(&mut self) {
        let shown = self.debug.exception_box.as_ref();
        if let Some(trace) = shown.and_then(|shown| shown.trace.clone()) {
            let (links, _) = self.debug_links(&trace);
            if let Some(shown) = &mut self.debug.exception_box {
                shown.links = Rc::new(links);
            }
        }
    }

    /// The box, if this editor has its line.
    pub(in crate::workbench) fn exception_in(
        &self,
        editor: &Entity<EditorState>,
    ) -> Option<&ExceptionBox> {
        let shown = self.debug.exception_box.as_ref()?;
        let tab = self.tabs.iter().find(|tab| tab.editor() == Some(editor));
        let is_here = match (&shown.source, tab) {
            (Source::Virtual(uri), Some(Tab::Virtual(doc))) => &doc.uri == uri,
            (Source::File(path), Some(tab @ (Tab::Doc(_) | Tab::Linked(_)))) => {
                tab.path() == Some(path)
            }
            (Source::File(path), None) => {
                let doc = self.cell_behind(editor.entity_id());
                doc.is_some_and(|doc| doc.source() == Some(path))
            }
            _ => false,
        };
        is_here.then_some(shown)
    }

    /// The line above the box, and how many rows it takes.
    pub(in crate::workbench) fn exception_rows(
        &self,
        editor: &Entity<EditorState>,
    ) -> Option<(usize, usize)> {
        let shown = self.exception_in(editor)?;
        let rows = shown.rows.borrow().get(&editor.entity_id()).copied();
        Some((shown.line, rows.unwrap_or_else(|| shown.guess())))
    }

    /// Clicks on the box are not for the text and the margin under it.
    pub(in crate::workbench) fn is_on_exception(&self, at: Point<Pixels>) -> bool {
        let shown = self.debug.exception_box.as_ref();
        shown.is_some_and(|shown| shown.areas.borrow().values().any(|area| area.contains(&at)))
    }

    pub(in crate::workbench) fn exception_context(
        &self,
    ) -> impl Iterator<Item = (&'static str, bool)> {
        [("exceptionWidgetVisible", self.debug.exception_box.is_some())].into_iter()
    }

    pub(in crate::workbench) fn close_exception(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shown) = self.debug.exception_box.take() else {
            return;
        };
        if shown.focus.contains_focused(window, cx) {
            self.focus_editor(window, cx);
        }
        cx.notify();
    }

    pub(in crate::workbench) fn copy_exception(&mut self, cx: &mut Context<Self>) {
        if let Some(shown) = &self.debug.exception_box {
            self.copy_text(shown.text(), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(id: i64, path: Option<&str>, skip: bool) -> Frame {
        serde_json::from_value(json!({
            "id":id, "name":"f", "path":path, "line":1, "column":1, "skip":skip
        }))
        .unwrap()
    }

    #[test]
    fn the_box_is_at_the_first_frame_with_a_source_that_matters() {
        let mut debug = Debugger {
            frames: vec![
                frame(1, None, false),
                frame(2, Some("lib.js"), true),
                frame(3, Some("main.js"), false),
                frame(4, Some("start.js"), false),
            ],
            selected: Some(3),
            ..Default::default()
        };
        assert_eq!(debug.thrower().map(|frame| frame.id), Some(3));
        debug.selected = Some(4);
        assert!(debug.thrower().is_none());
    }

    #[test]
    fn a_title_names_the_exception_if_the_debugger_does() {
        let mut info: host::debug::ExceptionInfo = serde_json::from_value(json!({
            "exceptionId":"TypeError", "details":[], "truncated":false
        }))
        .unwrap();
        assert_eq!(title(&info), "Exception has occurred: TypeError");
        info.exception_id = None;
        assert_eq!(title(&info), "Exception has occurred.");
    }
}
