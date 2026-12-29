//! The lists of commands and folders of a terminal: those of this session, of
//! earlier ones, and what the shell itself has kept.
use super::{history, *};
use crate::terminal::Command;
use crate::theme::Marks as _;
use crate::workbench::{
    ages, quick_access::Button, quick_access::fuzzy::Marks, quick_input::matching::Query, view,
};
use gpui::App;
use std::time::SystemTime;

/// Where a row comes from. Each has a heading.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    Pinned,
    Session,
    Earlier,
    File,
}

#[derive(Clone, Debug)]
struct Row {
    source: Source,
    title: String,
    detail: String,
    text: String,
    /// It ran in this terminal.
    command: Option<Command>,
}

impl Row {
    fn new(source: Source, text: String, detail: String) -> Self {
        Self {
            source,
            title: one_line(&text),
            detail,
            text,
            command: None,
        }
    }
}

/// What the shell has written down.
#[derive(Default)]
struct Kept {
    label: String,
    path: PathBuf,
    commands: Vec<String>,
}

pub(in crate::workbench) struct Menu {
    id: Id,
    folder: bool,
    /// The first letters of words are enough.
    loose: bool,
    rows: Vec<Row>,
    pins: Vec<String>,
    kept: Kept,
    /// The line that was the first one in view before a row moved the terminal.
    view: Option<u64>,
}

impl Menu {
    pub fn prompt(&self) -> &'static str {
        match (self.folder, cfg!(target_os = "macos")) {
            (false, true) => "Select a command to run (hold Option-key to edit the command)",
            (false, false) => "Select a command to run (hold Alt-key to edit the command)",
            (true, true) => "Select a directory to go to (hold Option-key to edit the command)",
            (true, false) => "Select a directory to go to (hold Alt-key to edit the command)",
        }
    }

    fn heading(&self, source: Source) -> &str {
        match source {
            Source::Pinned => "pinned",
            Source::Session => "current session",
            Source::Earlier => "previous session",
            Source::File => &self.kept.label,
        }
    }

    pub fn buttons(&self, choice: &Choice) -> Vec<Button> {
        let Some(row) = self.rows.get(choice.index) else {
            return vec![];
        };
        let pinned = self.pins.contains(&row.text);
        let mut buttons = vec![if pinned { Button::Unpin } else { Button::Pin }];
        match row.source {
            Source::Earlier => buttons.push(Button::Forget),
            Source::File if choice.group.is_some() => buttons.push(Button::File),
            _ if row.command.as_ref().is_some_and(Command::printed) => {
                buttons.push(Button::Output);
            }
            _ => {}
        }
        buttons
    }

    /// The rows that fit a text, in their order. Pins are only there without one.
    fn choices(&self, typed: &str) -> Vec<Choice> {
        let query = Query::new(typed);
        let mut last = None;
        let mut choices = vec![];
        for (index, row) in self.rows.iter().enumerate() {
            let marks = match self.loose || query.is_empty() {
                true => query.marks(&row.title),
                false => contained(typed, &row.title),
            };
            let Some(marks) = marks else {
                continue;
            };
            if row.source == Source::Pinned && !query.is_empty() {
                continue;
            }
            let starts = last.replace(row.source) != Some(row.source);
            choices.push(Choice {
                index,
                title: row.title.clone(),
                detail: row.detail.clone(),
                marks,
                group: starts.then(|| self.heading(row.source).to_owned().into()),
                ..Default::default()
            });
        }
        choices
    }
}

/// Where a text is, with capital letters or without.
fn contained(typed: &str, text: &str) -> Option<Marks> {
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let text: Vec<char> = text.chars().map(lower).collect();
    let typed: Vec<char> = typed.chars().map(lower).collect();
    let mut places = text.windows(typed.len().max(1));
    let at = places.position(|part| part == typed)?;
    let bytes = |count: usize| text[..count].iter().map(|c| c.len_utf8()).sum();
    Some(std::iter::once(bytes(at)..bytes(at + typed.len())).collect())
}

/// One line that shows the breaks of a command, but no wide gaps.
fn one_line(text: &str) -> String {
    let mut out = String::new();
    let mut gap = String::new();
    for ch in text.replace("\r\n", "\n").replace('\n', "\u{23ce}").chars() {
        if ch.is_whitespace() {
            gap.push(ch);
            continue;
        }
        out.push_str(if gap.chars().count() > 2 {
            "\u{22ef}"
        } else {
            &gap
        });
        gap.clear();
        out.push(ch);
    }
    out
}

