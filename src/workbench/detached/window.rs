use super::*;
use gpui::{WeakEntity, div, rgb};
use gpui_kit::component::{
    Sizable,
    input::{Editor, MoveDown, MoveUp, RopeExt, Search},
};

/// One editor in a separate window.
pub(in crate::workbench) struct EditorWindow {
    pub(super) owner: WeakEntity<Workbench>,
    pub(super) id: u64,
    pub(super) input: Option<Entity<EditorState>>,
    readonly: bool,
    language: String,
    indent: Option<document::indentation::Indent>,
    brackets: Option<Entity<brackets::Brackets>>,
    lookalikes: Option<Entity<lookalikes::Marks>>,
    has_controls: bool,
    /// The changed lines.
    marks: Option<(std::rc::Rc<[scm_gutter::Mark]>, scm_gutter::Look)>,
    /// The next hover comes from a command.
    pub(super) by_key: std::rc::Rc<std::cell::Cell<bool>>,
    guides: Option<guides::Guides>,
    metrics: typography::Metrics,
    font: gpui::Font,
    /// Set if the wheel can change the text size.
    wheel: Option<std::rc::Rc<std::cell::Cell<f32>>>,
    space: Option<scrolling::Space>,
    lines: Option<view::lines::Lines>,
    folds: folding::Source,
    cursor: Option<view::cursor_layer::Shape>,
    blink: view::cursor_layer::Blink,
    trips: view::cursor_layer::Trips,
    /// How the mouse works, and how selections look.
    selecting: Option<(view::pointer::Mouse, view::selection_layer::Style)>,
    copying: Option<clipboard::Rules>,
    pub(super) pointer: view::pointer::Pointer,
    echoes: view::selection_layer::Echoes,
    find: Option<finder::Rules>,
    finder: Option<Entity<finder::Finder>>,
    /// The rows above the text that the find widget lies over.
    room: usize,
    turns: scrolling::Wheel,
    motion: scrolling::Motion,
    path: Option<PathBuf>,
}

impl EditorWindow {
    pub(super) fn new(
        owner: WeakEntity<Workbench>,
        id: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(entity) = owner.upgrade() {
            cx.observe_here(&entity, w, |view, entity, w, cx| {
                if view.input.is_some() {
                    entity.update(cx, |app, cx| view.refresh(app, w, cx));
                }
            })
            .detach();
        }
        cx.observe_global::<theme::Active>(|_, cx| cx.notify())
            .detach();
        Self {
            owner,
            id,
            input: None,
            readonly: false,
            language: String::new(),
            indent: None,
            brackets: None,
            lookalikes: None,
            has_controls: false,
            marks: None,
            by_key: Default::default(),
            guides: None,
            metrics: typography::Metrics {
                font: 13.,
                height: 20.,
            },
            font: gpui::font(fonts::mono(cx)),
            wheel: None,
            space: None,
            lines: None,
            folds: Default::default(),
            cursor: None,
            blink: Default::default(),
            trips: Default::default(),
            selecting: None,
            copying: None,
            pointer: Default::default(),
            echoes: Default::default(),
            find: None,
            finder: None,
            room: 0,
            turns: Default::default(),
            motion: Default::default(),
            path: None,
        }
    }

