use super::*;
use gpui::{App, WeakEntity, div, rgb};
use gpui_kit::component::{
    Sizable,
    input::{Editor, RopeExt, Search},
};

pub(super) struct EditorWindow {
    owner: WeakEntity<Workbench>,
    id: u64,
    input: Option<Entity<EditorState>>,
    title: String,
    dirty: bool,
    readonly: bool,
    language: String,
    indent: Option<document::indentation::Indent>,
    brackets: Option<Entity<brackets::Brackets>>,
    lookalikes: Option<Entity<lookalikes::Marks>>,
    has_controls: bool,
    guides: Option<guides::Guides>,
    metrics: typography::Metrics,
    font: gpui::Font,
    /// Set if the wheel can change the text size.
    wheel: Option<std::rc::Rc<std::cell::Cell<f32>>>,
    space: Option<scrolling::Space>,
    lines: Option<view::lines::Lines>,
    cursor: Option<view::cursor_layer::Shape>,
    blink: view::cursor_layer::Blink,
    trips: view::cursor_layer::Trips,
    /// How the mouse works, and how selections look.
    selecting: Option<(view::pointer::Mouse, view::selection_layer::Style)>,
    copying: Option<clipboard::Rules>,
    pointer: view::pointer::Pointer,
    echoes: view::selection_layer::Echoes,
    find: Option<finder::Rules>,
    finder: Option<Entity<finder::Finder>>,
    /// The rows above the text that the find widget lies over.
    room: usize,
    turns: scrolling::Wheel,
    motion: scrolling::Motion,
    path: Option<PathBuf>,
    /// The zoom of the main window. Drawing must not read the owner, since
    /// GPUI would then take this window for the owner's.
    zoom: f64,
    fit: frame::Fit,
}

