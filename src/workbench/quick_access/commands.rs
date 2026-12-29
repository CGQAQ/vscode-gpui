//! Commands by name. The ones that ran before come first.
use super::*;

/// A command that can run now.
struct Entry<'a> {
    /// Where the palette finds it: first the native commands, then the ones
    /// of extensions.
    index: usize,
    id: &'a str,
    title: &'a str,
    keys: String,
}

/// Whether the ones that many people need have a group of their own.
const SUGGESTS: &str = "workbench.commandPalette.experimental.suggestCommands";

const RECENT: &str = "recently used";
const COMMON: &str = "commonly used";
const SIMILAR: &str = "similar commands";
const OTHER: &str = "other commands";

/// What almost everybody needs, by the names in VS Code.
const SUGGESTED: [&str; 12] = [
    "workbench.action.files.openFile",
    "workbench.action.files.openFolder",
    "workbench.action.quickOpen",
    "workbench.action.gotoLine",
    "editor.action.commentLine",
    "editor.action.formatDocument",
    "editor.action.rename",
    "workbench.view.extensions",
    "workbench.action.terminal.new",
    "workbench.action.selectTheme",
    "workbench.action.openSettings",
    "workbench.action.openGlobalKeybindings",
];

/// Which group a command belongs to, and its place there.
#[derive(Debug, PartialEq, PartialOrd)]
enum Rank {
    Used(usize),
    Common(String),
    Name(bool, String),
    Similar(f64),
}

impl Rank {
    fn group(&self) -> &'static str {
        match self {
            Self::Used(_) => RECENT,
            Self::Common(_) => COMMON,
            Self::Name(..) => OTHER,
            Self::Similar(_) => SIMILAR,
        }
    }
}

/// What the text finds, in order: the entry, its rank and the marks.
/// `english` has the titles in English if the ones here are not.
fn arrange(
    typed: &str,
    entries: &[(&str, &str)],
    english: &[&str],
    used: &[String],
    common: &[&str],
) -> Vec<(usize, Rank, Marks)> {
    let typed = typed.trim();
    let exact = |id: &str| id == typed || menus::user::alias(typed) == Some(id);
    let mut found = vec![];
    let mut rest = vec![];
    for (ix, (id, title)) in entries.iter().enumerate() {
        let plain = english.get(ix).copied().unwrap_or(title);
        let marks = match fuzzy::words(typed, title) {
            Some(marks) => marks,
            None if !typed.is_empty() && exact(id) => vec![],
            // As in VS Code, the English names find commands too.
            None if fuzzy::words(typed, plain).is_some() => vec![],
            None => {
                rest.push(ix);
                continue;
            }
        };
        let rank = match used.iter().position(|old| old == id) {
            Some(place) => Rank::Used(place),
            None if common.contains(id) => Rank::Common(title.to_lowercase()),
            None => Rank::Name(plain.starts_with("Developer: "), title.to_lowercase()),
        };
        found.push((ix, rank, marks));
    }
    if typed.chars().count() >= 3 {
        let titles: Vec<_> = rest.iter().map(|ix| entries[*ix].1).collect();
        let similar = similar::best(typed, &titles);
        found.extend(
            (similar.into_iter())
                .map(|(place, score)| (rest[place], Rank::Similar(-score), vec![])),
        );
    }
    // The whole name wins over a longer one that ran before.
    let whole = |ix: usize| !entries[ix].1.eq_ignore_ascii_case(typed);
    found
        .sort_by(|a, b| (whole(a.0).cmp(&whole(b.0))).then_with(|| a.1.partial_cmp(&b.1).unwrap()));
    found
}

impl Workbench {
    pub(in crate::workbench) fn remember_palette_focus(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = self.binding_focus(w, cx);
        self.contributions.palette_focus = focus;
        self.contributions.palette_keys = menus::user::Keys::new(self, focus, w, cx);
    }

