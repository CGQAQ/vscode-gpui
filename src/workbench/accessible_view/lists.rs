//! The lists that open from the view: places in the text, and the commands of
//! a help.
use super::*;
use crate::host::PickItem;

/// Lists of extensions count from the other end.
const SYMBOLS: u64 = u64::MAX - 18;
const COMMANDS_OF_HELP: u64 = u64::MAX - 19;

pub(in crate::workbench) fn is_pick(request: u64) -> bool {
    matches!(request, SYMBOLS | COMMANDS_OF_HELP)
}

fn item(handle: usize, label: String) -> PickItem {
    PickItem {
        handle,
        label,
        ..Default::default()
    }
}

impl Workbench {
    fn read_symbols(&self) -> Vec<symbols::Symbol> {
        let Some(shown) = &self.accessible.shown else {
            return vec![];
        };
        match &shown.terminal {
            Some(source) => {
                let commands = source.plain.commands.iter();
                let symbol = |(line, name): &(usize, String)| symbols::Symbol {
                    name: name.clone(),
                    line: *line,
                };
                commands.map(symbol).collect()
            }
            None => symbols::find(&shown.page().text),
        }
    }

    fn list_in_view(
        &mut self,
        request_id: u64,
        placeholder: &str,
        items: Vec<PickItem>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picker = Picker::Extension {
            request_id,
            title: None,
            placeholder: Some(placeholder.to_owned()),
            checked: None,
            items: Some(items),
            input: Default::default(),
        };
        self.open_extension_input(picker, None, w, cx);
    }

    pub(super) fn list_places(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let items = self.read_symbols().into_iter().map(|symbol| symbol.name);
        let items: Vec<_> = items.enumerate().map(|(ix, name)| item(ix, name)).collect();
        if items.is_empty() {
            return self.announce("There is no place to go to.", cx);
        }
        self.list_in_view(SYMBOLS, "Type to search for a place", items, w, cx);
    }

    pub(super) fn list_help_commands(
        &mut self,
        assigned: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shown) = &self.accessible.shown else {
            return;
        };
        // The commands without a key are behind the others.
        let [with, without] = &shown.commands;
        let (ids, before) = match assigned {
            true => (with, 0),
            false => (without, with.len()),
        };
        let items: Vec<_> = (ids.iter().enumerate())
            .map(|(ix, id)| {
                let title = self.command_title(id).unwrap_or(id);
                item(before + ix, title.to_owned())
            })
            .collect();
        if items.is_empty() {
            let text = match assigned {
                true => "No command of this help has a key.",
                false => "All commands of this help have a key.",
            };
            return self.announce(text, cx);
        }
        let placeholder = "Select a command to choose its key";
        self.list_in_view(COMMANDS_OF_HELP, placeholder, items, w, cx);
    }

    /// Whether the chosen row belongs to one of these lists.
    pub(in crate::workbench) fn picked_in_view(
        &mut self,
        request: u64,
        item: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !is_pick(request) {
            return false;
        }
        self.focus_again(w, cx);
        let Some(item) = item else {
            return true;
        };
        if request == SYMBOLS {
            if let Some(symbol) = self.read_symbols().get(item)
                && let Some(shown) = &self.accessible.shown
            {
                shown.go_to(symbol.line, cx);
                self.announce(symbol.name.clone(), cx);
            }
        } else if let Some(shown) = &self.accessible.shown
            && let Some(id) = shown.commands.iter().flatten().nth(item).cloned()
        {
            self.close_accessible(false, w, cx);
            self.configure_keys(&id, w, cx);
        }
        true
    }
}
