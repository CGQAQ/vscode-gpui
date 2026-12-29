//! Per-pane terminal search. Keep the input outside the PTY's input handlers:
//! pasting into Find or typing a query must never send bytes to a shell.
use super::*;
use crate::workbench::locale::Hint;
use crate::{
    theme::Marks as _,
    workbench::locale::{Input, Tooltip, translated},
};
use gpui::{Div, Modifiers, Task};
use gpui_kit::component::input::{InputEvent, InputState};
use std::time::Duration;

mod search;
use search::{Matches, Options};

pub(super) struct Find {
    query: Entity<InputState>,
    options: Options,
    visible: bool,
    matches: Matches,
    invalid: bool,
    dirty: bool,
    pending_steps: isize,
    task: Option<Task<()>>,
}

impl Find {
    fn new(window: &mut Window, cx: &mut Context<Terminal>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).hint("Find", window, cx));
        cx.subscribe(&query, |terminal, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                terminal.refresh_find(true, cx);
            }
        })
        .detach();
        Self {
            query,
            options: Options::default(),
            visible: false,
            matches: Matches::default(),
            invalid: false,
            dirty: false,
            pending_steps: 0,
            task: None,
        }
    }

    pub(super) fn highlight(&self, screen: &Screen, row: u16, col: u16) -> Option<bool> {
        self.matches.highlight(screen.scrollback(), row, col)
    }

    pub(super) fn is_visible(&self) -> bool {
        self.visible
    }

    fn status(&self, cx: &App) -> String {
        translated(self.count(cx)).into()
    }

    fn count(&self, cx: &App) -> String {
        if self.invalid {
            "Invalid regex".into()
        } else if self.query.read(cx).value().is_empty() {
            String::new()
        } else if self.matches.count() > 0 {
            format!("{} of {}", self.matches.index + 1, self.matches.count())
        } else if self.task.is_some() {
            "Searching…".into()
        } else {
            "No results".into()
        }
    }
}

