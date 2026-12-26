//! What rows, keys and F8 do: open, choose, fix and copy.
use super::*;
use crate::workbench::{
    menus::{items::flag, rows::RowMenu},
    search::list::Opening,
};
use gpui_kit::component::{
    highlighter::{Diagnostic, DiagnosticEntry, DiagnosticSeverity},
    input::{Rope, RopeExt},
};

const VIEW: &str = "workbench.panel.markers.view";

#[derive(Clone)]
struct Target {
    path: PathBuf,
    start: Pos,
    end: Pos,
}

impl Target {
    fn problem(problem: &Problem) -> Self {
        Self {
            path: problem.path.clone(),
            start: Pos {
                line: problem.line,
                character: problem.character,
            },
            end: Pos {
                line: problem.end_line,
                character: problem.end_character,
            },
        }
    }

    fn place(place: &host::RelatedPlace) -> Self {
        Self {
            path: place.path.clone(),
            start: Pos {
                line: place.line,
                character: place.character,
            },
            end: Pos {
                line: place.end_line,
                character: place.end_character,
            },
        }
    }
}

/// What a screen reader says at a problem, after its line.
fn spoken(problem: &Problem, text: &Rope) -> String {
    let level = match problem.severity.as_str() {
        "error" => "Error",
        "warn" => "Warning",
        "hint" => "Hint",
        _ => "Info",
    };
    let (line, column) = (problem.line, problem.character + 1);
    let code = match line < text.lines_len() {
        true => text.slice_line(line).chars().take(500).collect(),
        false => String::new(),
    };
    let message = format!("{level}: {} at {}:{column}", problem.message, line + 1);
    view::roles::words([code, message])
}

impl Workbench {
    /// Open a file and select the text of a problem. Without the focus the
    /// lines stand out instead of the cursor.
    fn go_to_problem(
        &mut self,
        target: &Target,
        how: Opening,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        self.problem_view.opening = None;
        self.found.marks.point_away();
        let placement = host::Placement {
            preview: Some(!how.keep),
            preserve_focus: !how.focus,
            column: how.side.then_some(-2),
            ..Default::default()
        };
        // An address opens later, and then it has to know the place.
        let later = document::scheme(&target.path).map(|_| target.start);
        let ix = self.open_file_as(&target.path, later, false, placement, w, cx)?;
        let editor = self.tabs.get(ix).and_then(Tab::text_editor)?;
        let text = editor.read(cx).text();
        if target.start.line >= text.lines_len() {
            if how.focus {
                let message = "The reported problem range is no longer available.";
                self.message("warn", message, cx);
            }
            return None;
        }
        // A tool that only knows the line reports it up to a column that is
        // far behind its end.
        let start = Pos::at(text, target.start.byte(text));
        let end = Pos::at(text, target.end.byte(text)).max(start);
        let id = editor.entity_id();
        self.set_selection(ix, start, end, cx);
        if let Some(doc) = self.tabs[ix].text()
            && !how.focus
        {
            let lines = start.line..end.line + 1;
            self.found.marks.point_at(id, doc.version, lines);
        }
        Some(ix)
    }

    /// Open what the row with the cursor is about.
    pub(in crate::workbench) fn open_problem_row(
        &mut self,
        how: Opening,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panel = &mut self.problem_view;
        let Some(row) = panel.tree.selected else {
            return;
        };
        let target = match panel.tree.rows[row] {
            Row::File { .. } => return panel.toggle(row, &self.problems),
            Row::Marker { index, .. } | Row::Line { index, .. } => {
                Target::problem(&self.problems[index])
            }
            Row::Related { .. } => match panel.related(&self.problems) {
                Some(place) if place.local => Target::place(place),
                _ => return,
            },
        };
        self.open_problem(target, how, w, cx);
    }

    fn open_problem(
        &mut self,
        target: Target,
        how: Opening,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let later = target.clone();
        if !self.goes_later(&target.path, w, cx, move |app, w, cx| {
            app.open_problem(later, how, w, cx);
        }) {
            self.go_to_problem(&target, how, w, cx);
        }
    }

