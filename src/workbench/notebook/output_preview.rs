//! One output in a tab of its own, beside the notebook that it is from. A web
//! page has all of the tab.
use super::*;
use crate::{
    host::{Placement, notebook::Preview},
    workbench::{developer::tool, view::roles::Spoken},
};
use gpui::{Div, Role, div, px, rgb};
use preview::{Output, Part};
use renderer::Live;
use std::cell::LazyCell;

pub(in crate::workbench) const OPEN: &str = "notebook.cellOutput.openInOutputPreview";
/// Takes the place of the cell in the names of elements.
const ALONE: (u64, usize) = (u64::MAX, 0);
/// Long outputs are not cut here before this many lines.
const LINES: usize = 10_000;

impl Workbench {
    pub(in crate::workbench) fn output_tab(&self) -> Option<usize> {
        let is_it = |tab: &Tab| matches!(tab, Tab::Tool(page) if page.kind == tool::Kind::Output);
        self.tabs.iter().position(is_it)
    }

    /// The host sent an output for the tab.
    pub(super) fn preview_output(
        &mut self,
        ix: usize,
        part: Preview,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Tab::Notebook(book) = &self.tabs[ix] else {
            return;
        };
        let (id, budget) = (book.id.clone(), book.budget.clone());
        let load = cx.background_spawn(async move {
            let items = [part];
            let drawings = preview::drawings(&items, &budget);
            (items, drawings)
        });
        cx.spawn_in(w, async move |this, cx| {
            let (mut items, drawings) = load.await;
            let part = preview::parts(&mut items, drawings).pop();
            let _ = this.update_here(cx, |app, w, cx| app.show_output(&id, part, w, cx));
        })
        .detach();
    }

    fn show_output(
        &mut self,
        id: &str,
        part: Option<Part>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // There is one tab, for the output that was asked for last.
        for tab in &mut self.tabs {
            if let Tab::Notebook(book) = tab {
                book.preview = None;
            }
        }
        let Some(ix) = self.notebook_by_id(id) else {
            return;
        };
        if let Tab::Notebook(book) = &mut self.tabs[ix] {
            book.preview = part.map(Box::new);
            let part = book.preview.as_mut();
            let look = LazyCell::new(|| formulas::look(&self.settings, self.editor_zoom, cx));
            if let Some(event) = part.and_then(|part| part.load_formulas(id, &look)) {
                self.send(event);
            }
        }
        let is_new = self.tool_page(tool::Kind::Output).is_none();
        let ix = self.tool_tab(tool::Kind::Output, cx);
        if let Some(Tab::Tool(page)) = self.tabs.get_mut(ix) {
            page.selected = id.to_owned();
        }
        if is_new {
            let placement = Placement {
                column: Some(-2),
                ..Default::default()
            };
            self.place_tab(ix, placement, w, cx);
        } else {
            self.activate(ix, w, cx);
        }
        self.focus_tool(w, cx);
        cx.notify();
    }

    pub(in crate::workbench) fn output_preview_view(
        &self,
        tab: &tool::Tool,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = crate::theme::palette(cx);
        let area = div()
            .size_full()
            .min_h_0()
            .relative()
            .bg(rgb(colors.editor))
            .text_color(rgb(colors.text));
        let found = self.notebook_by_id(&tab.selected).map(|ix| &self.tabs[ix]);
        let Some((book, part)) = found.and_then(|tab| match tab {
            Tab::Notebook(book) => Some((book, book.preview.as_deref()?)),
            _ => None,
        }) else {
            let note = div().p(px(20.)).text_color(rgb(colors.dim));
            return area.child(note.child("The notebook of this output was closed."));
        };
        let id = book.id.clone();
        let sync = cx.processor(move |app, _: gpui::Bounds<gpui::Pixels>, w, cx| {
            app.sync_output_preview(&id, w, cx);
        });
        let sync = gpui::canvas(sync, |_, _, _, _| {}).absolute().size_0();
        let area = area.child(sync);
        if let Output::Page(page) = &part.output {
            match &page.live {
                Live::Shown(browser) => {
                    #[cfg(windows)]
                    let content = browser.panel.inset_element();
                    #[cfg(not(windows))]
                    let content = browser.panel.element();
                    return area.child(content);
                }
                Live::Waiting => return area,
                Live::Crowded | Live::Failed => {}
            }
        }
        let path = book.path.as_deref();
        let options = options::Options {
            text_lines: LINES,
            short_errors: false,
            wraps: true,
            ..self.settings.notebook(path, &book.view_type)
        };
        let editor = self.metrics(path, "");
        let face = outputs::Face {
            options: &options,
            printed: &self.settings.output_font(editor, cx),
            markup: &self.settings.markup_font(editor, cx),
            find: None,
            all: None,
            keys: None,
            width: width - 24.,
        };
        let output = outputs::still(part, ALONE, &face, cx);
        area.child(
            div()
                .id("output-preview")
                .named(Role::Group, tool::Kind::Output.title())
                .size_full()
                .overflow_y_scroll()
                .p(px(12.))
                .child(output),
        )
    }

    /// Open the web page of the tab, and tell it about new settings.
    fn sync_output_preview(&mut self, id: &str, w: &Window, cx: &mut Context<Self>) {
        let Some(ix) = self.notebook_by_id(id) else {
            return;
        };
        let Tab::Notebook(book) = &self.tabs[ix] else {
            return;
        };
        if book.disconnected || book.preview.is_none() {
            return;
        }
        let look = self.page_look(book, cx);
        let Tab::Notebook(book) = &mut self.tabs[ix] else {
            return;
        };
        let Some(page) = book.preview.as_mut().and_then(|part| part.page_mut()) else {
            return;
        };
        match &mut page.live {
            Live::Waiting => {
                let token = page.token().to_owned();
                self.change_pages(&renderer::alone(id), vec![(token, true)], look, w, cx);
            }
            Live::Shown(browser) => browser.follow(&look),
            Live::Crowded | Live::Failed => {}
        }
    }
}

#[cfg(feature = "smoke")]
impl Workbench {
    /// What the tab with an output shows, and how it is.
    pub fn output_preview(&self) -> Option<String> {
        let page = self.tool_page(tool::Kind::Output)?;
        let Tab::Notebook(book) = &self.tabs[self.notebook_by_id(&page.selected)?] else {
            return None;
        };
        Some(match &book.preview.as_ref()?.output {
            Output::Text(text) | Output::Error(_, text) => format!("text: {}", text.plain()),
            Output::Markdown(text) => {
                let (read, _) = book.preview.as_ref()?.formulas.counts();
                let read = if read > 0 { " with formulas" } else { "" };
                format!("markdown{read}: {}", text.text())
            }
            Output::Raster(raster) => format!("picture {}x{}", raster.width, raster.height),
            Output::Page(page) => {
                let live = matches!(page.live, Live::Shown(_));
                format!(
                    "page {} {}",
                    page.mime,
                    if live { "shown" } else { "waits" }
                )
            }
        })
    }
}
