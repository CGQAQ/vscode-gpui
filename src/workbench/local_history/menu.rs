//! What can be done with an entry, from the Timeline or as a command that
//! lets the user choose one first.
use super::*;

const PREFIX: &str = "workbench.action.localHistory.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Action {
    CompareFile,
    ComparePrevious,
    CompareSelected,
    Select,
    Open,
    Restore,
    Reveal,
    Rename,
    Delete,
}

/// The menu of a row, in groups.
const MENU: &[&[Action]] = &[
    &[Action::CompareFile, Action::ComparePrevious],
    &[Action::CompareSelected, Action::Select],
    &[Action::Open, Action::Restore],
    &[Action::Reveal],
    &[Action::Rename, Action::Delete],
];

impl Action {
    fn find(id: &str) -> Option<Self> {
        Some(match id.strip_prefix(PREFIX)? {
            "compareWithFile" => Self::CompareFile,
            "compareWithPrevious" => Self::ComparePrevious,
            "compareWithSelected" => Self::CompareSelected,
            "selectForCompare" => Self::Select,
            "open" => Self::Open,
            "restore" => Self::Restore,
            "revealInOS" => Self::Reveal,
            "rename" => Self::Rename,
            "delete" => Self::Delete,
            _ => return None,
        })
    }

    fn title(self) -> &'static str {
        match self {
            Self::CompareFile => "Compare with File",
            Self::ComparePrevious => "Compare with Previous",
            Self::CompareSelected => "Compare with Selected",
            Self::Select => "Select for Compare",
            Self::Open => "Show Contents",
            Self::Restore => "Restore Contents",
            Self::Reveal => file_commands::REVEAL_TITLE,
            Self::Rename => "Rename",
            Self::Delete => "Delete",
        }
    }

    fn prompt(self) -> &'static str {
        match self {
            Self::CompareFile | Self::Open => "Select the local history entry to open",
            Self::ComparePrevious => {
                "Select the local history entry to compare with the one before it"
            }
            Self::CompareSelected => "Select the local history entry to compare with",
            Self::Select => "Select the local history entry to compare another one with",
            Self::Restore => "Select the local history entry to restore",
            Self::Reveal => "Select the local history entry to show on disk",
            Self::Rename => "Select the local history entry to rename",
            Self::Delete => "Select the local history entry to delete",
        }
    }
}

/// A choice in the menu of the Timeline. The entries are those of the time
/// when it opened, not what is in the same place later.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct HistoryCommand {
    action: Action,
    entries: Vec<Entry>,
}

#[cfg(feature = "smoke")]
impl HistoryCommand {
    /// What a click in the native menu sends.
    pub fn probe(id: &str, entry: Entry) -> Self {
        Self {
            action: Action::find(&format!("{PREFIX}{id}")).unwrap(),
            entries: vec![entry],
        }
    }
}

pub(in crate::workbench) fn context_menu(entries: Vec<Entry>, compared: bool) -> NativeMenu {
    let mut menu = NativeMenu::new();
    let several = entries.len() > 1;
    let mut first = true;
    for group in MENU {
        let shown = group.iter().filter(|action| match action {
            Action::Delete => true,
            Action::CompareSelected => compared && !several,
            _ => !several,
        });
        for (index, &action) in shown.enumerate() {
            if index == 0 && !std::mem::take(&mut first) {
                menu = menu.separator();
            }
            let entries = entries.clone();
            menu = menu.menu(action.title(), Box::new(HistoryCommand { action, entries }));
        }
    }
    menu
}

/// The lists and boxes of these commands.
pub(in crate::workbench) enum Menu {
    Files { action: Action, files: Vec<PathBuf> },
    Entries { action: Action, entries: Vec<Entry> },
    Create { path: PathBuf, prompt: String },
    Rename(Entry),
}