    fn open_problem_soon(&mut self, w: &Window, cx: &mut Context<Self>) {
        let panel = &mut self.problem_view;
        panel.opening = None;
        let row = panel.tree.selected.map(|row| panel.tree.rows[row]);
        if !matches!(row, Some(Row::Marker { .. } | Row::Related { .. })) {
            return;
        }
        panel.opening = Some(cx.spawn_in(w, async move |this, cx| {
            // Holding an arrow key passes over many problems.
            cx.background_executor()
                .timer(Duration::from_millis(75))
                .await;
            let _ = this.update_here(cx, |app, w, cx| {
                if app.problem_view.focus.is_focused(w) {
                    app.open_problem_row(Opening::default(), w, cx);
                }
            });
        }));
    }

    pub(super) fn fix_problem(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let panel = &self.problem_view;
        let Some(index) = panel.tree.selected.and_then(|row| panel.tree.marker(row)) else {
            return;
        };
        let problem = &self.problems[index];
        let (target, version) = (Target::problem(problem), problem.model_version_id);
        let id = filter::id(problem);
        if self.goes_later(&target.path, w, cx, move |app, w, cx| {
            let panel = &app.problem_view;
            let index = panel.tree.selected.and_then(|row| panel.tree.marker(row));
            if index.is_some_and(|index| filter::id(&app.problems[index]) == id) {
                app.fix_problem(w, cx);
            }
        }) {
            return;
        }
        let how = Opening {
            focus: true,
            keep: true,
            side: false,
        };
        let Some(ix) = self.go_to_problem(&target, how, w, cx) else {
            return;
        };
        // A same-length edit can leave a range valid but pointing at unrelated
        // text. A versioned marker belongs to the exact model that produced it.
        if let Some(version) = version
            && !self.text_of(ix).is_some_and(|doc| {
                doc.version == version
                    && !doc.editor.read(cx).is_composing()
                    && doc.editor.read(cx).value() == doc.text
            })
        {
            self.message(
                "warn",
                "This problem is out of date. Wait for updated diagnostics.",
                cx,
            );
            return;
        }
        if ix == self.active {
            self.code_action(code_actions::FIX, &Value::Null, cx);
        }
    }

    /// Run a command on a row from its button. An old button does nothing.
    pub(in crate::workbench) fn run_on_problem(
        &mut self,
        generation: u64,
        row: usize,
        command: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if generation == self.problem_view.generation {
            self.problem_view.select(row, &self.problems);
            self.problem_command(command, w, cx);
        }
    }

    pub(in crate::workbench) fn toggle_problem(
        &mut self,
        generation: u64,
        row: usize,
        lines: bool,
        cx: &mut Context<Self>,
    ) {
        let panel = &mut self.problem_view;
        if generation != panel.generation {
            return;
        }
        if lines {
            panel.tree.turn_lines(row, &self.problems, &panel.rows);
            panel.generation += 1;
        } else {
            panel.toggle(row, &self.problems);
        }
        cx.notify();
    }

    pub(in crate::workbench) fn problem_clicked(
        &mut self,
        generation: u64,
        row: usize,
        event: &gpui::ClickEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panel = &mut self.problem_view;
        if generation != panel.generation
            || self.takes_pinned(list_commands::List::Problems, row, event, w, cx)
        {
            return;
        }
        let panel = &mut self.problem_view;
        w.focus(&panel.focus, cx);
        cx.notify();
        let mods = event.modifiers();
        if mods.secondary(cx) {
            return panel.tree.also(row, &self.problems);
        }
        if mods.shift {
            return panel.tree.up_to(row, &self.problems);
        }
        panel.select(row, &self.problems);
        let opens = match panel.tree.rows[row] {
            Row::File { .. } => self.click_expands(event),
            _ => self.click_opens(event),
        };
        if !opens {
            return;
        }
        let twice = event.click_count() > 1;
        let how = Opening {
            focus: twice,
            keep: view::clicks::keeps(event),
            side: mods.alt,
        };
        self.open_problem_row(how, w, cx);
    }

