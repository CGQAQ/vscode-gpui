//! Shows the place of a row in the editor while the list is open. Escape
//! brings back what was there before.
use super::*;
use gpui::AnyWindowHandle;

pub struct Place {
    tab: String,
    path: Option<PathBuf>,
    position: Option<linked::Position>,
    cells: Option<notebook::Before>,
    /// Tabs that only the list opened.
    opened: Vec<String>,
}

#[derive(Default)]
pub struct State {
    place: Option<Place>,
    returning: bool,
    next: Option<Task<()>>,
    pub window: Option<AnyWindowHandle>,
}

impl State {
    /// What the editors show now is not where the user went.
    pub fn active(&self) -> bool {
        self.place.is_some() || self.returning
    }

    pub fn take(&mut self) -> Option<Place> {
        self.next = None;
        self.place.take()
    }

    pub fn put_back(&mut self, place: Option<Place>) {
        self.place = place;
    }

    #[cfg(feature = "smoke")]
    pub fn opened(&self) -> usize {
        self.place.as_ref().map_or(0, |place| place.opened.len())
    }
}

/// What the selected row stands for.
enum Target {
    Here(Pos, Pos),
    /// An entry in the outline of a notebook.
    Cell(String, host::Symbol),
    File(text::Place),
}

impl Workbench {
    /// Keep in mind which control had the keyboard, for the commands that
    /// need it and for their shortcuts.
    pub(super) fn remember_focus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.parts.previous = w.focused(cx).map(|focus| focus.downgrade());
        self.quick.preview.window = Some(w.window_handle());
        self.remember_palette_focus(w, cx);
    }

    fn target_of_choice(&self, cx: &App) -> Option<Target> {
        let choice = self.choices.get(self.selected)?;
        match &self.picker {
            Some(Picker::DocumentSymbols {
                panel: None,
                items: Some(items),
                path,
                book,
                ..
            }) => {
                // The first symbol of a new list is no reason to scroll.
                let text = self.query.read(cx).value();
                let asked = self.selected > 0 || !self.quick_term(&text).is_empty();
                let symbol = items.get(choice.index)?;
                if let Some(book) = book {
                    return asked.then(|| Target::Cell(book.clone(), symbol.clone()));
                }
                (asked && self.active_key() == Some(path))
                    .then_some(Target::Here(symbol.start, symbol.end))
            }
            Some(Picker::Line) => match self.quick.rows.get(choice.index)? {
                Row::Line(at) => Some(Target::Here(*at, *at)),
                _ => None,
            },
            Some(Picker::Match(_)) => {
                let (start, end) = self.match_place(choice.index, cx)?;
                Some(Target::Here(start, end))
            }
            Some(Picker::Text) => match self.quick.rows.get(choice.index)? {
                Row::Hit(hit) => Some(Target::File(hit.clone())),
                _ => None,
            },
            _ => None,
        }
    }

    pub(in crate::workbench) fn preview_choice(&mut self, cx: &mut Context<Self>) {
        match self.target_of_choice(cx) {
            Some(Target::Here(start, end)) => {
                self.begin_preview(cx);
                self.point_in_editor(self.active, start, end, cx);
            }
            Some(Target::Cell(book, symbol)) => {
                self.begin_preview(cx);
                self.point_at_entry(&book, &symbol, cx);
            }
            Some(Target::File(hit)) => {
                // Holding an arrow key does not open every file on the way.
                let Some(window) = self.quick.preview.window else {
                    return;
                };
                self.quick.preview.next = Some(cx.spawn(async move |this, cx| {
                    let delay = Duration::from_millis(60);
                    cx.background_executor().timer(delay).await;
                    let _ = window.update(cx, |_, w, cx| {
                        this.update(cx, |app, cx| app.preview_file_hit(&hit, w, cx))
                    });
                }));
            }
            None => self.quick.preview.next = None,
        }
    }

    fn begin_preview(&mut self, cx: &App) {
        if self.quick.preview.place.is_some() {
            return;
        }
        let tab = self.tabs.get(self.active);
        let editor = tab.and_then(Tab::editor);
        self.quick.preview.place = Some(Place {
            tab: tab.map(Tab::tab_id).unwrap_or_default(),
            path: tab.and_then(Tab::reopens).map(Path::to_owned),
            position: editor.map(|editor| linked::Position::capture(editor.read(cx))),
            cells: self.book_place(),
            opened: vec![],
        });
    }

    fn preview_file_hit(&mut self, hit: &text::Place, w: &mut Window, cx: &mut Context<Self>) {
        let current = self.choices.get(self.selected);
        let row = current.and_then(|choice| self.quick.rows.get(choice.index));
        if !matches!(self.picker, Some(Picker::Text)) || row != Some(&Row::Hit(hit.clone())) {
            return;
        }
        if self.is_away(&hit.path) {
            let (limit, hit) = (self.most_bytes(&hit.path), hit.clone());
            self.loads_then(&hit.path.clone(), limit, w, cx, move |app, w, cx| {
                app.preview_file_hit(&hit, w, cx);
            });
            return;
        }
        self.begin_preview(cx);
        self.show_unkept(&hit.path, w, cx);
        match &hit.goal {
            Some(goal) => drop(self.go_in_notebook(self.active, goal, false, w, cx)),
            None => self.point_in_editor(self.active, hit.start, hit.end, cx),
        }
    }

    /// Open a file that goes away again unless it is chosen.
    pub(super) fn show_unkept(
        &mut self,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.begin_preview(cx);
        let before: Vec<_> = self.tabs.iter().map(Tab::tab_id).collect();
        let placement = host::Placement {
            preview: Some(true),
            preserve_focus: true,
            ..Default::default()
        };
        let opened = self.open_file_as(path, None, false, placement, w, cx);
        let ids = self.tabs.iter().map(Tab::tab_id);
        let added: Vec<_> = ids.filter(|id| !before.contains(id)).collect();
        if let Some(place) = &mut self.quick.preview.place {
            place.opened.extend(added);
        }
        opened.is_some()
    }

    fn point_in_editor(&mut self, ix: usize, start: Pos, end: Pos, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(ix) else {
            return;
        };
        if matches!(tab, Tab::Custom(_)) {
            self.reveal_custom(ix, (start, end), true, cx);
            return;
        }
        let Some(editor) = tab.editor().cloned() else {
            return;
        };
        if let Some(doc) = self.text_of(ix) {
            let lines = start.line..end.line.max(start.line) + 1;
            let (id, version) = (editor.entity_id(), doc.version);
            self.found.marks.point_at(id, version, lines);
        }
        Self::reveal_editor(&editor, start, end, 2, cx);
        cx.notify();
    }

    /// Forget the previews, but not the tab that was chosen.
    pub(in crate::workbench) fn settle_preview(
        &mut self,
        chosen: Option<&Path>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.found.marks.point_away();
        self.point_away_from_cells();
        let Some(place) = self.quick.preview.take() else {
            return;
        };
        let extra = |tab: &Tab| place.opened.contains(&tab.tab_id()) && tab.reopens() != chosen;
        let ids: Vec<_> = (self.tabs.iter())
            .filter(|tab| extra(tab))
            .map(Tab::tab_id)
            .collect();
        if !ids.is_empty() {
            self.quick.preview.returning = true;
            self.close_tabs(&ids, true, w, cx);
            self.quick.preview.returning = false;
        }
    }

    pub(super) fn return_to(&mut self, place: Place, w: &mut Window, cx: &mut Context<Self>) {
        self.quick.preview.returning = true;
        self.found.marks.point_away();
        if let Some(cells) = &place.cells {
            self.return_to_book(cells);
        }
        let back = self.tabs.iter().position(|tab| tab.tab_id() == place.tab);
        let again = back.is_none();
        if let Some(ix) = back {
            if ix != self.active {
                self.activate(ix, w, cx);
            }
        } else if let Some(path) = &place.path {
            // The preview took the place of the tab. It only holds one file.
            let placement = host::Placement {
                preview: Some(true),
                ..Default::default()
            };
            self.open_file_as(path, None, false, placement, w, cx);
        }
        let ids: Vec<_> = (place.opened.iter())
            .filter(|id| self.tabs.iter().any(|tab| tab.tab_id() == **id))
            .cloned()
            .collect();
        if !ids.is_empty() {
            self.close_tabs(&ids, true, w, cx);
        }
        let tab = self.tabs.get(self.active);
        let same = tab.is_some_and(|tab| match again {
            true => tab.reopens() == place.path.as_deref(),
            false => tab.tab_id() == place.tab,
        });
        let editor = tab.and_then(Tab::editor).filter(|_| same).cloned();
        if let Some((editor, position)) = editor.zip(place.position) {
            if again {
                // A new editor can scroll once it has a size.
                w.on_next_frame(move |_, cx| {
                    editor.update(cx, |state, cx| position.restore(state, cx));
                });
            } else {
                editor.update(cx, |state, cx| position.restore(state, cx));
            }
        }
        self.quick.preview.returning = false;
        cx.notify();
    }
}