impl Menu {
    pub fn title(&self) -> Option<&'static str> {
        match self {
            Self::Create { .. } => Some("Create Local History Entry"),
            Self::Rename(_) => Some("Rename Local History Entry"),
            _ => None,
        }
    }

    pub fn prompt(&self) -> &str {
        match self {
            Self::Files { .. } => "Select the file to show local history for",
            Self::Entries { action, .. } => action.prompt(),
            Self::Create { prompt, .. } => prompt,
            Self::Rename(_) => "Enter the new name of the local history entry",
        }
    }

    /// A name is typed here. A click beside the box does not lose it.
    pub fn is_input(&self) -> bool {
        self.title().is_some()
    }

    /// Several entries can be opened one after the other.
    pub fn stays_open(&self) -> bool {
        matches!(
            self,
            Self::Entries {
                action: Action::CompareFile | Action::ComparePrevious | Action::Open,
                ..
            }
        )
    }

    pub fn glyph(&self) -> Option<&'static [u8]> {
        matches!(self, Self::Entries { .. }).then(|| icons::drawn(GLYPH))
    }

    pub fn choices(&self, project: &workspace::Project, mut add: impl FnMut(usize, &str, &str)) {
        match self {
            Self::Files { files, .. } => {
                for (index, path) in files.iter().enumerate() {
                    let folder = path.parent().map(|dir| project.relative(dir));
                    let folder = folder.unwrap_or_default().display().to_string();
                    add(index, &name(path), &folder);
                }
            }
            Self::Entries { entries, .. } => {
                for (index, entry) in entries.iter().enumerate() {
                    let detail = format!("{}{}", entry.date(), entry.former_label(project));
                    add(index, entry.label(), &detail);
                }
            }
            Self::Create { .. } | Self::Rename(_) => {}
        }
    }

    pub fn submit(
        self,
        item: Option<usize>,
        query: &str,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        match self {
            Self::Files { action, files } => {
                if let Some(path) = item.and_then(|index| files.get(index)) {
                    app.choose_entry(action, path, w, cx);
                }
            }
            Self::Entries { action, entries } => {
                if let Some(entry) = item.and_then(|index| entries.get(index)) {
                    let how = How::default();
                    app.run_history(action, vec![entry.clone()], how, w, cx);
                }
            }
            Self::Create { path, .. } => app.create_history(&path, query, cx),
            Self::Rename(entry) => app.rename_history(&entry, query, cx),
        }
    }
}

/// How an entry was chosen.
#[derive(Clone, Copy, Default, PartialEq)]
pub(in crate::workbench) struct How {
    /// The name can be typed in the row of the Timeline.
    pub inline: bool,
    /// The list stays in front.
    pub aside: bool,
}

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, FIND | CLEAR | CREATE | RESTORE_SHOWN) || Action::find(id).is_some()
}

impl Workbench {
    /// Whether the command list has this command. Entries can be deleted
    /// after local history was turned off.
    pub(in crate::workbench) fn history_available(&self, id: &str) -> bool {
        let key = "workbench.localHistory.enabled";
        match id {
            CLEAR => true,
            _ if self.settings.at(None, key, "") == false => false,
            RESTORE_SHOWN => self.shown_history().is_some(),
            CREATE => self.history_file().is_some(),
            _ => true,
        }
    }