impl Terminal {
    /// The field belongs to the window where it was made, so another one needs
    /// another field.
    pub(super) fn renew_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(old) = self.find.take() else {
            return;
        };
        let text = old.query.read(cx).value();
        let new = Find::new(window, cx);
        (new.query).update(cx, |query, cx| query.set_value(text, window, cx));
        self.find = Some(Find {
            query: new.query,
            ..old
        });
    }

    pub fn owns_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.is_focused(window)
            || self
                .find
                .as_ref()
                .is_some_and(|f| f.visible && f.query.focus_handle(cx).is_focused(window))
    }

    pub fn find_key(&self, key: &Keystroke, window: &Window, cx: &App) -> Option<&'static str> {
        if !self.owns_focus(window, cx) {
            return None;
        }
        let open = self.find.as_ref().is_some_and(|f| f.visible);
        let m = key.modifiers;
        let mut plain = m;
        plain.shift = false;
        let option = Modifiers {
            alt: true,
            platform: cfg!(target_os = "macos"),
            ..Default::default()
        };
        Some(match key.key.as_str() {
            "f" if m == Modifiers::secondary_key(cx) => "focusFind",
            "escape" if open && !plain.modified() => "hideFind",
            "enter" if open && !self.focus.is_focused(window) && !plain.modified() => {
                // VS Code's terminal searches backwards from the latest output.
                if m.shift { "findNext" } else { "findPrevious" }
            }
            "f3" if !plain.modified() => {
                if m.shift {
                    "findPrevious"
                } else {
                    "findNext"
                }
            }
            "g" if cfg!(target_os = "macos") && plain == Modifiers::secondary_key(cx) => {
                if m.shift { "findPrevious" } else { "findNext" }
            }
            "c" if open && m == option => "toggleFindCaseSensitive",
            "w" if open && m == option => "toggleFindWholeWord",
            "r" if open && m == option => "toggleFindRegex",
            _ => return None,
        })
    }

    pub fn find_command(&mut self, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        if action == "hideFind" {
            if let Some(find) = &mut self.find
                && find.visible
            {
                find.task = None;
                find.matches = Matches::default();
                find.visible = false;
                window.focus(&self.focus, cx);
                cx.notify();
            }
            return;
        }
        let find = self.find.get_or_insert_with(|| Find::new(window, cx));
        let opening = !find.visible;
        find.visible = true;
        let mut refresh = opening;
        match action {
            "focusFind" => {
                let mut buffer = self.session.parser.lock().unwrap();
                if let Some(text) = buffer.selected()
                    && !text.is_empty()
                    && !text.contains(['\n', '\r'])
                {
                    buffer.clear_selection();
                    find.query.update(cx, |q, cx| q.set_value(text, window, cx));
                    refresh = true;
                }
            }
            "findNext" | "findPrevious" => {
                let delta = if action == "findPrevious" { -1 } else { 1 };
                if find.task.is_some() && find.matches.count() == 0 {
                    // Enter/F3 can arrive during the query debounce.
                    find.pending_steps += delta;
                } else {
                    find.matches.step(delta);
                    find.matches
                        .reveal(self.session.parser.lock().unwrap().screen_mut());
                }
                self.session.parser.lock().unwrap().clear_selection();
            }
            _ => {
                let toggle = match action {
                    "toggleFindCaseSensitive" => &mut find.options.case,
                    "toggleFindWholeWord" => &mut find.options.word,
                    "toggleFindRegex" => &mut find.options.regex,
                    _ => return,
                };
                *toggle = !*toggle;
                refresh = true;
            }
        }
        if opening || action == "focusFind" {
            find.query.update(cx, |q, cx| {
                q.focus(window, cx);
                q.select_all(window, cx);
            });
        }
        if refresh {
            self.refresh_find(true, cx);
        }
        cx.notify();
    }

    // Coalesce a burst of output into one follow-up scan. A new query cancels
    // the previous receiver immediately, so stale matches can't replace it.
    pub(super) fn refresh_find(&mut self, reset: bool, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut().filter(|f| f.visible) else {
            return;
        };
        if reset {
            find.task = None;
            find.matches = Matches::default();
            find.invalid = false;
            find.pending_steps = 0;
            cx.notify();
        } else if find.task.is_some() {
            find.dirty = true;
            return;
        }
        let query = find.query.read(cx).value().to_string();
        if query.is_empty() || find.invalid {
            return;
        }
        find.dirty = false;
        let options = find.options;
        let parser = self.session.parser.clone();
        find.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(if reset { 35 } else { 100 }))
                .await;
            let result = cx
                .background_spawn(async move {
                    let pattern = options.pattern(&query)?;
                    let screen = parser.lock().unwrap().screen().clone();
                    Ok::<_, regex::Error>(Matches::scan(screen, &pattern))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(find) = this.find.as_mut().filter(|f| f.visible) else {
                    return;
                };
                find.task = None;
                match result {
                    Ok(mut matches) => {
                        if reset || find.matches.count() == 0 {
                            matches.step(std::mem::take(&mut find.pending_steps));
                            matches.reveal(this.session.parser.lock().unwrap().screen_mut());
                        } else {
                            matches.retain_selection(&find.matches);
                        }
                        find.matches = matches;
                    }
                    Err(_) => find.invalid = true,
                }
                if find.dirty {
                    this.refresh_find(false, cx);
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn find_widget(&self, screen: &Screen, cx: &mut Context<Self>) -> Option<Div> {
        let find = self.find.as_ref().filter(|f| f.visible)?;
        let colors = crate::theme::palette(cx);
        let mut controls = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .text_size(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&find.query).field(colors)),
            );
        let narrow = self.place.size.width < px(340.);
        let mut second = div().flex().items_center().gap(px(3.)).text_size(px(11.));
        let status = find.status(cx);
        for (action, title, icon, active) in [
            (
                "toggleFindCaseSensitive",
                "Match Case",
                "Aa",
                find.options.case,
            ),
            (
                "toggleFindWholeWord",
                "Match Whole Word",
                "ab",
                find.options.word,
            ),
            (
                "toggleFindRegex",
                "Use Regular Expression",
                ".*",
                find.options.regex,
            ),
            ("findPrevious", "Previous Match", "↑", false),
            ("findNext", "Next Match", "↓", false),
            ("hideFind", "Close", "×", false),
        ] {
            if action == "findPrevious" && !narrow {
                controls = controls.child(
                    div()
                        .px(px(4.))
                        .text_color(rgb(colors.dim))
                        .child(status.clone()),
                );
            }
            let button = div()
                .id(action)
                .role(gpui::Role::Button)
                .aria_label(translated(title))
                .size(px(22.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.))
                .cursor_pointer()
                .when(active, |s| {
                    s.chosen(colors).border_1().border_color(rgb(colors.accent))
                })
                .when(action == "toggleFindWholeWord", |s| s.underline())
                .when(!action.starts_with("toggle"), |s| s.text_size(px(16.)))
                .hover(|s| s.hovered(colors))
                .child(icon)
                .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
                .on_click(cx.listener(move |this, _, w, cx| this.find_command(action, w, cx)));
            if narrow && action.starts_with("toggle") {
                if self.place.size.width > px(165.) {
                    second = second.child(button);
                }
            } else {
                controls = controls.child(button);
            }
        }
        // Keep an oldest-line match visible even when it can't scroll below the widget.
        let bottom = find
            .matches
            .current_row(screen.scrollback())
            .is_some_and(|row| row < 2);
        Some(
            div()
                .absolute()
                .right_0()
                .w(px(446.))
                .max_w_full()
                .occlude()
                .when(bottom, |s| s.bottom_0())
                .when(!bottom, |s| s.top_0())
                .bg(rgb(colors.picker))
                .text_color(rgb(colors.text))
                .border_1()
                .border_color(rgb(colors.border))
                .rounded(px(4.))
                .shadow_md()
                .p(px(4.))
                .child(controls)
                .when(narrow, |s| {
                    s.child(
                        second.child(div().truncate().text_color(rgb(colors.dim)).child(status)),
                    )
                }),
        )
    }

    /// What the search says now, and its text, for a screen reader.
    pub fn found(&self, cx: &App) -> Option<(String, String)> {
        let find = self.find.as_ref().filter(|find| find.visible)?;
        let term = find.query.read(cx).value().to_string();
        let waits = !find.invalid && find.matches.count() == 0 && find.task.is_some();
        (!term.is_empty() && !waits).then(|| (find.status(cx), term))
    }

    #[cfg(feature = "smoke")]
    pub fn find_status(&self, cx: &App) -> Option<String> {
        self.find
            .as_ref()
            .filter(|f| f.visible)
            .map(|find| find.status(cx))
    }
}