    /// The menu is about the row under the pointer, or about all chosen rows
    /// if it is one of them.
    pub(in crate::workbench) fn problem_menu(
        &mut self,
        generation: u64,
        row: usize,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panel = &mut self.problem_view;
        if generation != panel.generation {
            return;
        }
        if panel.tree.is_chosen(row) {
            panel.tree.move_to(row, &self.problems);
        } else {
            panel.select(row, &self.problems);
        }
        w.focus(&panel.focus, cx);
        cx.notify();
        let (marker, related) = match panel.tree.rows[row] {
            Row::Related { .. } => (false, true),
            row => (!matches!(row, Row::File { .. }), false),
        };
        let menu = RowMenu::new("ProblemsPanelContext").with([
            ("problemsVisibility", flag(true)),
            ("focusedView", VIEW.into()),
            ("problemFocus", flag(marker)),
            ("relatedInformationFocus", flag(related)),
        ]);
        let mut fixes = NativeMenu::new();
        if marker && self.host.is_some() {
            fixes = fixes.menu("Quick Fix…", Box::new(Cmd(FIX)));
        }
        let menu = self.row_items(menu, w, cx).after(fixes);
        menu_key::show("problem", menu, position, w, cx);
    }

    /// Go to the next problem from the cursor, in this file or everywhere.
    pub(super) fn walk_problems(
        &mut self,
        back: bool,
        everywhere: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self.problem_file();
        if !everywhere && path.is_none() {
            return;
        }
        let editor = self.tabs.get(self.active).and_then(Tab::text_editor);
        let at = editor.map(|editor| {
            let state = editor.read(cx);
            Pos::at(state.text(), state.cursor())
        });
        let at = at.unwrap_or_default();
        let ids = &self.problem_view.rows.ids;
        let by_position = self.settings.get("problems.sortOrder", "") == "position";
        let only = path.as_deref().filter(|_| !everywhere);
        let order = walk::order(&self.problems, ids, by_position, only);
        let walked = self.problem_view.walked.as_ref();
        let on = walked
            .filter(|walked| Some(&walked.editor) == editor)
            .and_then(|walked| ids.iter().position(|id| *id == walked.id))
            .filter(|&ix| walk::contains(&self.problems[ix], at));
        let here = walk::Here {
            path: path.as_deref(),
            at,
            on,
        };
        let Some(next) = walk::step(&self.problems, &order, &here, back) else {
            return self.message("info", "No problems to go to.", cx);
        };
        // The next one can be in another editor.
        self.close_walked_problem(cx);
        let problem = self.problems[next].clone();
        self.walk_to_problem(problem, w, cx);
    }

    fn walk_to_problem(&mut self, problem: Problem, w: &mut Window, cx: &mut Context<Self>) {
        let later = problem.clone();
        if self.goes_later(&Target::problem(&problem).path, w, cx, move |app, w, cx| {
            app.walk_to_problem(later, w, cx);
        }) {
            return;
        }
        let how = Opening {
            focus: true,
            ..Default::default()
        };
        let Some(ix) = self.go_to_problem(&Target::problem(&problem), how, w, cx) else {
            return;
        };
        let Some(editor) = self.tabs.get(ix).and_then(Tab::text_editor).cloned() else {
            return;
        };
        let words = editor.update(cx, |state, _| spoken(&problem, state.text()));
        self.announce(words, cx);
        editor.update(cx, |state, cx| {
            let entry = DiagnosticEntry {
                range: state.selected_range(),
                diagnostic: Diagnostic {
                    message: problem.message.clone().into(),
                    severity: match problem.severity.as_str() {
                        "error" => DiagnosticSeverity::Error,
                        "warn" => DiagnosticSeverity::Warning,
                        _ => DiagnosticSeverity::Info,
                    },
                    ..Default::default()
                },
            };
            state.present_diagnostic(entry, cx);
        });
        self.problem_view.walked = Some(Walked {
            id: filter::id(&problem),
            editor,
        });
    }