    pub(in crate::workbench) fn history_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            FIND => return self.choose_file(Action::CompareFile, w, cx),
            CLEAR => return self.clear_history(w, cx),
            CREATE => return self.name_history(w, cx),
            RESTORE | RESTORE_SHOWN => {
                if let Some(shown) = self.shown_history() {
                    let entry = shown.entry.clone();
                    return self.ask_restore(entry, w, cx);
                }
                if id == RESTORE_SHOWN {
                    return self.message("info", "Open a local history entry first.", cx);
                }
            }
            _ => {}
        }
        let Some(action) = Action::find(id) else {
            return;
        };
        if action == Action::CompareSelected && self.local_history.compared.is_none() {
            let text = "Use Select for Compare on another entry first.";
            return self.message("info", text, cx);
        }
        // The keyboard is on rows of the Timeline.
        if self.timeline.focus.is_focused(w) {
            let entries = self.timeline.selected_entries();
            if entries.len() == 1 || (entries.len() > 1 && action == Action::Delete) {
                let how = How {
                    inline: true,
                    ..Default::default()
                };
                return self.run_history(action, entries, how, w, cx);
            }
        }
        match self.history_file() {
            Some(path) if self.has_history(&path) => self.choose_entry(action, &path, w, cx),
            _ => self.choose_file(action, w, cx),
        }
    }

    pub(in crate::workbench) fn run_history_menu(
        &mut self,
        command: &HistoryCommand,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let how = How {
            inline: true,
            ..Default::default()
        };
        self.run_history(command.action, command.entries.clone(), how, w, cx);
    }

    pub(in crate::workbench) fn run_history(
        &mut self,
        action: Action,
        entries: Vec<Entry>,
        how: How,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action == Action::Delete {
            return self.ask_delete_history(entries, w, cx);
        }
        let Some(entry) = entries.into_iter().next() else {
            return;
        };
        match action {
            Action::CompareFile => self.open_history(entry, With::File, how.aside, w, cx),
            Action::ComparePrevious => self.open_history(entry, With::Previous, how.aside, w, cx),
            Action::CompareSelected => {
                if let Some(other) = self.local_history.compared.clone() {
                    self.open_history(entry, With::Entry(Box::new(other)), how.aside, w, cx);
                }
            }
            Action::Select => self.local_history.compared = Some(entry),
            Action::Open => self.open_history(entry, With::Nothing, how.aside, w, cx),
            Action::Restore => self.ask_restore(entry, w, cx),
            Action::Reveal => {
                match self.history_store().and_then(|s| s.location(&entry)) {
                    Ok(path) => self.reveal_in_system(path, cx),
                    Err(err) => self.message("warn", err.to_string(), cx),
                };
            }
            Action::Rename if how.inline && self.timeline.has(&entry) => {
                self.edit_history(entry, w, cx)
            }
            Action::Rename => {
                let label = entry.label().to_owned();
                let picker = Picker::LocalHistory(Box::new(Menu::Rename(entry)));
                self.pick_with_query(picker, &label, w, cx);
                self.query.update(cx, |query, cx| {
                    query.set_selected_range(0..label.len(), cx);
                });
            }
            Action::Delete => {}
        }
    }

    /// Open the chosen entry behind the list.
    pub(in crate::workbench) fn open_history_aside(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Picker::LocalHistory(menu)) = &self.picker else {
            return;
        };
        let Menu::Entries { action, entries } = menu.as_ref() else {
            return;
        };
        let entry = self.choices.get(ix).and_then(|c| entries.get(c.index));
        if let Some(entry) = entry.cloned() {
            let how = How {
                aside: true,
                ..Default::default()
            };
            self.run_history(*action, vec![entry], how, w, cx);
        }
    }

    /// The file of the active editor.
    fn history_file(&self) -> Option<PathBuf> {
        let tab = self.front_tab()?;
        match tab {
            Tab::Diff(diff, _) => diff.timeline_path.clone().or_else(|| diff.modified_path()),
            Tab::Images(pair) => pair.origin.timeline.clone().or_else(|| pair.file()),
            Tab::Virtual(doc) => doc.history.as_ref().map(|shown| shown.entry.path.clone()),
            tab => tab.decoration_path().map(Path::to_owned),
        }
    }

    fn visible_entries(&self, path: &Path) -> Result<Vec<Entry>> {
        let mut entries = self.history_for(path)?.entries(path)?;
        entries.retain(|entry| self.history_visible(entry));
        Ok(entries)
    }

    fn has_history(&self, path: &Path) -> bool {
        self.visible_entries(path).is_ok_and(|e| !e.is_empty())
    }

    /// The files with entries. Those that were open last come first.
    fn files_with_history(&self) -> Result<Vec<PathBuf>> {
        let entries = self.history_store()?.list()?;
        let mut rest = entries
            .iter()
            .filter(|entry| self.history_visible(entry))
            .map(|entry| entry.path.clone())
            .collect::<std::collections::BTreeSet<_>>();
        let mut files = Vec::new();
        for path in self.quick.recent_files() {
            if rest.remove(path) {
                files.push(path.to_owned());
            }
        }
        files.extend(rest);
        Ok(files)
    }

    fn choose_file(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let files = match self.files_with_history() {
            Ok(files) => files,
            Err(err) => return self.message("warn", err.to_string(), cx),
        };
        if files.is_empty() {
            return self.message(
                "info",
                "No local history yet. Save a workspace text file to record an entry.",
                cx,
            );
        }
        let menu = Menu::Files { action, files };
        self.pick(Picker::LocalHistory(Box::new(menu)), w, cx);
        self.look_for_lost(cx);
    }

    /// Some files in the open list have another name now.
    pub(super) fn list_files_again(&mut self, cx: &mut Context<Self>) {
        let now = self.files_with_history();
        if let Some(Picker::LocalHistory(menu)) = &mut self.picker
            && let Menu::Files { files, .. } = menu.as_mut()
            && let Ok(now) = now
        {
            *files = now;
            self.filter(cx);
        }
    }

    fn choose_entry(
        &mut self,
        action: Action,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.visible_entries(path) {
            Ok(entries) if !entries.is_empty() => {
                let menu = Menu::Entries { action, entries };
                self.pick(Picker::LocalHistory(Box::new(menu)), w, cx);
            }
            Ok(_) => self.message("info", "This file has no local history.", cx),
            Err(err) => self.message("warn", err.to_string(), cx),
        }
    }

    fn name_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.history_file() else {
            return self.message("info", "Open a file to create a local history entry.", cx);
        };
        if let Err(err) = self.history_text(&path) {
            return self.message("warn", err.to_string(), cx);
        }
        let prompt = format!(
            "Enter the new name of the local history entry for '{}'",
            name(&path)
        );
        let menu = Menu::Create { path, prompt };
        self.pick(Picker::LocalHistory(Box::new(menu)), w, cx);
    }

    /// The saved text of a file that local history may keep.
    fn history_text(&self, path: &Path) -> Result<(Store, String)> {
        let store = self.history_for(path)?;
        ensure!(
            self.history_enabled(path),
            "Local history does not keep this file."
        );
        let text = store.current(path)?;
        ensure!(
            self.history_size_allowed(path, text.len()),
            "This file is larger than the setting workbench.localHistory.maxFileSize allows."
        );
        Ok((store, text))
    }

    fn create_history(&mut self, path: &Path, name: &str, cx: &mut Context<Self>) {
        if name.is_empty() {
            return;
        }
        let result = self.history_text(path).and_then(|(store, text)| {
            let version = store::Version {
                event: Event::Created,
                name: Some(name),
                text: &text,
            };
            let kept = store.add(path, &[version])?;
            ensure!(kept, "Local history does not keep this file.");
            Ok(())
        });
        if let Err(err) = result {
            return self.message("warn", err.to_string(), cx);
        }
        self.history_changed();
        cx.notify();
    }

    fn rename_history(&mut self, entry: &Entry, name: &str, cx: &mut Context<Self>) {
        if name.is_empty() || name == entry.label() {
            return;
        }
        match self.history_store().and_then(|s| s.rename(entry, name)) {
            Ok(renamed) => {
                let compared = &mut self.local_history.compared;
                if compared.as_ref().is_some_and(|old| old.same(entry)) {
                    *compared = Some(renamed);
                }
                self.history_changed();
                cx.notify();
            }
            Err(err) => self.message("warn", err.to_string(), cx),
        }
    }

    fn ask_delete_history(&mut self, entries: Vec<Entry>, w: &mut Window, cx: &mut Context<Self>) {
        let question = match entries.as_slice() {
            [] => return,
            [entry] => format!(
                "Do you want to delete the local history entry of '{}' from {}?",
                name(&entry.path),
                entry.date()
            ),
            _ => format!(
                "Do you want to delete {} local history entries?",
                entries.len()
            ),
        };
        let store = match self.workspace_history() {
            Ok(store) => store,
            Err(err) => return self.message("warn", err.to_string(), cx),
        };
        let confirm = w.ask(
            PromptLevel::Warning,
            &question,
            Some("This action is irreversible!"),
            &["Cancel", "Delete"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(confirm.await, Ok(1)) {
                return;
            }
            let _ = this.update_here(cx, |app, w, cx| {
                let result = app.workspace_history().and_then(|current| {
                    ensure!(
                        current.belongs_to(&store),
                        "Workspace changed. Review again."
                    );
                    current.delete(&entries)
                });
                if let Err(err) = result {
                    app.message("warn", err.to_string(), cx);
                }
                let compared = &mut app.local_history.compared;
                if compared
                    .as_ref()
                    .is_some_and(|old| entries.iter().any(|entry| entry.same(old)))
                {
                    *compared = None;
                }
                app.history_changed();
                app.close_entries(&entries, w, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Type the name in the row of the Timeline.
    fn edit_history(&mut self, entry: Entry, w: &mut Window, cx: &mut Context<Self>) {
        let label = entry.label().to_owned();
        self.timeline.reveal(&entry);
        self.local_history.input.update(cx, |input, cx| {
            input.set_value(label.clone(), w, cx);
            input.focus(w, cx);
            input.set_selected_range(0..label.len(), cx);
        });
        self.local_history.edit = Some(entry);
        cx.notify();
    }

    fn finish_name(&mut self, keep: bool, cx: &mut Context<Self>) {
        if let Some(entry) = self.local_history.edit.take() {
            if keep {
                let name = self.local_history.input.read(cx).value();
                self.rename_history(&entry, &name, cx);
            }
            cx.notify();
        }
    }

    /// Keys of the name in a row.
    pub(in crate::workbench) fn history_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.local_history.edit.is_none()
            || !self.local_history.input.focus_handle(cx).is_focused(w)
        {
            return false;
        }
        match event.keystroke.key.as_str() {
            "enter" => self.finish_name(true, cx),
            "escape" => self.finish_name(false, cx),
            _ => return false,
        }
        w.focus(&self.timeline.focus, cx);
        true
    }
}

impl Memory {
    pub fn new(w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let input = cx.new(|cx| InputState::new(w, cx));
        // The name stays open while another program is in front.
        cx.on_blur(&input.focus_handle(cx), w, |app, w, cx| {
            if w.is_window_active() && !view::popup_menu::is_open(w, cx) {
                app.finish_name(true, cx);
            }
        })
        .detach();
        Self {
            revision: Default::default(),
            compared: None,
            edit: None,
            input,
            opening: None,
            look: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_has_a_command() {
        for action in MENU.iter().copied().flatten() {
            let command = COMMANDS
                .iter()
                .find(|(id, _, _)| Action::find(id) == Some(*action));
            let (id, title, _) = command.unwrap();
            assert!(handles(id));
            assert!(title.starts_with("Local History: "), "{title}");
        }
        assert!(handles(FIND) && handles(CREATE) && handles(CLEAR) && handles(RESTORE_SHOWN));
        assert!(!handles("workbench.action.localHistory.other"));
    }
}