impl EditorWindow {
    pub(super) fn new(
        owner: WeakEntity<Workbench>,
        id: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let weak = cx.weak_entity();
        w.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |view, cx| view.close(cx)).unwrap_or(true)
        });
        cx.observe_window_bounds(w, |view, w, cx| {
            let placement = Placement::capture(w, cx);
            let _ = view.owner.update(cx, |app, _| {
                if let Some(link) = app.detached.live.as_mut().filter(|link| link.id == view.id) {
                    link.placement = placement;
                }
            });
        })
        .detach();
        cx.observe_window_activation(w, |view, w, cx| {
            let _ = view.owner.update_in(cx, |app, main, cx| {
                if let Some(link) = app.detached.live.as_mut().filter(|link| link.id == view.id) {
                    link.active = w.is_window_active();
                    let focused = w.is_window_active() || main.is_window_active();
                    app.send(json!({"type":"windowState","focused":focused}));
                    if !w.is_window_active() {
                        app.window_auto_save(view.id, saving::Reason::Window, main, cx);
                    }
                }
            });
        })
        .detach();
        if let Some(entity) = owner.upgrade() {
            cx.observe_in(&entity, w, |view, entity, w, cx| {
                if view.input.is_some() {
                    entity.update(cx, |app, cx| view.refresh(app, w, cx));
                }
            })
            .detach();
        }
        cx.observe_global::<theme::Active>(|_, cx| cx.notify())
            .detach();
        // Platform teardown can also occur outside on_window_should_close.
        cx.on_release(|view, cx| {
            let owner = view.owner.clone();
            let id = view.id;
            cx.defer(move |cx| {
                let _ = owner.update_in(cx, |app, w, cx| {
                    // A delayed release must never reattach a newer window.
                    if app.detached.get(id).is_none() {
                        return;
                    }
                    if !app.reattach(false, false, w, cx) && app.detached.get(id).is_some() {
                        // The OS already destroyed the IME surface.
                        // Keep the last committed edit and drop preedit.
                        app.detached.live = None;
                        app.focus_editor(w, cx);
                        cx.notify();
                    }
                });
            });
        })
        .detach();
        Self {
            owner,
            id,
            input: None,
            title: String::new(),
            dirty: false,
            readonly: false,
            language: String::new(),
            indent: None,
            brackets: None,
            lookalikes: None,
            has_controls: false,
            guides: None,
            metrics: typography::Metrics {
                font: 13.,
                height: 20.,
            },
            font: gpui::font(fonts::mono(cx)),
            wheel: None,
            space: None,
            lines: None,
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
            zoom: 0.,
            fit: Default::default(),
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
                .language(document::highlighter(doc.language()))
                .indent_guides(false)
                .auto_close(false)
                .searchable(false)
                .tab_size(doc.indent.editor())
                .default_value(doc.text.clone());
            pos.restore(&mut state, cx);
            state
        });
        self.input = Some(input.clone());
        self.zoom = app.frame.zoom();
        self.metrics = app.metrics(doc.path.as_deref(), doc.language());
        self.font = (app.settings).editor_font(doc.path.as_deref(), doc.language(), cx);
        self.language = doc.language().to_owned();
        self.indent = Some(doc.indent);
        self.title(doc, app, w, cx);
        let lines = (app.settings).lines(doc.path.as_deref(), doc.language(), self.readonly);
        input.update(cx, |state, cx| state.set_folding(lines.folding, w, cx));
        self.lines = Some(lines);
        w.focus(&input.focus_handle(cx), cx);
        cx.notify();
        input
    }

    fn title(&mut self, doc: &Document, app: &Workbench, w: &mut Window, cx: &App) {
        self.title.clone_from(&doc.title);
        self.path.clone_from(&doc.path);
        self.dirty = doc.dirty();
        self.readonly = doc.readonly.is_some();
        if let Some(ix) = app.editor_index(&doc.editor) {
            w.set_window_title(&app.window_title(ix, w, cx));
        }
        w.set_document_path(doc.path.as_deref());
        w.set_window_edited(self.dirty);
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
        if self.title != doc.title
            || self.dirty != doc.dirty()
            || self.path != doc.path
            || self.readonly != doc.readonly.is_some()
        {
            self.title(doc, app, w, cx);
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
        let guides = Some(app.settings.guides(path, language, Some(doc.indent)));
        if self.guides != guides {
            self.guides = guides;
            w.refresh();
        }
        let setup = app.bracket_setup(path, language, doc.indent.editor().tab_size);
        let letters = app.lookalikes_setup(path, language);
        let (path, language) = (path.map(Path::to_owned), language.to_owned());
        let input = link.input.clone();
        self.brackets = Some(app.configure_brackets(&input, setup, cx));
        self.lookalikes = Some(app.lookalikes_of(&input, letters, cx));
        app.show_control_letters(&input, path.as_deref(), &language, &self.owner, cx);
        let has_controls = app.control_letters.is_shown(input.entity_id());
        if std::mem::replace(&mut self.has_controls, has_controls) != has_controls {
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
        if self.zoom != app.frame.zoom() {
            self.zoom = app.frame.zoom();
            w.refresh();
        }
        if self.language != doc.language() || self.indent != Some(doc.indent) {
            link.input.update(cx, |state, cx| {
                state.set_highlighter(document::highlighter(doc.language()).to_owned(), cx);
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
        app.detached.live.as_mut().unwrap().shared = doc.text.clone();
    }

    fn close(&self, cx: &mut Context<Self>) -> bool {
        self.owner
            .update_in(cx, |app, w, cx| {
                if app.detached.get(self.id).is_none() {
                    return true;
                }
                app.reattach(true, false, w, cx)
            })
            .unwrap_or_else(|_| self.owner.upgrade().is_none())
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

    fn command(&mut self, cmd: &Cmd, w: &mut Window, cx: &mut Context<Self>) {
        match cmd.0 {
            id if finder::handles(id) => {
                if !self.find(id, w, cx) {
                    cx.propagate();
                }
            }
            "save" => {
                let _ = self.owner.update_in(cx, |app, main, cx| {
                    if let Some(ix) = app.pull_input(self.id, main, cx)
                        && !app.detached_unsynced(ix, cx)
                    {
                        app.request_save(ix, saving::Reason::Manual, main, cx);
                    }
                });
            }
            frame::FULL_SCREEN => w.toggle_fullscreen(),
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
            id if frame::handles(id) => {
                let _ = self
                    .owner
                    .update_in(cx, |app, main, cx| app.frame_command(id, main, cx));
                cx.notify();
            }
            id if windows::handles(id) && id != windows::CLOSE => {
                let _ = self
                    .owner
                    .update_in(cx, |app, main, cx| app.windows_command(id, main, cx));
            }
            "close" | windows::CLOSE | RETURN => {
                if self.close(cx) {
                    w.remove_window();
                }
            }
            _ => cx.propagate(),
        }
    }
}

impl Render for EditorWindow {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.fit.sync(self.zoom, w, cx, |view| &mut view.fit);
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
            .key_context("Workbench")
            .on_action(cx.listener(Self::command))
            .on_action(cx.listener(|this, _: &Search, w, cx| {
                this.command(&Cmd(finder::FIND), w, cx);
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
        let mut bar = div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .h(px(35.))
            .px(px(10.))
            .gap(px(8.))
            .bg(rgb(colors.tab))
            .border_b_1()
            .border_color(rgb(colors.border))
            .text_size(px(13.))
            .child(div().flex_1().min_w_0().truncate().child(format!(
                "{}{}",
                self.title,
                if self.dirty { "  ●" } else { "" }
            )));
        for (id, label) in [("save", "Save"), (RETURN, "Return to Main Window")] {
            bar = bar.child(
                div()
                    .id(id)
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .rounded(px(4.))
                    .px(px(7.))
                    .py(px(3.))
                    .text_color(rgb(colors.link))
                    .hover(|s| s.bg(rgb(colors.hover)))
                    .child(label)
                    .on_click(cx.listener(move |view, _, w, cx| view.command(&Cmd(id), w, cx))),
            );
        }
        // This window has one editor, so its wheel applies everywhere.
        let root = root.child(self.motion.start(self.turns)).child(bar);
        let glyphs = [icons::WARNING, icons::CLOSE];
        let banner = self.lookalikes.as_ref();
        let root = root.children(
            banner.and_then(|marks| view::letter_banner::bar(marks, &self.owner, glyphs, cx)),
        );
        let text = view::pointer::Text {
            brackets: self.brackets.clone(),
            has_link: std::rc::Rc::new(|_, _| false),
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
        let area = view::pointer::keys(&self.pointer, input, div());
        // This window owns the input. The typing rules are the owner's.
        let area = keys::Keys::new(self.owner.clone(), input).all(area);
        let area = match self.copying {
            Some(rules) => clipboard::actions(area, input, &self.pointer, rules),
            None => area,
        };
        let text = div().relative().flex_1().min_h_0().child(
            area.relative()
                .size_full()
                .key_context("EditorWindow")
                .pt(px(self.space.map_or(0., |space| space.top)))
                .children(self.space.map(|space| {
                    scrolling::prepare(input, space, self.metrics.height, &self.motion)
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
                .child(
                    Editor::new(input)
                        .readonly(self.readonly)
                        .appearance(false)
                        .bordered(false)
                        .xsmall()
                        .size_full()
                        .text_color(rgb(colors.editor_text))
                        .font(self.font.clone())
                        .text_size(px(self.metrics.font))
                        .line_height(px(self.metrics.height))
                        .gutter_style(view::lines::gutter(&lines, count, letters.size)),
                )
                .children(
                    self.selecting
                        .map(|(mouse, _)| view::pointer::after(&self.pointer, input, mouse, text)),
                )
                .child(view::lines::over(input, lines, letters.clone()))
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