    /// The message closes when the cursor leaves the problem.
    pub(in crate::workbench) fn sync_walked_problem(&mut self, cx: &mut Context<Self>) {
        let Some(walked) = &self.problem_view.walked else {
            return;
        };
        let active = self.tabs.get(self.active).and_then(Tab::text_editor);
        let stays = active == Some(&walked.editor) && {
            let state = walked.editor.read(cx);
            let at = Pos::at(state.text(), state.cursor());
            let ids = &self.problem_view.rows.ids;
            (ids.iter().position(|id| *id == walked.id))
                .is_some_and(|ix| walk::contains(&self.problems[ix], at))
        };
        if !stays {
            self.close_walked_problem(cx);
        }
    }

    fn close_walked_problem(&mut self, cx: &mut Context<Self>) {
        if let Some(walked) = self.problem_view.walked.take() {
            (walked.editor).update(cx, |state, cx| state.clear_diagnostic_popover(cx));
        }
    }

    pub(in crate::workbench) fn problem_key(
        &mut self,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let plain = key.modifiers == Default::default();
        if plain
            && key.key == "escape"
            && self.picker.is_none()
            && let Some(walked) = &self.problem_view.walked
            && walked.editor.focus_handle(cx).is_focused(w)
            && walked.editor.read(cx).diagnostic_popover().is_some()
        {
            self.close_walked_problem(cx);
            return true;
        }
        if !self.problems_visible() || self.picker.is_some() {
            return false;
        }
        let panel = &mut self.problem_view;
        let filter = panel.query.focus_handle(cx).is_focused(w);
        if !panel.focus.is_focused(w) && !filter || filter && panel.query.read(cx).is_composing() {
            return false;
        }
        let primary = key.modifiers == gpui::Modifiers::secondary_key(cx);
        let side = primary || key.modifiers == gpui::Modifiers::control();
        let more = key.modifiers == gpui::Modifiers::shift();
        let related = panel.related(&self.problems).is_some();
        match key.key.as_str() {
            "f" if primary => self.problem_command(FILTER, w, cx),
            "escape" if plain && filter && !panel.filter.text.is_empty() => {
                self.problem_command(CLEAR, w, cx)
            }
            "escape" if plain && filter => self.focus_problems(w, cx),
            "escape" if plain && panel.tree.many() => {
                if let Some(row) = panel.tree.selected {
                    panel.select(row, &self.problems);
                }
            }
            "escape" if plain => self.focus_editor(w, cx),
            "down" if filter && (plain || primary) => self.focus_problems(w, cx),
            "enter" if plain => self.problem_command(OPEN, w, cx),
            _ if filter => return false,
            "enter" if side => self.problem_command(SIDE, w, cx),
            "." if primary => self.problem_command(FIX, w, cx),
            "c" if primary && related => self.problem_command(COPY_RELATED, w, cx),
            "c" if primary => self.problem_command(COPY, w, cx),
            "a" if primary => panel.tree.choose_all(&self.problems),
            "up" | "down" | "home" | "end" | "left" | "right" | "space" | "pageup" | "pagedown"
                if plain || more =>
            {
                match panel.tree.cursor(&key.key) {
                    Some(tree::Move::Select(row)) if more => {
                        panel.tree.up_to(row, &self.problems);
                        panel.reveal();
                    }
                    Some(tree::Move::Select(row)) => {
                        panel.select(row, &self.problems);
                        self.open_problem_soon(w, cx);
                    }
                    Some(tree::Move::Toggle(row)) if plain => panel.toggle(row, &self.problems),
                    None if plain && key.key == "space" => {
                        self.open_problem_row(Opening::default(), w, cx)
                    }
                    _ => {}
                }
            }
            _ => {
                // Letters go on in the filter.
                let mods = key.modifiers;
                let text = key.key_char.as_deref().unwrap_or_default();
                let typed = !text.is_empty() && !text.chars().any(char::is_control);
                if !typed || mods.control || mods.platform || mods.alt {
                    return false;
                }
                w.focus(&panel.query.focus_handle(cx), cx);
                let (query, text) = (panel.query.clone(), text.to_owned());
                query.update(cx, |field, cx| field.insert(text, w, cx));
            }
        }
        cx.notify();
        true
    }
}