    pub(super) fn list_commands(&mut self, text: &str, cx: &mut Context<Self>) {
        let typed = text.strip_prefix('>').unwrap_or(text);
        let mut entries = vec![];
        // The titles in English of commands from the host.
        let mut english = std::collections::HashMap::new();
        for (index, (id, title, key)) in COMMANDS.iter().enumerate() {
            if self.comment_command_available(id, cx)
                && let Some(title) = self.palette_title(id, title, cx)
            {
                let key = (self.terminal_palette_key(id, cx))
                    .or_else(|| notebook::key_of(id, cx))
                    .unwrap_or(key);
                let keys = self.palette_shortcut(id, key, cx);
                entries.push(Entry {
                    index,
                    id,
                    title,
                    keys,
                });
            }
        }
        for (i, (cmd, key)) in self.palette_entries(cx).enumerate() {
            if let Some(title) = &cmd.english {
                english.insert(entries.len(), title.as_str());
            }
            entries.push(Entry {
                index: COMMANDS.len() + i,
                id: &cmd.id,
                title: &cmd.title,
                keys: key.unwrap_or_default().to_owned(),
            });
        }
        let names: Vec<_> = entries.iter().map(|e| (e.id, e.title)).collect();
        let english: Vec<_> = match locale::foreign() {
            true => (entries.iter().enumerate())
                .map(|(ix, e)| match COMMANDS.get(e.index) {
                    Some(own) => own.1,
                    None => english.get(&ix).copied().unwrap_or(e.title),
                })
                .collect(),
            false => vec![],
        };
        let common = match self.settings.get(SUGGESTS, "") == true {
            true => SUGGESTED
                .map(|id| menus::user::alias(id).unwrap_or(id))
                .to_vec(),
            false => vec![],
        };
        let used = &self.quick.stored.commands;
        let found = arrange(typed, &names, &english, used, &common);
        let mut titles = std::collections::HashMap::<_, usize>::new();
        for (ix, _, _) in &found {
            *titles.entry(entries[*ix].title).or_default() += 1;
        }
        let mut list = List::default();
        let mut group = None;
        for (ix, rank, marks) in found {
            let entry = &entries[ix];
            // The id tells commands with the same name apart.
            let detail = if titles[entry.title] > 1 {
                entry.id
            } else {
                ""
            };
            list.add(Row::Note, entry.title, detail);
            let choice = list.last();
            choice.index = entry.index;
            choice.marks = marks;
            choice.keys = entry.keys.clone();
            if group != Some(rank.group()) {
                group = Some(rank.group());
                choice.group = group.map(Into::into);
            }
        }
        // One group needs no name, unless it says something about its rows.
        let groups = list.choices.iter().filter(|c| c.group.is_some()).count();
        if groups == 1 && group == Some(OTHER) {
            list.choices[0].group = None;
        }
        self.show_rows(list, cx);
    }

