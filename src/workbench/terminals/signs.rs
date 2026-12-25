//! The menus of signs in a terminal: of a command, of the lamp with things to
//! try, and of the command that stays in view.
use super::*;
use crate::terminal::{Command, Fix};
use crate::workbench::{
    locale::{NativeMenu, phrase},
    notices::{
        model::{Act, Button, Level, Notice},
        text::Text,
    },
};
use gpui::ClipboardItem;
use std::collections::BTreeSet;

const HELP: &str = "https://code.visualstudio.com/docs/terminal/shell-integration";
const PLACES: &str = "terminal.integrated.shellIntegration.decorationsEnabled";
const STICKY: &str = "terminal.integrated.stickyScroll.enabled";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Choice {
    Rerun,
    CopyCommand,
    CopyBoth,
    CopyOutput,
    CopyHtml,
    Fix(usize),
    /// The list of the places that show signs.
    Places,
    Learn,
}

/// Something to do with a command of a terminal.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct SignAction(pub Id, pub Choice);

const GUTTER: usize = 0;
const RULER: usize = 1;

/// The places that show signs, to switch each of them.
pub(in crate::workbench) struct Places(pub BTreeSet<usize>);

impl Places {
    pub const TITLE: &str = "Toggle visibility";

    fn new(now: &Value) -> Self {
        let on = |other: &str| now != other && now != "never";
        let places = [(GUTTER, on("overviewRuler")), (RULER, on("gutter"))];
        Self(
            places
                .iter()
                .filter(|(_, on)| *on)
                .map(|(id, _)| *id)
                .collect(),
        )
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        add(GUTTER, "Gutter command decorations", "");
        add(RULER, "Overview ruler command decorations", "");
    }

    fn setting(&self) -> &'static str {
        match (self.0.contains(&GUTTER), self.0.contains(&RULER)) {
            (true, true) => "both",
            (true, false) => "gutter",
            (false, true) => "overviewRuler",
            (false, false) => "never",
        }
    }
}

impl Workbench {
    pub(super) fn sign_menu(&self, id: Id, more: bool, cx: &gpui::App) -> NativeMenu {
        let mut menu = NativeMenu::new();
        let run = |choice| Box::new(SignAction(id, choice));
        let command = self.terminals.panes.get(&id);
        let command = command.and_then(|pane| pane.terminal.read(cx).chosen_command());
        let Some(command) = command else {
            return menu;
        };
        if more {
            menu = menu.menu("Toggle Visibility", run(Choice::Places));
        }
        if !command.text().is_empty() {
            menu = menu
                .menu("Rerun Command", run(Choice::Rerun))
                .separator()
                .menu("Copy Command", run(Choice::CopyCommand));
        }
        if command.printed() {
            menu = menu
                .menu("Copy Command and Output", run(Choice::CopyBoth))
                .menu("Copy Output", run(Choice::CopyOutput))
                .menu("Copy Output as HTML", run(Choice::CopyHtml));
        }
        if !command.text().is_empty() || command.printed() {
            menu = menu.separator();
        }
        let command = |id| Box::new(Cmd(id));
        menu.menu(
            "Run Recent Command",
            command("workbench.action.terminal.runRecentCommand"),
        )
        .menu(
            "Go To Recent Directory",
            command("workbench.action.terminal.goToRecentDirectory"),
        )
        .separator()
        .menu("Learn About Shell Integration", run(Choice::Learn))
    }

    /// Each click in the list counts at once.
    pub(in crate::workbench) fn toggle_place_of_signs(
        &mut self,
        ix: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.choices.get(ix).map(|choice| choice.index) else {
            return;
        };
        let Some(Picker::Signs(Places(on))) = &mut self.picker else {
            return;
        };
        if !on.remove(&row) {
            on.insert(row);
        }
        self.selected = ix;
        let next = Places(on.clone()).setting();
        self.set_preference(false, PLACES, json!(next), cx);
        cx.notify();
    }

    pub(super) fn sticky_menu(&self) -> NativeMenu {
        let on = *self.settings.get(STICKY, "") != false;
        let toggle = Box::new(Cmd("workbench.action.terminal.toggleStickyScroll"));
        NativeMenu::new().menu_with_check("Toggle Sticky Scroll", on, toggle)
    }

    pub(super) fn toggle_terminal_sticky(&mut self, cx: &mut Context<Self>) {
        let on = *self.settings.get(STICKY, "") != false;
        self.set_preference(false, STICKY, json!(!on), cx);
    }

