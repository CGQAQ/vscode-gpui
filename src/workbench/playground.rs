//! The editor playground: a page with pieces of code to practice on. Its tab
//! is a text editor for one of them. The others wait in it, and take its
//! place when somebody goes there. Nothing of it is saved.
use super::*;
use gpui::{App, FocusHandle, ScrollHandle, px};
use std::{cell::Cell, rc::Rc};
use virtual_editor::{NATIVE, ProviderTab};

mod texts;
pub(super) use texts::{SECTIONS, Section, words};

pub(super) const OPEN: &str = "workbench.action.showInteractivePlayground";
pub(super) const UP: &str = "workbench.action.interactivePlayground.arrowUp";
pub(super) const DOWN: &str = "workbench.action.interactivePlayground.arrowDown";
pub(super) const PAGE_UP: &str = "workbench.action.interactivePlayground.pageUp";
pub(super) const PAGE_DOWN: &str = "workbench.action.interactivePlayground.pageDown";
/// The key context of the page while no text on it has the keyboard.
pub(crate) const CONTEXT: &str = "Playground";
pub(super) const TITLE: &str = "Editor Playground";
/// Languages know the pieces of code by addresses that start like this.
const PLACE: &str = "walkThroughSnippet:/playground/";

/// The commands for keys that a text needs itself.
pub(crate) fn scrolls(id: &str) -> bool {
    matches!(id, UP | DOWN | PAGE_UP | PAGE_DOWN)
}

pub(super) fn handles(id: &str) -> bool {
    id == OPEN || scrolls(id)
}

/// Whether this is the address of a piece of code of the page.
pub(super) fn is_piece(key: &Path) -> bool {
    key.to_str().is_some_and(|key| key.starts_with(PLACE))
}

fn address(section: &Section) -> String {
    format!("{PLACE}{}", section.name)
}

/// What the tab has beside the piece of code that it is an editor for.
pub(super) struct Page {
    pub current: usize,
    /// In the order of the page. The current one is not here.
    waiting: Vec<Option<ProviderTab>>,
    pub focus: FocusHandle,
    pub scroll: ScrollHandle,
    /// The keyboard was in a text last, and not on the page around it.
    pub in_text: Rc<Cell<bool>>,
    /// Which text had the cursor when the page was drawn, and where.
    pub cursor: Rc<Cell<Option<(gpui::EntityId, usize)>>>,
}

/// How far the page moves down with a key.
fn distance(id: &str, font: f32, view: f32) -> f32 {
    match id {
        UP => -3. * font,
        DOWN => 3. * font,
        PAGE_UP => -view,
        _ => view,
    }
}

impl ProviderTab {
    /// What the page says about one of its pieces of code.
    fn piece_title(&self, editor: &Entity<EditorState>) -> Option<&'static str> {
        let found = |n: &usize| self.piece(*n).is_some_and(|piece| piece.editor == *editor);
        let n = (0..SECTIONS.len()).find(found)?;
        Some(SECTIONS[n].title)
    }

    /// The pieces of code that wait in this tab.
    pub(super) fn waiting(&self) -> impl Iterator<Item = &ProviderTab> {
        let page = self.page.iter();
        page.flat_map(|page| page.waiting.iter().flatten())
    }

    /// Do something with this tab and with what waits in it.
    pub(super) fn each_piece(&mut self, mut run: impl FnMut(&mut ProviderTab)) {
        let page = self.page.iter_mut();
        page.flat_map(|page| page.waiting.iter_mut().flatten())
            .for_each(&mut run);
        run(self);
    }

    pub(super) fn piece(&self, n: usize) -> Option<&ProviderTab> {
        let page = self.page.as_ref()?;
        match n == page.current {
            true => Some(self),
            false => page.waiting.get(n)?.as_ref(),
        }
    }
}

impl Workbench {
    fn playground(&self) -> Option<(usize, &ProviderTab, &Page)> {
        let mut tabs = self.tabs.iter().enumerate();
        tabs.find_map(|(ix, tab)| match tab {
            Tab::Virtual(doc) => Some((ix, doc.as_ref(), doc.page.as_deref()?)),
            _ => None,
        })
    }

    fn playground_mut(&mut self) -> Option<&mut ProviderTab> {
        self.tabs.iter_mut().find_map(|tab| match tab {
            Tab::Virtual(doc) if doc.page.is_some() => Some(doc.as_mut()),
            _ => None,
        })
    }

    /// The name of an editor on the page for a screen reader.
    pub(super) fn piece_words(&self, editor: &Entity<EditorState>) -> Option<String> {
        let (_, doc, _) = self.playground()?;
        let title = doc.piece_title(editor)?;
        Some(format!("{TITLE}, {title}"))
    }

    /// Whether an editor has a piece of code. It is as high as its text.
    pub(super) fn in_playground(&self, editor: &Entity<EditorState>) -> bool {
        self.playground().is_some_and(|(_, doc, _)| {
            doc.editor == *editor || doc.waiting().any(|piece| piece.editor == *editor)
        })
    }