/// A folder below the one of the user begins with `~`.
fn near_home(folder: &str, home: Option<&Path>) -> String {
    let rest = home.and_then(|home| Path::new(folder).strip_prefix(home).ok());
    let separator = if folder.contains('\\') { '\\' } else { '/' };
    rest.map_or_else(
        || folder.to_owned(),
        |rest| format!("~{separator}{}", rest.display()),
    )
}

/// Shells of Windows do not always write a folder in the same way.
fn same_folder(one: &str, other: &str, windows: bool) -> bool {
    let plain = |text: &str| text.replace('\\', "/").to_lowercase();
    one == other || windows && plain(one) == plain(other)
}

/// What a terminal knows by itself.
#[derive(Default)]
struct Session<'a> {
    running: Option<String>,
    folder: Option<String>,
    commands: &'a [Command],
    home: Option<&'a Path>,
}

/// The rows for commands: this session, earlier ones, then what the shell
/// keeps. Every command is in the list once.
fn command_rows(session: Session, earlier: &[String], kept: &[String]) -> Vec<Row> {
    let mut rows: Vec<Row> = vec![];
    let mut seen = std::collections::HashSet::new();
    let mut add = |source, text: &str, detail: String, command: Option<&Command>| {
        let text = text.trim();
        if !text.is_empty() && seen.insert(text.to_owned()) {
            rows.push(Row {
                command: command.cloned(),
                ..Row::new(source, text.to_owned(), detail)
            });
        }
    };
    if let Some(running) = session.running {
        let folder = session.folder.unwrap_or_default();
        add(Source::Session, &running, folder, None);
    }
    for command in session.commands.iter().rev() {
        let folder = command.folder.as_deref();
        let mut detail = folder.map_or(String::new(), |folder| near_home(folder, session.home));
        match command.code {
            Some(-1) => detail.push_str(" failed"),
            Some(code) if code != 0 => detail += &format!(" exitCode: {code}"),
            _ => {}
        }
        let detail = detail.trim().to_owned();
        add(Source::Session, command.text(), detail, Some(command));
    }
    for text in earlier {
        add(Source::Earlier, text, String::new(), None);
    }
    for text in kept {
        add(Source::File, text, String::new(), None);
    }
    rows
}

fn folder_rows(current: Vec<String>, earlier: Vec<String>, windows: bool) -> Vec<Row> {
    let mut rows: Vec<Row> = vec![];
    for (texts, source) in [(current, Source::Session), (earlier, Source::Earlier)] {
        for text in texts {
            let known = |row: &Row| same_folder(&row.text, &text, windows);
            if !rows.iter().any(known) {
                rows.push(Row {
                    title: text.clone(),
                    ..Row::new(source, text, String::new())
                });
            }
        }
    }
    rows
}

/// Those that someone pinned are on top as well, with all that is known.
fn with_pins(rows: Vec<Row>, pins: &[String]) -> Vec<Row> {
    let pinned = pins.iter().map(|text| {
        let known = rows.iter().find(|row| row.text == *text).cloned();
        let row = known.unwrap_or_else(|| Row::new(Source::Pinned, text.clone(), String::new()));
        Row {
            source: Source::Pinned,
            ..row
        }
    });
    let mut all: Vec<Row> = pinned.collect();
    all.extend(rows);
    all
}

impl Workbench {
    /// Keep what the shell told about for later sessions.
    pub(super) fn keep_history(&mut self, term: &Entity<Terminal>, cx: &mut Context<Self>) {
        let news = term.read(cx).news();
        self.terminal_wrote(term, !news.commands.is_empty(), cx);
        let term = term.read(cx);
        if news == Default::default() {
            return;
        }
        let shell = term.shell().name();
        let place = term.authority().map(str::to_owned);
        self.signal_ended(&news.codes, cx);
        let commands = news.commands.into_iter().map(|text| history::Entry {
            text,
            shell: shell.to_owned(),
        });
        let commands = commands.collect();
        let most = history::limit(&self.settings);
        self.change_history(cx, move |state| {
            state.add(commands, news.folders, place.as_deref(), most);
        });
    }