    /// The name in the palette, or nothing while the command makes no sense.
    pub(in crate::workbench) fn palette_title(
        &self,
        id: &str,
        title: &'static str,
        cx: &App,
    ) -> Option<&'static str> {
        let tab = self.tabs.get(self.active);
        let diff = self.active_comparison().is_some();
        let hidden = (search_editor::in_editor(id) && !matches!(tab, Some(Tab::Search(_))))
            || (id == replacement::REVIEW
                && (!self.search.replacing || self.search.matches.is_empty()))
            || (id == replacement::CANCEL && !self.search.searching)
            || (id == search_editor::HANDOFF && self.search.matches.is_empty())
            || (browsers::handles(id) && !self.browser_available(id))
            || (find_view::handles(id) && !self.search_available(id))
            || file_commands::hidden(id)
            || id.starts_with("extensions.sort.")
            || gallery::shelves::keys::unlisted(id)
            || self.shelf_missing(id)
            || (id == gallery::commands::CLEAR && self.gallery.blank)
            || (matches!(
                id,
                gallery::manage::ENABLE_HERE | gallery::manage::DISABLE_HERE
            ) && self.gallery.profile.name().is_some())
            || !self.recommend_available(id)
            || self.auto_update_hidden(id)
            || (gallery::releases::handles(id)
                && !(self.current_extension())
                    .is_some_and(|extension| self.release_available(id, &extension)))
            || id == new_file::CREATE
            || accounts::handles(id)
            || !updates::offers(id, cx)
            || (id == sites::TOOLS && crate::webview::draws())
            || self.window_command_hidden(id)
            || id == view::tab_strip::KEEP
            || id == developer::report::TAKE
            || (editor_types::handles(id)
                && !self.editor_type_available()
                && !(id == editor_types::TOGGLE && self.toggles_cells())
                && !(id == editor_types::AS_TEXT && self.compares_editors()))
            || matches!(id, auxiliary::COMPACT_ON | auxiliary::COMPACT_OFF)
            || frame::on_top::hidden(id)
            || frame::tabs::hidden(id)
            || self.hides_bar_command(id)
            || tree_find::handles(id)
            || finder::is_local(id)
            || webviews::handles(id)
            || (id == finder::GO_TO && self.active_finder(cx).is_none())
            || lookalikes::handles(id)
            || list_commands::handles(id)
            || (id == timeline::COMPARE && !self.timeline.comparable())
            || (local_history::handles(id) && !self.history_available(id))
            || (crumbs::handles(id) && !self.offers_crumbs(id))
            || !self.snippets_available(id)
            || id.starts_with("workbench.statusBar.")
            || id.starts_with("workbench.banner.")
            || (self.trust.off && matches!(id, trust::MANAGE | settings::filtered::TRUST))
            || keys::list_only(id)
            || test_view::list_only(id)
            || matches!(id, goto::STOP | search_editor::CLEAN)
            || action_list::handles(id)
            || completions::keys::list_only(id)
            || self.terminal_command_hidden(id, cx)
            || !self.developer.offers(id)
            || clipboard::hides(id, cx)
            || id == linked_editing::CANCEL
            || id == test_tree::GO_TO
            || inline::commands::action(id).is_some()
            || signatures::handles(id)
            || (tests_here::handles(id) && !self.offers_tests_here(id))
            || id == signals::ASK_READER
            || (id == lenses::LIST && !self.offers_lenses())
            || !self.offers_line_hints(id)
            || paste_choices::handles(id)
            || (matches!(id, detection::DETECT | syntax::AGAIN)
                && tab.and_then(Tab::text).is_none())
            || self.hides_window_command(id)
            || (id == parts::banner::SHOW && !self.banner_shown())
            || matches!(id, projects::from_editor::OPEN | windows::TOGGLE_QUESTION)
            || id.starts_with("views.moveView")
            || hovers::keys::card_only(id)
            || !self.color_command_listed(id)
            || (accessible_view::view_only(id) && !self.accessible_offers(id))
            || details::find::handles(id)
            || menus::shortcuts::unlisted(id)
            || id == run_commands::RUN
            || text_history::handles(id)
            || view_parts::handles(id)
            || (menus::shortcuts::handles(id) && self.active_shortcuts().is_none())
            || (id == menu_key::SHOW && tab.and_then(Tab::text).is_none())
            || (code_actions::handles(id) && !self.code_actions.allows(id))
            || quick_diff::needs_view(id)
            || source_control::changes::handles(id)
            || source_control::repositories::acts_inside(id)
            || source_control::graph::acts_inside(id)
            || (diff && quick_diff::handles(id))
            || peek::view_only(id)
            || debug::hidden(id)
            || ports::hidden(id)
            || (id == ports::UNUSED && !self.knows_port_programs())
            || (installs::sides::handles(id) && self.authority().is_none())
            || file_dialogs::local::handles(id)
            || id == empty_hint::HIDE
            || matches!(id, modal::NEXT | modal::PREVIOUS)
            || (modal::handles(id) && !self.offers_modal(id))
            || (halves::handles(id) && !self.offers_halves(id))
            || (id == walkthroughs::BACK && !self.on_welcome_page())
            || playground::scrolls(id)
            || (id == inline::snooze::RESUME && !self.snoozes_inline())
            || !self.debug.offers(id)
            || (repl::handles(id) && !self.console_offers(id))
            || explorer::compact(id).is_some()
            || !self.git_command_listed(id)
            || !self.merge_available(id)
            || !self.comparison_available(id)
            || !self.multi_diff_available(id)
            || !self.problem_command_listed(id)
            || (refactor::handles(id) && !self.refactor_command_listed(id))
            || (saving::conflict::handles(id) && self.active_conflict().is_none())
            || output::hidden(id)
            || self.hides_notice_command(id)
            || self.hides_project_command(id)
            || new_tab::handles(id)
            || !self.task_command_listed(id)
            || !self.image_command_listed(id, cx)
            || !self.pdf_command_listed(id, cx)
            || !self.sizing_available(id)
            || !self.layout_available(id)
            || (arrangement::named::handles(id) && !self.named_layout_available(id))
            || (id != notebook::STICKY && self.hides_cell_command(id))
            || (id == maximized::MAXIMIZE && self.secondary_maximized())
            || (id == maximized::RESTORE && !self.secondary_maximized())
            || id == scroll_lock::HOLD
            || notebook::is_local(id)
            || notebook::is_listed_elsewhere(id)
            || self.hides_settings_command(id)
            || (test_results::needs_peek(id) && self.results.peek.is_none())
            || (test_results::needs_run(id) && self.results.runs.is_empty())
            || (coverage::needs_coverage(id) && !self.coverage.is_open())
            || self.hides_profile_command(id)
            || self.hides_theme_command(id)
            || self.formatters.hide(id)
            || (zen::command(id) && id != zen::TOGGLE && !self.zen_active());
        if hidden {
            return None;
        }
        if let Some(action) = hierarchy::command(id) {
            let page = self.hierarchy.as_ref().map(|view| &view.page);
            if !page.is_some_and(|page| page.allows(action)) {
                return None;
            }
        }
        if let Some(title) = self.title_there(id, title) {
            return Some(title);
        }
        Some(say(match id {
            "navigate.next" if self.active_merge().is_some() => "Go to Next Conflict",
            "navigate.prev" if self.active_merge().is_some() => "Go to Previous Conflict",
            // The commands of comparisons are in the list.
            "navigate.next" | "navigate.prev" | "highlight.trigger" if diff => return None,
            "workbench.action.editor.nextChange" | "workbench.action.editor.previousChange"
                if self.visible_comparison().is_some() =>
            {
                return None;
            }
            coverage::FILTER if !self.coverage.can_filter() => return None,
            coverage::FILTER_EDITOR => {
                let doc = tab.and_then(Tab::doc);
                doc.filter(|doc| self.coverage.editor_filter(doc))?;
                title
            }
            coverage::CLEAR_FILTER if self.coverage.filtered_test().is_none() => return None,
            "git.selectRepository" if self.workspace.project.folders.len() <= 1 => return None,
            _ => title,
        }))
    }

    pub(in crate::workbench) fn palette_id(&self, index: usize, cx: &App) -> Option<String> {
        if let Some((id, _, _)) = COMMANDS.get(index) {
            return Some((*id).to_owned());
        }
        let (cmd, _) = self.palette_entries(cx).nth(index - COMMANDS.len())?;
        Some(cmd.id.clone())
    }

    /// Whether the row can be taken out of the recently used commands.
    pub(super) fn used_command(&self, index: usize, choice: &Choice) -> bool {
        let native = COMMANDS.get(index).map(|entry| entry.0);
        match native {
            Some(id) => self.quick.stored.commands.iter().any(|old| old == id),
            None => {
                let entries = self.extensions.iter().flat_map(|ext| &ext.commands);
                (entries.chain(&self.builtin_commands))
                    .filter(|cmd| cmd.title == choice.title)
                    .any(|cmd| self.quick.stored.commands.contains(&cmd.id))
            }
        }
    }

    fn most_commands(&self) -> usize {
        let most = self.settings.get("workbench.commandPalette.history", "");
        most.as_u64().map_or(50, |most| most as usize)
    }

    pub(in crate::workbench) fn record_command(&mut self, id: &str, cx: &mut Context<Self>) {
        let most = self.most_commands();
        if most > 0 {
            self.change_used(most, |ids| history::used(ids, id), cx);
        }
    }

    pub(super) fn forget_command(&mut self, id: &str, cx: &mut Context<Self>) {
        let most = self.most_commands();
        self.change_used(most, |ids| ids.retain(|old| old != id), cx);
    }

    fn change_used(
        &mut self,
        most: usize,
        change: impl Fn(&mut Vec<String>),
        cx: &mut Context<Self>,
    ) {
        self.change_stored(
            |state| {
                change(&mut state.commands);
                state.commands.truncate(most);
            },
            cx,
        );
    }

    /// Change what all windows share. Without a profile it stays here.
    pub(in crate::workbench) fn change_stored(
        &mut self,
        change: impl Fn(&mut history::Stored),
        cx: &mut Context<Self>,
    ) {
        match settings::profile().and_then(|dir| history::change(&dir, &change)) {
            Ok(state) => self.quick.stored = state,
            Err(error) => {
                change(&mut self.quick.stored);
                self.message(
                    "warn",
                    format!("Quick Open history was not saved: {error:#}"),
                    cx,
                );
            }
        }
        cx.notify();
    }

    /// Ask before the history of commands or of editors is gone.
    pub(in crate::workbench) fn clear_quick_history(
        &mut self,
        commands: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let question = match commands {
            true => "Do you want to clear the history of recently used commands?",
            false => "Do you want to clear the history of recently opened editors?",
        };
        let detail = "This action is irreversible!";
        let buttons = ["Cancel", "Clear"];
        let answer = w.ask(PromptLevel::Warning, question, Some(detail), &buttons, cx);
        cx.spawn(async move |this, cx| {
            if !matches!(answer.await, Ok(1)) {
                return;
            }
            let _ = this.update(cx, |app, cx| match commands {
                true => app.change_used(0, Vec::clear, cx),
                false => app.quick.opened.clear(),
            });
        })
        .detach();
    }

    pub(in crate::workbench) fn configure_keys(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_shortcuts(w, cx);
        let filter = format!("@command:{id}");
        if let Some(Tab::Shortcuts(page)) = self.tabs.get(self.active) {
            let query = page.query.clone();
            query.update(cx, |query, cx| {
                query.replace_all(filter, w, cx);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRIES: [(&str, &str); 7] = [
        ("save", "File: Save"),
        ("saveAll", "File: Save All"),
        ("a", "View: Split Editor Down"),
        ("b", "Developer: Save State"),
        ("quick", "Go to File…"),
        ("c", "View: Close Editor"),
        ("d", "Preferences: Color Theme"),
    ];

    fn found(typed: &str, used: &[&str]) -> Vec<(&'static str, &'static str)> {
        let used: Vec<_> = used.iter().map(|id| (*id).to_owned()).collect();
        (arrange(typed, &ENTRIES, &[], &used, &[]).into_iter())
            .map(|(ix, rank, _)| (ENTRIES[ix].0, rank.group()))
            .collect()
    }

    #[test]
    fn used_commands_come_first_and_developers_last() {
        let all = found("", &["c", "gone", "save"]);
        let ids: Vec<_> = all.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, ["c", "save", "saveAll", "quick", "d", "a", "b"]);
        assert_eq!(all[1].1, RECENT);
        assert_eq!(all[2].1, OTHER);
        let save = [("saveAll", RECENT), ("save", OTHER), ("b", OTHER)];
        assert_eq!(found("save", &["saveAll"]), save);
        // The whole name is what someone means.
        assert_eq!(found("file: save", &["saveAll"])[0].0, "save");
    }

    #[test]
    fn common_commands_come_before_the_others() {
        let used = ["d".to_owned(), "saveAll".to_owned()];
        let common = ["quick", "saveAll", "c", "gone"];
        let found = arrange("", &ENTRIES, &[], &used, &common).into_iter();
        let ids: Vec<_> = found
            .map(|(ix, rank, _)| (ENTRIES[ix].0, rank.group()))
            .collect();
        assert_eq!(ids[..2], [("d", RECENT), ("saveAll", RECENT)]);
        assert_eq!(ids[2..4], [("quick", COMMON), ("c", COMMON)]);
        assert!(ids[4..].iter().all(|(_, group)| *group == OTHER));
        // Each of them is a command of the app.
        for id in SUGGESTED {
            let own = menus::user::alias(id).unwrap_or(id);
            assert!(COMMANDS.iter().any(|(known, ..)| *known == own), "{id}");
        }
    }

    #[test]
    fn english_names_find_commands_in_other_languages() {
        let entries = [("save", "Datei: Speichern"), ("b", "Entwickler: Laden")];
        let english = ["File: Save", "Developer: Load"];
        let found = |typed| {
            let found = arrange(typed, &entries, &english, &[], &[]).into_iter();
            found.map(|(ix, ..)| entries[ix].0).collect::<Vec<_>>()
        };
        assert_eq!(found("speich"), ["save"]);
        assert_eq!(found("save"), ["save"]);
        assert_eq!(found(""), ["save", "b"]);
    }

    #[test]
    fn ids_and_similar_words_find_commands() {
        assert_eq!(found("workbench.action.quickOpen", &[])[0].0, "quick");
        assert_eq!(found("quick", &[]), [("quick", OTHER)]);
        assert_eq!(found("editor split", &[]), [("a", SIMILAR)]);
        assert!(found("zzz", &[]).is_empty());
    }
}