    pub(super) fn fix_menu(&self, id: Id, cx: &gpui::App) -> NativeMenu {
        let pane = self.terminals.panes.get(&id);
        let fixes = pane.map_or(&[][..], |pane| pane.terminal.read(cx).fixes());
        let mut menu = NativeMenu::new();
        for (ix, fix) in fixes.iter().enumerate() {
            menu = menu.menu(fix.label(), Box::new(SignAction(id, Choice::Fix(ix))));
        }
        menu
    }

    /// Open the menu of the lamp. False if there is none.
    pub(super) fn show_shell_fixes(&self, id: Id, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(pane) = self.terminals.panes.get(&id) else {
            return false;
        };
        let term = pane.terminal.read(cx);
        if term.fixes().is_empty() {
            return false;
        }
        let place = term.lamp_place();
        self.fix_menu(id, cx).show(place, w, cx);
        true
    }

    /// Output can invent what the command was.
    fn ask_to_rerun(&mut self, id: Id, command: String, cx: &mut Context<Self>) {
        let ask = format!("Do you want to run the command: {command}");
        let text = Text::plain(phrase(&ask));
        let answers = [("Yes", Some((id, command))), ("No", None)];
        let buttons = answers.map(|(label, command)| Button {
            label: phrase(label).into_owned(),
            act: Act::Rerun(command),
        });
        let notice = Notice::new(Level::Info, text).with_buttons(buttons.into());
        self.post(notice, cx);
    }

    pub(in crate::workbench) fn rerun(
        &mut self,
        id: Id,
        command: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(term) = self.terminals.panes.get(&id).map(|p| p.terminal.clone()) else {
            return;
        };
        term.update(cx, |term, cx| term.run_command(command, true, cx));
        w.focus(&term.focus_handle(cx), cx);
    }

    pub(in crate::workbench) fn sign_action(
        &mut self,
        action: &SignAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let SignAction(id, choice) = *action;
        let Some(term) = self.terminals.panes.get(&id).map(|p| p.terminal.clone()) else {
            return;
        };
        let command = term.read(cx).chosen_command();
        let copy = |text: Option<String>, cx: &mut Context<Self>| {
            if let Some(text) = text.filter(|text| !text.is_empty()) {
                clipboard::put(ClipboardItem::new_string(text), cx);
            }
        };
        let output = |command: &Command, cx: &gpui::App| term.read(cx).output(command);
        match (choice, command) {
            (Choice::Learn, _) => crate::external::open(HELP, cx),
            (Choice::Places, _) => {
                let places = Places::new(self.settings.get(PLACES, ""));
                self.pick(Picker::Signs(places), w, cx);
            }
            (Choice::Fix(ix), _) => {
                let fix = term.read(cx).fixes().get(ix).cloned();
                match fix {
                    Some(Fix::Run(command)) => {
                        term.update(cx, |term, cx| term.run_command(command, true, cx));
                    }
                    Some(Fix::Open(link)) => {
                        self.open_page(&link, sites::From::Elsewhere, false, w, cx);
                    }
                    None => return,
                }
                w.focus(&term.focus_handle(cx), cx);
            }
            (Choice::Rerun, Some(command)) => {
                let text = command.text().to_owned();
                match command.trusted {
                    true => self.rerun(id, text, w, cx),
                    false => self.ask_to_rerun(id, text, cx),
                }
            }
            (Choice::CopyCommand, Some(command)) => copy(Some(command.text().to_owned()), cx),
            (Choice::CopyOutput, Some(command)) => copy(output(&command, cx), cx),
            (Choice::CopyHtml, Some(command)) => {
                let html = term.read(cx).output_html(&command, cx);
                self.copy_html(html, output(&command, cx), cx);
            }
            (Choice::CopyBoth, Some(command)) => {
                let both = output(&command, cx).map(|output| match command.text() {
                    "" => output,
                    text => format!("{text}\n{output}"),
                });
                copy(both, cx);
            }
            (_, None) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_places_of_signs_are_the_setting() {
        for now in ["both", "gutter", "overviewRuler", "never"] {
            assert_eq!(Places::new(&json!(now)).setting(), now);
        }
        assert_eq!(Places::new(&Value::Null).setting(), "both");
        assert_eq!(Places::new(&json!("gutter")).0, [GUTTER].into());
        let mut titles = vec![];
        Places::new(&Value::Null).choices(|_, title, _| titles.push(title.to_owned()));
        assert_eq!(titles.len(), 2);
    }
}