    fn change_history(
        &self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut history::Stored) + Send + 'static,
    ) {
        if let Ok(dir) = settings::profile() {
            cx.background_spawn(async move {
                let _ = history::change(&dir, change);
            })
            .detach();
        }
    }

    pub(super) fn clear_earlier_runs(&mut self, cx: &mut Context<Self>) {
        let cleared =
            settings::profile().and_then(|dir| history::change(&dir, history::Stored::clear));
        if let Err(error) = cleared {
            self.message("error", format!("{error:#}"), cx);
        }
    }

    fn earlier(&self) -> history::Stored {
        let stored = settings::profile().and_then(|dir| history::stored(&dir));
        let mut stored = stored.unwrap_or_default();
        stored.keep(history::limit(&self.settings));
        stored
    }

    pub(in crate::workbench) fn picks_recent_command(&self) -> bool {
        matches!(self.picker, Some(Picker::Runs(_)))
    }

    pub(super) fn pick_recent_command(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.current_terminal_id().is_none() {
            // What the shell has kept is worth a list, too.
            self.run_terminal_command(&format!("{}new", commands::PREFIX), &Value::Null, w, cx);
        }
        let Some(id) = self.current_terminal_id() else {
            return;
        };
        let Some(pane) = self.terminals.panes.get(&id) else {
            return;
        };
        let term = pane.terminal.read(cx);
        let (shell, place) = (term.shell(), history::Place::of(term));
        let kept = move |place: Option<history::Place>| {
            let (label, path, commands) = history::of_shell(shell, &place?)?;
            Some(Kept {
                label,
                path,
                commands,
            })
        };
        if !term.is_far() {
            return self.show_runs(id, kept(place), w, cx);
        }
        // The file of the shell is on the other computer.
        let kept = cx.background_spawn(async move { kept(place) });
        cx.spawn_in(w, async move |app, cx| {
            let kept = kept.await;
            app.update_here(cx, |app, w, cx| {
                if app.current_terminal_id() == Some(id) {
                    app.show_runs(id, kept, w, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn pick_recent_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.current_terminal_id() else {
            return;
        };
        let mut menu = Menu {
            id,
            folder: true,
            loose: false,
            rows: vec![],
            pins: vec![],
            kept: Default::default(),
            view: None,
        };
        self.fill_runs(&mut menu, cx);
        if menu.rows.is_empty() {
            let text = "No directories to show. Shells with shell integration tell where they are.";
            return self.message("info", text, cx);
        }
        self.pick(Picker::Runs(Box::new(menu)), w, cx);
        self.choice_focused(cx);
    }

    fn show_runs(&mut self, id: Id, kept: Option<Kept>, w: &mut Window, cx: &mut Context<Self>) {
        let mut menu = Menu {
            id,
            folder: false,
            loose: false,
            rows: vec![],
            pins: vec![],
            kept: kept.unwrap_or_default(),
            view: None,
        };
        self.fill_runs(&mut menu, cx);
        if menu.rows.is_empty() {
            let text = "No commands to show. Shells with shell integration tell which ones ran.";
            return self.message("info", text, cx);
        }
        self.pick(Picker::Runs(Box::new(menu)), w, cx);
        self.choice_focused(cx);
    }

    /// The folders of this window have pins of their own.
    fn pins_of(&self) -> Option<String> {
        let place = self.workspace.project.identity().ok()?;
        Some(place.file_name()?.to_string_lossy().into_owned())
    }

    fn fill_runs(&self, menu: &mut Menu, cx: &App) {
        let Some(pane) = self.terminals.panes.get(&menu.id) else {
            return;
        };
        let term = pane.terminal.read(cx);
        let mut earlier = self.earlier();
        let shell = term.shell().name();
        menu.pins = match self.pins_of() {
            Some(place) => earlier.pins(&place, shell, menu.folder),
            None => vec![],
        };
        let rows = if menu.folder {
            let mut current = term.folders();
            current.reverse();
            // Each computer has folders of its own.
            let earlier = std::mem::take(earlier.folders_of(term.authority()));
            folder_rows(current, earlier, term.on_windows())
        } else {
            let home = match term.is_far() {
                true => (term.home_there()).map(|home| crate::remote::label(&home).into()),
                false => std::env::home_dir(),
            };
            let earlier = earlier.commands.into_iter();
            let earlier = earlier.filter(|entry| entry.shell == shell);
            let earlier: Vec<_> = earlier.map(|entry| entry.text).collect();
            let session = Session {
                running: term.running(),
                folder: term.folders().pop(),
                commands: &term.commands(),
                home: home.as_deref(),
            };
            command_rows(session, &earlier, &menu.kept.commands)
        };
        menu.rows = with_pins(rows, &menu.pins);
    }

    pub(in crate::workbench) fn list_runs(&mut self, cx: &mut Context<Self>) {
        let Some(Picker::Runs(menu)) = &self.picker else {
            return;
        };
        self.choices = menu.choices(&self.query.read(cx).value());
        self.selected = 0;
        self.choice_scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Fill the list again. The same row stays the chosen one.
    fn list_runs_again(&mut self, change: impl FnOnce(&mut Menu), cx: &mut Context<Self>) {
        let chosen = self.choices.get(self.selected).map(|choice| choice.index);
        let Some(Picker::Runs(menu)) = &mut self.picker else {
            return;
        };
        let chosen = chosen.and_then(|ix| menu.rows.get(ix)).cloned();
        let place = self.selected;
        change(menu);
        let rows: Vec<_> = (menu.rows.iter())
            .map(|row| (row.source, row.text.clone()))
            .collect();
        self.list_runs(cx);
        let same = |choice: &Choice| {
            let (source, text) = &rows[choice.index];
            chosen
                .as_ref()
                .is_some_and(|row| row.source == *source && row.text == *text)
        };
        let found = self.choices.iter().position(same);
        self.selected = found.unwrap_or(place.min(self.choices.len().saturating_sub(1)));
        (self.choice_scroll).scroll_to_item(self.selected, ScrollStrategy::Nearest);
        self.choice_focused(cx);
        cx.notify();
    }

    /// The first letters of words fit, too, or no longer.
    pub(in crate::workbench) fn toggle_loose_runs(&mut self, cx: &mut Context<Self>) {
        self.list_runs_again(|menu| menu.loose ^= true, cx);
    }

    pub(in crate::workbench) fn runs_button(
        &self,
        picker: &Picker,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let Picker::Runs(menu) = picker else {
            return None;
        };
        let glyph = self.product_icons.get(
            "terminal-command-history-fuzzy-search",
            icons::drawn('\u{ec0d}'),
        );
        let glyph = view::icon(glyph, 16., theme::palette(cx).text);
        let button = view::tool_button("runs-fuzzy", "Fuzzy search", cx).child(glyph);
        let button = button.when(menu.loose, |s| s.toggled(cx));
        Some(button.on_click(cx.listener(|app, _, _, cx| {
            cx.stop_propagation();
            app.toggle_loose_runs(cx);
        })))
    }

    /// The terminal shows the command of the chosen row.
    pub(in crate::workbench) fn preview_run(&mut self, cx: &mut Context<Self>) {
        let row = self.choices.get(self.selected).map(|row| row.index);
        let Some(Picker::Runs(menu)) = &mut self.picker else {
            return;
        };
        let Some(pane) = self.terminals.panes.get(&menu.id) else {
            return;
        };
        let command = row.and_then(|ix| menu.rows.get(ix)?.command.as_ref());
        match command {
            Some(command) => {
                let term = pane.terminal.clone();
                let view = menu.view.get_or_insert_with(|| term.read(cx).place());
                let before = *view;
                let shown = term.update(cx, |term, cx| term.show_command(command, cx));
                if !shown {
                    menu.view = None;
                    pane.terminal
                        .update(cx, |term, cx| term.leave_command(Some(before), cx));
                }
            }
            None => {
                if let Some(view) = menu.view.take() {
                    pane.terminal
                        .update(cx, |term, cx| term.leave_command(Some(view), cx));
                }
            }
        }
    }

    /// The terminal goes back to where it was before the list.
    pub(in crate::workbench) fn end_runs(&mut self, menu: &Menu, cx: &mut Context<Self>) {
        if let Some(view) = menu.view
            && let Some(pane) = self.terminals.panes.get(&menu.id)
        {
            pane.terminal
                .update(cx, |term, cx| term.leave_command(Some(view), cx));
        }
    }

    /// `edit` leaves the command in the prompt instead of running it.
    pub(in crate::workbench) fn choose_run(
        &mut self,
        menu: Menu,
        item: Option<usize>,
        edit: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_again(w, cx);
        let Some(pane) = self.terminals.panes.get(&menu.id) else {
            return;
        };
        let term = pane.terminal.clone();
        let Some(row) = item.and_then(|ix| menu.rows.into_iter().nth(ix)) else {
            return self.end_runs(
                &Menu {
                    rows: vec![],
                    ..menu
                },
                cx,
            );
        };
        term.update(cx, |term, cx| {
            term.leave_command(None, cx);
            term.action("scrollToBottom", cx);
            match menu.folder {
                true => term.enter_folder(&row.text, !edit, cx),
                false => term.run_command(row.text, !edit, cx),
            }
        });
        if edit {
            w.focus(&term.focus_handle(cx), cx);
        }
    }

    pub(in crate::workbench) fn press_run_button(
        &mut self,
        index: usize,
        button: Button,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Picker::Runs(menu)) = &self.picker else {
            return;
        };
        let (Some(row), Some(pane)) = (menu.rows.get(index), self.terminals.panes.get(&menu.id))
        else {
            return;
        };
        let term = pane.terminal.read(cx);
        let (text, folder) = (row.text.clone(), menu.folder);
        match button {
            Button::Pin | Button::Unpin => {
                let Some(place) = self.pins_of() else {
                    return;
                };
                let on = button == Button::Pin;
                let shell = term.shell().name().to_owned();
                let pin = text.clone();
                self.change_history(cx, move |state| {
                    state.pin(&place, &shell, folder, &pin, on);
                });
                self.list_runs_again(
                    move |menu| {
                        menu.pins.retain(|pin| *pin != text);
                        if on {
                            menu.pins.push(text);
                        }
                        menu.rows.retain(|row| row.source != Source::Pinned);
                        menu.rows = with_pins(std::mem::take(&mut menu.rows), &menu.pins);
                    },
                    cx,
                );
            }
            Button::Forget => {
                let place = term.authority().map(str::to_owned);
                let gone = text.clone();
                self.change_history(cx, move |state| match folder {
                    true => (state.folders_of(place.as_deref())).retain(|known| *known != gone),
                    false => state.commands.retain(|entry| entry.text != gone),
                });
                self.list_runs_again(
                    move |menu| {
                        let gone = |row: &Row| row.source == Source::Earlier && row.text == text;
                        menu.rows.retain(|row| !gone(row));
                    },
                    cx,
                );
            }
            Button::Output => {
                if let Some(command) = row.command.clone() {
                    self.show_run_output(menu.id, &command, w, cx);
                }
            }
            Button::File => {
                let path = menu.kept.path.clone();
                self.dismiss(w, cx);
                self.open_with_range(&path, None, Default::default(), w, cx);
            }
            _ => {}
        }
    }

    /// What a command printed, in an editor behind the list.
    fn show_run_output(
        &mut self,
        id: Id,
        command: &Command,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.terminals.panes.get(&id) else {
            return;
        };
        let Some(output) = pane.terminal.read(cx).output(command) else {
            return;
        };
        let seconds = |time: SystemTime| {
            let time = time.duration_since(SystemTime::UNIX_EPOCH).ok();
            time.map_or(0, |time| time.as_secs() as i64)
        };
        let began = command.began.map(seconds);
        let mut title = one_line(command.text());
        if let Some((end, _)) = title.char_indices().nth(60) {
            title.truncate(end);
        }
        title.push_str("...");
        if let Some(began) = began {
            title.push(' ');
            title += &ages::from_now(seconds(SystemTime::now()), began, true, false);
        }
        let id = format!("{id:?}").to_lowercase().replace(['(', ')'], "");
        let uri = format!("terminal-output:/{id}/{}", command.first_line());
        let placement = host::Placement {
            preserve_focus: true,
            ..Default::default()
        };
        self.show_text_at(&uri, &title, "plaintext", output, placement, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| (*text).to_owned()).collect()
    }

    fn menu(rows: Vec<Row>, pins: &[&str]) -> Menu {
        let pins = texts(pins);
        Menu {
            id: Id::Shell(1),
            folder: false,
            loose: false,
            rows: with_pins(rows, &pins),
            pins,
            kept: Kept {
                label: "~/.bash_history".into(),
                ..Default::default()
            },
            view: None,
        }
    }

    fn shown(menu: &Menu, typed: &str) -> Vec<(String, String)> {
        let rows = menu.choices(typed).into_iter();
        rows.map(|row| (row.title, row.group.unwrap_or_default().to_string()))
            .collect()
    }

    fn rows(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        let own = |(title, group): &(&str, &str)| ((*title).to_owned(), (*group).to_owned());
        rows.iter().map(own).collect()
    }

    #[test]
    fn shows_commands_in_one_line() {
        assert_eq!(
            one_line("a  b\nc    d\r\n e "),
            "a  b\u{23ce}c\u{22ef}d\u{23ce} e"
        );
    }

    fn example() -> Vec<Row> {
        let command = |text: &str, code| Command::ran(text, code, "/a");
        let commands = [
            command("ls", Some(0)),
            command("make", Some(2)),
            command("", None),
            command("ls ", Some(-1)),
        ];
        let session = Session {
            running: Some("top".into()),
            folder: Some("/a".into()),
            commands: &commands,
            home: None,
        };
        command_rows(
            session,
            &texts(&["ls", "git log"]),
            &texts(&["old", "make"]),
        )
    }

    #[test]
    fn lists_every_command_once_with_the_newest_first() {
        let own = example();
        let details: Vec<_> = own.iter().map(|row| row.detail.as_str()).collect();
        assert_eq!(details, ["/a", "/a failed", "/a exitCode: 2", "", ""]);
        assert_eq!(
            shown(&menu(own, &[]), ""),
            rows(&[
                ("top", "current session"),
                ("ls", ""),
                ("make", ""),
                ("git log", "previous session"),
                ("old", "~/.bash_history"),
            ])
        );
        assert!(command_rows(Session::default(), &[], &[]).is_empty());
        let folders = folder_rows(texts(&["/b", "/a"]), texts(&["/a", "/c"]), false);
        let own: Vec<_> = folders.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(own, ["/b", "/a", "/c"]);
        assert_eq!(folders[2].source, Source::Earlier);
    }

    #[test]
    fn pins_are_on_top_until_someone_types() {
        let mut menu = menu(example(), &["make", "gone"]);
        let all = shown(&menu, "");
        assert_eq!(
            all[..3],
            rows(&[("make", "pinned"), ("gone", ""), ("top", "current session")])
        );
        assert_eq!(all.len(), 7);
        assert_eq!(menu.rows[0].detail, "/a exitCode: 2");
        let first = menu.choices("").remove(0);
        assert_eq!(menu.buttons(&first), [Button::Unpin]);
        assert_eq!(
            shown(&menu, "L"),
            rows(&[
                ("ls", "current session"),
                ("git log", "previous session"),
                ("old", "~/.bash_history"),
            ])
        );
        let choices = menu.choices("L");
        assert_eq!(choices[1].marks.len(), 1);
        assert_eq!(choices[1].marks.first(), Some(&(4..5)));
        assert_eq!(menu.buttons(&choices[1]), [Button::Pin, Button::Forget]);
        assert_eq!(menu.buttons(&choices[2]), [Button::Pin, Button::File]);
        // The first letters of words only fit when asked for.
        assert!(shown(&menu, "gl").is_empty());
        menu.loose = true;
        assert_eq!(shown(&menu, "gl"), rows(&[("git log", "previous session")]));
    }

    #[test]
    fn a_text_is_found_with_its_blanks() {
        let marks = contained("T L", "gäT log").unwrap();
        assert_eq!((marks.len(), marks.first()), (1, Some(&(3..6))));
        assert_eq!(contained("t  l", "git log"), None);
        assert_eq!(contained("long text", "log"), None);
    }

    #[test]
    fn folders_look_as_their_computer_writes_them() {
        let home = Some(Path::new("/home/me"));
        assert_eq!(near_home("/home/me/work", home), "~/work");
        assert_eq!(near_home("/home/you", home), "/home/you");
        assert_eq!(near_home("/home/me/work", None), "/home/me/work");
        assert!(same_folder("C:\\a", "c:/A", true));
        assert!(same_folder("/a", "/a", false) && !same_folder("/a", "/A", false));
    }
}