    pub(super) fn playground_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if id == OPEN {
            return self.open_playground(w, cx);
        }
        let Some((_, doc, page)) = self.playground() else {
            return;
        };
        let font = self.metrics(None, &doc.language).font;
        let view = page.scroll.bounds().size.height;
        let mut offset = page.scroll.offset();
        let to = offset.y - px(distance(id, font, view.into()));
        offset.y = to.clamp(-page.scroll.max_offset().y, px(0.));
        page.scroll.set_offset(offset);
        cx.notify();
    }

    fn open_playground(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ix = match self.playground() {
            Some((ix, ..)) => ix,
            None => {
                let pieces = SECTIONS.iter().map(|section| {
                    let piece = self.new_piece(section, w, cx);
                    Some(piece)
                });
                let mut waiting: Vec<_> = pieces.collect();
                let Some(mut first) = waiting[0].take() else {
                    return;
                };
                first.page = Some(Box::new(Page {
                    current: 0,
                    waiting,
                    focus: cx.focus_handle().tab_stop(true),
                    scroll: ScrollHandle::new(),
                    in_text: Default::default(),
                    cursor: Default::default(),
                }));
                self.tabs.push(Tab::Virtual(Box::new(first)));
                self.tabs.len() - 1
            }
        };
        self.activate(ix, w, cx);
        self.tell_pieces();
        cx.notify();
    }

    fn new_piece(
        &mut self,
        section: &Section,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> ProviderTab {
        let (language, text) = (section.language, SharedString::from(section.code));
        let editor = self.new_text_editor(text.clone(), language, w, cx);
        let saved = document::FileContents {
            text,
            ..Default::default()
        };
        let mut document = self.new_text(None, TITLE.into(), language, saved, editor, w, cx);
        document.mode = Some(language.into());
        let label = host::VirtualLabel {
            model: NATIVE,
            uri: address(section),
            title: TITLE.into(),
            resource_label: Some(TITLE.into()),
            description: None,
        };
        let mut piece = ProviderTab::new(label, 1, document);
        piece.writable = true;
        piece
    }

    /// Let languages work in the pieces of code. They may start later than
    /// the page opens.
    pub(super) fn tell_pieces(&self) {
        let Some((_, doc, _)) = self.playground() else {
            return;
        };
        let new = (doc.waiting().chain([doc])).filter(|piece| piece.model == NATIVE);
        let texts: Vec<_> = new
            .map(|piece| {
                json!({"uri":piece.uri, "text":piece.text.as_ref(), "languageId":piece.language})
            })
            .collect();
        if !texts.is_empty() {
            self.send(json!({"type":"playground", "texts":texts}));
        }
    }

    /// Languages know these now.
    pub(super) fn pieces_known(
        &mut self,
        texts: Vec<host::PlaygroundText>,
        cx: &mut Context<Self>,
    ) {
        let mut events = vec![];
        let mut editors = vec![];
        let Some(doc) = self.playground_mut() else {
            return;
        };
        doc.each_piece(|piece| {
            let known = texts.iter().find(|known| known.uri == piece.uri);
            let Some(known) = known.filter(|_| piece.model == NATIVE) else {
                return;
            };
            piece.model = known.model;
            piece.version = known.version;
            piece.address = Some(known.uri.clone().into());
            // Somebody typed in the meantime.
            if piece.text.as_ref() != known.text {
                piece.version += 1;
                events.push(piece.change_event(&[], None));
            }
            events.push(json!({"type":"editorOptions", "path":piece.uri, "version":piece.version, "indentation":piece.indent}));
            editors.push(piece.editor.clone());
        });
        for event in events {
            self.send(event);
        }
        self.sync_tabs();
        if let Some((ix, ..)) = self.playground() {
            self.send_selection(ix);
        }
        for editor in editors {
            editor.update(cx, |state, cx| state.refresh(cx));
        }
        cx.notify();
    }

    /// The extension host ended. The page stays.
    pub(super) fn forget_pieces(&mut self) {
        if let Some(doc) = self.playground_mut() {
            doc.each_piece(|piece| {
                piece.model = NATIVE;
                piece.address = None;
            });
        }
    }

    /// The tab becomes an editor for another piece of code.
    pub(super) fn take_piece(&mut self, n: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some((ix, _, page)) = self.playground() else {
            return;
        };
        page.in_text.set(true);
        let goal = self.tabs[ix].tab_id();
        if let Some(doc) = self.playground_mut()
            && let Some(page) = &mut doc.page
            && let Some(mut next) = page.waiting.get_mut(n).and_then(Option::take)
        {
            next.page = doc.page.take();
            std::mem::swap(doc, &mut next);
            if let Some(page) = &mut doc.page {
                let old = std::mem::replace(&mut page.current, n);
                page.waiting[old] = Some(next);
            }
            self.cursor_goals.remove(&goal);
        }
        self.activate(ix, w, cx);
        self.send_selection(ix);
        cx.notify();
    }

    /// The page has the keyboard until somebody goes into a text.
    pub(super) fn focus_playground(&self, w: &mut Window, cx: &mut App) -> bool {
        let page = self.playground().filter(|(ix, ..)| *ix == self.active);
        let Some((_, _, page)) = page.filter(|(_, _, page)| !page.in_text.get()) else {
            return false;
        };
        w.focus(&page.focus, cx);
        true
    }

    pub(super) fn playground_context(
        &self,
        w: &Window,
        cx: &App,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let page = self.playground();
        let has_keys = page.is_some_and(|(_, _, page)| page.focus.contains_focused(w, cx));
        [("interactivePlaygroundFocus", has_keys)].into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_move_the_page_by_lines_or_by_all_that_is_visible() {
        assert_eq!(distance(DOWN, 14., 600.), 42.);
        assert_eq!(distance(UP, 14., 600.), -42.);
        assert_eq!(distance(PAGE_DOWN, 14., 600.), 600.);
        assert_eq!(distance(PAGE_UP, 14., 600.), -600.);
    }

    #[test]
    fn a_piece_of_code_is_known_by_its_address() {
        for section in SECTIONS {
            assert!(is_piece(Path::new(&address(section))));
        }
        for other in [
            "walkThroughSnippet:/other",
            "C:/playground/a.js",
            "untitled:Untitled-1",
        ] {
            assert!(!is_piece(Path::new(other)), "{other}");
        }
    }
}