    pub(super) fn attach(
        &mut self,
        doc: &Document,
        app: &Workbench,
        pos: Position,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<EditorState> {
        let input = cx.new(|cx| {
            let mut state = EditorState::new(w, cx)
                .language(doc.highlighter())
                .indent_guides(false)
                .auto_close(false)
                .searchable(false)
                .tab_size(doc.indent.editor())
                .default_value(doc.text.clone());
            pos.restore(&mut state, cx);
            state
        });
        self.input = Some(input.clone());
        self.metrics = app.metrics(doc.path.as_deref(), doc.language());
        self.font = (app.settings).editor_font(doc.path.as_deref(), doc.language(), cx);
        self.language = doc.language().to_owned();
        self.indent = Some(doc.indent);
        self.title(doc);
        let lines = (app.settings).lines(doc.path.as_deref(), doc.language(), self.readonly);
        input.update(cx, |state, cx| state.set_folding(lines.folding, w, cx));
        self.lines = Some(lines);
        w.focus(&input.focus_handle(cx), cx);
        cx.notify();
        input
    }

    fn name(&self) -> String {
        let name = self.path.as_deref().and_then(Path::file_name);
        name.map_or("Untitled".into(), |name| {
            name.to_string_lossy().into_owned()
        })
    }

    fn title(&mut self, doc: &Document) {
        self.path.clone_from(&doc.path);
        self.readonly = doc.readonly.is_some();
    }

    fn refresh(&mut self, app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>) {
        let Some(link) = app.detached.get(self.id) else {
            return;
        };
        let Some(ix) = app
            .editor_index(&link.source)
            .filter(|_| link.revision == app.folder_changes.revision)
        else {
            return;
        };
        let doc = app.tabs[ix].doc().unwrap();
        if self.path != doc.path || self.readonly != doc.readonly.is_some() {
            self.title(doc);
            w.refresh();
        }
        let (path, language) = (doc.path.as_deref(), doc.language());
        let metrics = app.metrics(path, language);
        if self.metrics != metrics {
            self.metrics = metrics;
            w.refresh();
        }
        let font = app.settings.editor_font(path, language, cx);
        if self.font != font {
            self.font = font;
            w.refresh();
        }
        let wheel = app.settings.at(path, "editor.mouseWheelZoom", language) == true;
        if self.wheel.is_some() != wheel {
            self.wheel = wheel.then(Default::default);
            w.refresh();
        }
        let space = Some(app.settings.space(path, language).wrapping(doc.wraps));
        let turns = app.settings.editor_wheel(path, language);
        if self.space != space || self.turns != turns {
            self.space = space;
            self.turns = turns;
            w.refresh();
        }
        let lines = Some(app.settings.lines(path, language, self.readonly));
        let changed_lines = self.lines != lines;
        self.lines = lines;
        let cursor = Some(app.cursor_shape(path, language, Some(doc.cursor_style)));
        if self.cursor != cursor {
            self.cursor = cursor;
            w.refresh();
        }
        let selecting = Some((
            app.settings.mouse(path, language, doc.indent.tab_size),
            app.settings.selection_style(path, language),
        ));
        if self.selecting != selecting {
            self.selecting = selecting;
            w.refresh();
        }
        let find = finder::Rules::read(&app.settings, path, language, metrics.height);
        if self.find.as_ref() != Some(&find) {
            if let Some(finder) = &self.finder {
                let find = find.clone();
                finder.update(cx, |finder, cx| finder.sync(&link.input, find, cx));
            }
            self.find = Some(find);
        }
        let copying = app.clipboard(path, language, doc.indent.tab_size);
        if self.copying != Some(copying) {
            self.copying = Some(copying);
            w.refresh();
        }
        let guides = Some(app.guides(path, language, Some(doc.indent)));
        if self.guides != guides {
            self.guides = guides;
            w.refresh();
        }
        let setup = app.bracket_setup(path, language, doc.indent.editor().tab_size);
        let letters = app.lookalikes_setup(path, language);
        let (path, language) = (path.map(Path::to_owned), language.to_owned());
        let input = link.input.clone();
        self.folds = app.fold_source(&input, cx);
        self.brackets = Some(app.configure_brackets(&input, setup, cx));
        self.lookalikes = Some(app.lookalikes_of(&input, letters, cx));
        app.show_control_letters(&input, path.as_deref(), &language, &self.owner, cx);
        let has_controls = app.control_letters.is_shown(input.entity_id());
        if std::mem::replace(&mut self.has_controls, has_controls) != has_controls {
            w.refresh();
        }
        // A click has nowhere to open the older lines here.
        let marks = app.gutters.beside(&input).map(|(marks, mut look)| {
            look.opens = false;
            (marks, look)
        });
        if self.marks != marks {
            self.marks = marks;
            w.refresh();
        }
        let (Some(link), Some(doc)) = (app.detached.get(self.id), app.tabs[ix].doc()) else {
            return;
        };
        if changed_lines && let Some(lines) = lines {
            link.input
                .update(cx, |state, cx| state.set_folding(lines.folding, w, cx));
            w.refresh();
        }
        if self.language != doc.language() || self.indent != Some(doc.indent) {
            link.input.update(cx, |state, cx| {
                state.set_highlighter(doc.highlighter().to_owned(), cx);
                state.set_tab_size(doc.indent.editor(), cx);
            });
            self.language = doc.language().to_owned();
            self.indent = Some(doc.indent);
        }
        if link.shared == doc.text || link.source.read(cx).is_composing() {
            return;
        }
        let state = link.input.read(cx);
        // External changes (formatter, reload, undo in the main window)
        // replace only a clean projection, never an in-flight edit.
        match reconcile(
            &link.shared,
            &doc.text,
            &state.value(),
            state.is_composing(),
        ) {
            Sync::Equal => {}
            Sync::ToWindow => {
                // The main editor may currently belong to a different split.
                // Transform this window's cursors through the incoming edit.
                let edits = doc.latest_edits(&link.shared);
                let ranges = edits.follow(&state.selections());
                let keep = tracked::Keep::Top;
                tracked::apply(&link.input, &edits, &doc.text, ranges, keep, w, cx);
            }
            _ => return,
        }
        let text = doc.text.clone();
        app.detached.get_mut(self.id).unwrap().shared = text;
    }

    pub(super) fn focus(&self, w: &mut Window, cx: &mut gpui::App) {
        if let Some(input) = &self.input {
            w.focus(&input.focus_handle(cx), cx);
        }
    }

    /// Find in this window, which has a widget of its own.
    fn find(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        use finder::{Finder, Outcome};
        let (Some(input), Some(rules)) = (self.input.clone(), self.find.clone()) else {
            return false;
        };
        let finder = self.finder.get_or_insert_with(|| {
            let finder = cx.new(|cx| Finder::new(&input, rules.clone(), w, cx));
            cx.observe(&finder, |_, _, cx| cx.notify()).detach();
            finder
        });
        let finder = finder.clone();
        let outcome = finder.update(cx, |finder, cx| {
            finder.sync(&input, rules, cx);
            finder.run(id, &Value::Null, w, cx)
        });
        match outcome {
            Outcome::Other => return false,
            Outcome::Done | Outcome::Ask => {}
            Outcome::Slow => {
                let warn = |app: &mut Workbench, cx: &mut Context<_>| {
                    app.message("warn", finder::SLOW, cx);
                };
                let _ = self.owner.update(cx, warn);
            }
            Outcome::Edit(edit) => {
                if !input.read(cx).is_composing() {
                    let ranges = edit.ranges.clone();
                    let keep = tracked::Keep::Offset;
                    tracked::apply(&input, &edit.edits, &edit.text, ranges, keep, w, cx);
                    finder.update(cx, |finder, cx| finder.replaced(&edit, cx));
                }
            }
            Outcome::Select(ranges, limit) => {
                input.update(cx, |state, cx| state.set_selections(ranges, cx));
                w.focus(&input.focus_handle(cx), cx);
                if let Some(limit) = limit {
                    let _ = self.owner.update(cx, |app, cx| {
                        app.message("info", selecting::limited(limit), cx);
                    });
                }
            }
        }
        true
    }

    pub(in crate::workbench) fn command(
        &mut self,
        cmd: &Cmd,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match cmd.0 {
            id if finder::handles(id) => {
                if !self.find(id, w, cx) {
                    cx.propagate();
                }
            }
            "save" => {
                let _ = self.owner.update_here(cx, |app, main, cx| {
                    if let Some(ix) = app.pull_input(self.id, main, cx)
                        && !app.detached_unsynced(ix, cx)
                    {
                        app.request_save(ix, saving::Reason::Manual, main, cx);
                    }
                });
            }
            id if lookups::handles(id) => self.look_up(id, w, cx),
            menu_key::SHOW => {
                if let Some(input) = &self.input {
                    menu_key::show_in_window(input, w, cx);
                }
            }
            tab_focus::TOGGLE => {
                let _ = (self.owner).update(cx, |app, cx| app.toggle_tab_focus(cx));
            }
            word_wrap::COMMAND => {
                let _ = self.owner.update(cx, |app, cx| {
                    let link = app.detached.get(self.id);
                    if let Some(ix) = link.and_then(|link| link.slot(app)) {
                        app.toggle_wrap(ix, cx);
                    }
                });
            }
            _ => cx.propagate(),
        }
    }
}

impl EditorWindow {
    fn recall_search(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(finder) = &self.finder
            && finder.update(cx, |finder, cx| finder.recall(back, w, cx))
        {
            cx.stop_propagation();
        }
    }
}

impl Render for EditorWindow {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        if let Some((input, brackets)) = self.input.as_ref().zip(self.brackets.as_ref()) {
            let has_focus = input.focus_handle(cx).is_focused(w);
            brackets.update(cx, |brackets, cx| brackets.sync(has_focus, cx));
        }
        if let Some(marks) = &self.lookalikes {
            marks.update(cx, lookalikes::Marks::sync);
        }
        let root = div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .on_action(cx.listener(Self::command))
            .on_action(cx.listener(|this, _: &Search, w, cx| {
                this.command(&Cmd(finder::FIND), w, cx);
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, w, cx| this.recall_search(true, w, cx)))
            .capture_action(cx.listener(|this, _: &MoveDown, w, cx| {
                this.recall_search(false, w, cx);
            }))
            .bg(rgb(colors.editor))
            .text_color(rgb(colors.text));
        let Some(input) = &self.input else {
            return root;
        };
        let Some(lines) = self.lines else {
            return root;
        };
        let count = input.read(cx).text().lines_len();
        let letters = fonts::Letters {
            font: self.font.clone(),
            size: px(self.metrics.font),
        };
        let root = root.child(self.motion.start(self.turns));
        let glyphs = [icons::WARNING, icons::CLOSE];
        let banner = self.lookalikes.as_ref();
        let root = root.children(
            banner.and_then(|marks| view::letter_banner::bar(marks, &self.owner, glyphs, cx)),
        );
        let text = view::pointer::Text {
            owner: self.owner.clone(),
            brackets: self.brackets.clone(),
            has_link: {
                let (owner, id) = (self.owner.clone(), input.entity_id());
                std::rc::Rc::new(move |at, cx| {
                    let app = owner.upgrade();
                    app.is_some_and(|app| app.read(cx).has_link(id, at))
                })
            },
        };
        let widget = self.finder.as_ref().and_then(|finder| {
            let width = f32::from(w.viewport_size().width);
            finder.update(cx, |finder, _| finder.room = (width, 0.));
            view::find_widget::over(finder, cx)
        });
        let room = (self.finder.as_ref()).map_or(0, |finder| finder.read(cx).rows_above(cx));
        if self.room != room {
            finder::make_room(input, self.room, room, cx);
            let rows = lenses::rows_on_top(room);
            input.update(cx, |state, cx| state.set_spacer_provider(rows, cx));
            self.room = room;
        }
        let letter = letters.column(cx);
        let column = self.space.and_then(|space| space.column);
        let width = column.map(|column| word_wrap::column::width(input.read(cx), column, letter));
        let area = view::pointer::keys(&self.pointer, input, div());
        // This window owns the input. The typing rules are the owner's.
        let area = keys::Keys::new(self.owner.clone(), input).all(area);
        let area = match self.copying {
            Some(rules) => {
                clipboard::actions(area, self.owner.clone(), input, &self.pointer, rules)
            }
            None => area,
        };
        let text = div().relative().flex_1().min_h_0().child(
            area.relative()
                .size_full()
                .key_context("EditorWindow")
                .capture_any_mouse_down(cx.listener(Self::follow_click))
                .pt(px(self.space.map_or(0., |space| space.top)))
                .children(
                    self.space
                        .filter(|_| width.is_some())
                        .map(|space| word_wrap::column::beside(input, space.bar_width())),
                )
                .child(folding::keep(input, self.folds.clone(), cx))
                .children(self.space.map(|space| {
                    scrolling::prepare(input, space, self.metrics.height, width, &self.motion)
                }))
                .child(view::lines::under(
                    input,
                    lines,
                    self.cursor.is_some_and(|cursor| !cursor.is_native()),
                ))
                .children(self.selecting.map(|(_, style)| {
                    view::selection_layer::layer(
                        input,
                        letters.clone(),
                        style,
                        &self.echoes,
                        Default::default(),
                    )
                }))
                .children(
                    self.has_controls
                        .then(|| view::control_layer::under(input, letters.clone())),
                )
                .children(
                    self.selecting
                        .map(|(mouse, _)| view::pointer::before(&self.pointer, input, mouse)),
                )
                .child(lookups::no_popover(input))
                .child(
                    Editor::new(input)
                        .context_menu(locale::text_menu(input))
                        .aria_label(self.name())
                        .readonly(self.readonly)
                        .appearance(false)
                        .bordered(false)
                        .xsmall()
                        .size_full()
                        .when_some(width, |s, width| s.w(width).max_w_full())
                        .text_color(rgb(colors.editor_text))
                        .font(self.font.clone())
                        .text_size(px(self.metrics.font))
                        .line_height(px(self.metrics.height))
                        .gutter_style(view::lines::gutter(&lines, count, letters.size)),
                )
                .children(self.space.zip(width).map(|(space, width)| {
                    scrolling::bar(input, space, (width, letter), &self.motion)
                }))
                .children(
                    self.selecting
                        .map(|(mouse, _)| view::pointer::after(&self.pointer, input, mouse, text)),
                )
                .child(view::lines::over(input, lines, letters.clone()))
                .children(self.marks.clone().map(|(marks, look)| {
                    Workbench::marks_layer(marks, look, input, self.owner.clone())
                }))
                .child(typing::layer(input, self.owner.clone()))
                .children(self.cursor.and_then(|cursor| {
                    view::cursor_layer::layer(input, cursor, &letters, &self.blink, &self.trips)
                }))
                .children(
                    self.has_controls
                        .then(|| view::control_layer::over(input, letters.clone())),
                )
                .children(self.guides.clone().map(|guides| {
                    view::guide_layer::layer(input, letters, guides, self.brackets.clone(), None)
                }))
                .children(self.wheel.clone().map(|rest| {
                    let owner = self.owner.clone();
                    typography::wheel_zoom(rest, move |steps, cx| {
                        let _ = owner.update(cx, |app, cx| app.zoom_editors(steps, cx));
                    })
                })),
        );
        root.child(text.children(widget))
            .child(self.motion.finish())
    }
}
