//! User keybindings come from the profile only. Project files never get to
//! bind arbitrary commands to the user's keystrokes.
use super::*;
use gpui::KeyBindingContextPredicate as Predicate;
use host::conditions::Condition;
use std::{borrow::Cow, collections::HashMap};
mod facts;
mod names;
mod pages;
mod rest;
mod views;
mod window;
pub(super) use facts::Asked;
pub(in crate::workbench) mod shortcuts;

#[derive(Default)]
pub(super) struct Bindings(Vec<Rule>);

struct Rule {
    shortcut: Shortcut,
    when: Option<Clause>,
    remove: bool,
    /// The shortcuts of the app that it removes.
    removes_default: Vec<Vec<KeybindingKeystroke>>,
}

/// The extension host understands every condition. The window knows the simple
/// ones by itself.
struct Clause {
    text: String,
    simple: Option<Predicate>,
}

/// The keys of `keybindings.json` for GPUI. As in VS Code, a plus or a dash is
/// behind a modifier, in any case.
fn chord(key: &str) -> Option<String> {
    let mut strokes = Vec::new();
    for part in key.to_lowercase().split_whitespace() {
        let mut rest = part;
        let mut stroke = String::new();
        while let Some((modifier, next)) = rest.split_once(['+', '-']) {
            if modifier.is_empty() {
                break;
            }
            stroke.push_str(match modifier {
                "meta" | "cmd" | "win" | "super" => "cmd-",
                "ctrl" | "control" => "ctrl-",
                "shift" => "shift-",
                "alt" | "option" => "alt-",
                _ => return None,
            });
            rest = next;
        }
        match rest {
            "" | "ctrl" | "cmd" | "win" | "meta" | "shift" | "alt" => return None,
            _ if rest.starts_with('[') && rest.len() > 1 && !key_places::known(rest) => {
                return None;
            }
            _ => stroke.push_str(rest),
        }
        strokes.push(stroke);
    }
    (!strokes.is_empty()).then(|| strokes.join(" "))
}

pub(in crate::workbench) fn native_keys(key: &str, os: OperatingSystem) -> String {
    if os == OperatingSystem::Mac {
        key.to_owned()
    } else {
        key.replace("cmd-", "ctrl-")
    }
}

// Native text fields keep the platform word keys. Source editors use the
// workbench commands so key presses and extension calls agree on word stops.
pub(super) fn word_key(key: &Keystroke, os: OperatingSystem) -> Option<&'static str> {
    let m = key.modifiers;
    if m.platform || m.function {
        return None;
    }
    let part = match (os, m.alt, m.control) {
        (OperatingSystem::Mac, true, ctrl) => ctrl,
        (OperatingSystem::Mac, _, _) => return None,
        (_, false, true) => false,
        _ => return None,
    };
    Some(match (key.key.as_str(), part, m.shift) {
        ("left", false, false) => "cursorWordLeft",
        ("left", false, true) => "cursorWordLeftSelect",
        ("right", false, false) => "cursorWordEndRight",
        ("right", false, true) => "cursorWordEndRightSelect",
        ("left", true, false) => "cursorWordPartLeft",
        ("left", true, true) => "cursorWordPartLeftSelect",
        ("right", true, false) => "cursorWordPartRight",
        ("right", true, true) => "cursorWordPartRightSelect",
        _ => return None,
    })
}

/// The shortcuts that a command of the app has by itself.
fn default_strokes(id: &str, os: OperatingSystem) -> Vec<Vec<KeybindingKeystroke>> {
    let id = canonical(id);
    let words = ["left", "right"].into_iter().flat_map(|key| {
        [
            "ctrl-",
            "ctrl-shift-",
            "alt-",
            "alt-shift-",
            "ctrl-alt-",
            "ctrl-alt-shift-",
        ]
        .map(|held| parse_strokes(&format!("{held}{key}"), os).unwrap_or_default())
    });
    let words = words.filter(|keys| {
        let one = keys.first().filter(|_| keys.len() == 1);
        one.is_some_and(|key| word_key(key.inner(), os) == Some(id))
    });
    (COMMANDS.iter().map(|(command, _, keys)| (*command, *keys)))
        .chain(shortcuts::extra_keys(os))
        .chain([("commands", "f1")])
        .filter(|(command, _)| *command == id)
        .filter_map(|(_, keys)| parse_strokes(&native_keys(keys, os), os))
        .chain(words)
        .collect()
}

fn normalized(value: &str) -> String {
    value.replace('.', "_dot_")
}

// GPUI understands the boolean/equality subset of VS Code when expressions.
// Keep extensions' own conditions in Code OSS.
fn condition(text: &str) -> Option<Predicate> {
    let expr = normalized(text)
        .replace(['\'', '"'], "")
        .replace("===", "==")
        .replace("!==", "!=");
    Predicate::parse(&expr).ok()
}

/// The shortcuts of the app that a rule takes away.
fn removes_default(
    shortcut: &Shortcut,
    remove: bool,
    os: OperatingSystem,
) -> Vec<Vec<KeybindingKeystroke>> {
    let mut own = default_strokes(&shortcut.binding.id, os);
    own.retain(|keys| remove && keys.starts_with(&shortcut.strokes));
    own
}

impl Rule {
    fn parse(value: &Value, os: OperatingSystem) -> Option<Self> {
        let id = value.get("command")?.as_str()?;
        let remove = id.starts_with('-');
        let binding = Binding {
            id: id.strip_prefix('-').unwrap_or(id).to_owned(),
            args: value.get("args").cloned(),
            enabled: u32::MAX,
            ..Default::default()
        };
        let shortcut = match value.get("key") {
            // Without a key, a command loses all of them.
            None if remove => Shortcut {
                binding,
                strokes: vec![],
                label: String::new(),
            },
            key => {
                let key = chord(key?.as_str()?)?;
                Shortcut::parse(Binding { key, ..binding }, os)?
            }
        };
        let when = match value.get("when") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if s.trim().is_empty() => None,
            Some(Value::String(s)) if s.len() <= 512 => Some(Clause {
                text: s.trim().to_owned(),
                simple: condition(s),
            }),
            _ => return None,
        };
        Some(Self::new(shortcut, when, remove, os))
    }

    fn new(shortcut: Shortcut, when: Option<Clause>, remove: bool, os: OperatingSystem) -> Self {
        Self {
            removes_default: removes_default(&shortcut, remove, os),
            shortcut,
            when,
            remove,
        }
    }

    /// Whether it takes these keys from this command. The first keys of a
    /// shortcut are enough, as in VS Code.
    fn takes(&self, id: &str, strokes: &[KeybindingKeystroke]) -> bool {
        self.remove
            && canonical(&self.shortcut.binding.id) == canonical(id)
            && strokes.starts_with(&self.shortcut.strokes)
    }

    fn applies(&self, ctx: &Keys) -> bool {
        if self.shortcut.binding.owner.is_some() {
            return self.shortcut.holds(ctx);
        }
        self.when.as_ref().is_none_or(|when| {
            let answer = ctx.answers.get(&when.text).filter(|_| ctx.mask != 0);
            match (answer, &when.simple) {
                (Some(answer), _) => ctx.agrees(answer.enabled, &answer.open),
                (None, Some(simple)) => ctx.evaluate(simple) == Some(true),
                (None, None) => false,
            }
        })
    }
}

#[derive(Default)]
pub(in crate::workbench) struct Keys {
    /// The state of the editor, see `menu_mask`.
    pub(super) mask: u32,
    /// What only conditions of extensions ask for.
    facts: Vec<facts::Fact>,
    answers: std::rc::Rc<HashMap<String, host::Answer>>,
    /// Whether the keyboard is in a field.
    typing: bool,
    focus: u16,
    lang: Option<String>,
    extension: Option<String>,
    scheme: Option<String>,
    readonly: bool,
    selection: bool,
    columns: bool,
    tab_moves: bool,
    swapped: bool,
    multiple: bool,
    anchor: bool,
    linked: bool,
    line_hints: bool,
    pasted: bool,
    dropped: bool,
    empty_hint: bool,
    snoozed: bool,
    change: Vec<&'static str>,
    asking: bool,
    wraps: Option<bool>,
    dirty: bool,
    pinned: bool,
    preview: bool,
    // The slot of the active editor and the size of its group.
    slot: Option<(usize, usize)>,
    group: String,
    changes: String,
    change_list: [(&'static str, &'static str); 2],
    changed_files: [(&'static str, &'static str); 2],
    repositories: (String, &'static str),
    chosen_repositories: (String, &'static str),
    /// Whether rows of repositories can close, and whether all are closed.
    repository_rows: (bool, bool),
    graph: source_control::graph::Facts,
    last_group: bool,
    // Whether Go Back and similar commands lead anywhere.
    navigation: Vec<(&'static str, bool)>,
    parts: Vec<(&'static str, &'static str)>,
    merge_layout: Option<&'static str>,
    diff: bool,
    /// Whether the keyboard is in the original side, or in the modified one.
    diff_side: Option<bool>,
    /// A comparison of pictures.
    pair: bool,
    /// The editor for the file, if it is not the one for text.
    custom: Option<String>,
    conflict: bool,
    snippet: bool,
    suggest: completions::keys::Context,
    hover: hovers::keys::Context,
    // What the extensions offer for the active editor.
    offers: [(&'static str, String); 3],
    ports: [(&'static str, String); 2],
    explorer: bool,
    sidebar: bool,
    centered: bool,
    multiple_groups: bool,
    group_empty: bool,
    group_locked: bool,
    maximized: bool,
    in_zen: bool,
    on_top: bool,
    tools: [(&'static str, &'static str); 4],
    panel: bool,
    panel_focus: bool,
    panel_position: &'static str,
    layout: String,
    layouts: bool,
    /// What the app does about a new version, and whether that is a big one.
    update: Option<&'static str>,
    big_update: bool,
    report: bool,
    panel_alignment: &'static str,
    panel_maximized: bool,
    secondary_maximized: bool,
    editors: bool,
    problems: &'static str,
    output: Option<&'static str>,
    watching: bool,
    test_peek: bool,
    test_results: bool,
    can_watch: bool,
    timeline_pair: bool,
    timeline_chosen: bool,
    history_selected: bool,
    search_editor: bool,
    debug_state: Option<&'static str>,
    step_back: bool,
    /// The debugger was attached, can end threads and step into targets.
    debug_can: [bool; 3],
    debug_console: bool,
    point_type: &'static str,
    /// The kinds of the chosen rows in Watch, Call Stack and Loaded Scripts.
    debug_types: [&'static str; 3],
    debug_view: Option<&'static str>,
    formatters: host::Formatters,
    several_profiles: bool,
    temporary_profile: bool,
    views: Vec<(String, String)>,
    terminal_editor: bool,
    terminals: terminals::commands::Keys,
    terminal_editor_focus: bool,
    /// What the Accessible View shows.
    read: Option<String>,
    quick: quick_access::keys::Context,
    notebook: Option<notebook::State>,
    interactive_open: bool,
    has_variables: bool,
    recent_repl: Option<String>,
    /// What the editor is made of: its kind, and the type of a page.
    editor: &'static str,
    page: Option<String>,
    browser_storage: &'static str,
    page_find: [bool; 3],
}

impl Rule {
    fn label(&self) -> &str {
        &self.shortcut.label
    }
}

impl Keys {
    /// Only what buttons and menus know of the editor.
    pub(super) fn state(mask: u32, answers: &std::rc::Rc<HashMap<String, host::Answer>>) -> Self {
        Self {
            mask,
            answers: answers.clone(),
            ..Self::default()
        }
    }

    pub(in crate::workbench) fn new(wb: &Workbench, focus: u16, window: &Window, cx: &App) -> Self {
        let tab = wb.tabs.get(wb.active);
        let doc = tab.and_then(Tab::own_text);
        let state = tab.and_then(Tab::editor).map(|editor| editor.read(cx));
        let provider = match tab {
            Some(Tab::Virtual(doc)) => Some(doc),
            _ => None,
        };
        let path = doc.and_then(|d| d.path.as_deref());
        let mut notebook = wb.notebook_state(window, cx);
        let book = match tab {
            Some(Tab::Notebook(book)) => book.path.as_deref(),
            _ => None,
        };
        if let Some(state) = &mut notebook {
            state.view_type = normalized(&state.view_type);
        }
        let image = match tab {
            Some(Tab::Image(page)) => Some(page.path.as_path()),
            _ => None,
        };
        let typing = focus == 3 && wb.is_typing(window, cx);
        Self {
            mask: wb.menu_mask(if typing { 1 } else { focus }, cx),
            facts: wb.condition_facts(window, cx),
            answers: wb.contributions.answers.clone(),
            typing,
            quick: wb.quick_context(cx),
            focus,
            lang: doc
                .map(|d| normalized(d.language()))
                .or_else(|| provider.map(|d| normalized(&d.language)))
                .or_else(|| notebook.as_ref().map(|s| normalized(&s.language))),
            extension: path
                .or(book)
                .or(image)
                .or_else(|| provider.map(|d| Path::new(&d.title)))
                .and_then(Path::extension)
                .map(|ext| normalized(&format!(".{}", ext.to_string_lossy()))),
            scheme: doc
                .map(|_| if path.is_some() { "file" } else { "untitled" }.to_owned())
                .or_else(|| {
                    provider
                        .and_then(|d| d.uri.split_once(':'))
                        .map(|(s, _)| normalized(s))
                })
                .or_else(|| image.map(|_| "file".to_owned()))
                .or_else(|| {
                    let key = tab.and_then(Tab::text).and_then(Document::key)?;
                    document::scheme(key).map(normalized)
                })
                .or_else(|| match tab? {
                    Tab::Terminal(_) => Some("vscode-terminal".into()),
                    Tab::Browser(_) => Some("vscode-browser".into()),
                    _ => None,
                }),
            readonly: provider.is_some_and(|doc| !doc.writable) || wb.active_readonly().is_some(),
            selection: state.is_some_and(|s| !s.selected_range().is_empty())
                || notebook.as_ref().is_some_and(|s| s.selection)
                || wb
                    .compared_selection(cx)
                    .is_some_and(|(_, selects)| selects),
            tab_moves: wb.tab_focus.on,
            columns: tab
                .and_then(Tab::editor)
                .is_some_and(|editor| wb.selects_columns(editor)),
            swapped: wb.adds_with_secondary(),
            multiple: state.is_some_and(|s| s.selections().len() > 1)
                || notebook.as_ref().is_some_and(|s| s.cursors),
            anchor: tab
                .and_then(Tab::editor)
                .is_some_and(|editor| wb.selection_anchor(editor).is_some()),
            pasted: wb.has_choices(false),
            dropped: wb.has_choices(true),
            line_hints: wb.reads_line_hints(),
            linked: tab
                .and_then(Tab::text_editor)
                .is_some_and(|editor| !wb.linked_names(editor).is_empty()),
            empty_hint: tab
                .and_then(Tab::editor)
                .is_some_and(|editor| wb.has_empty_hint(editor, cx)),
            snoozed: wb.snoozes_inline(),
            asking: wb.goto.is_asking(),
            change: inline::edits::FLAGS
                .into_iter()
                .filter(|flag| wb.change_flag(flag, cx))
                .collect(),
            wraps: wb.active_wraps(),
            dirty: tab.is_some_and(Tab::dirty),
            pinned: wb.groups.is_pinned(wb.active),
            preview: wb.groups.is_preview(wb.active),
            slot: {
                let strip = wb.groups.indices(wb.groups.focused());
                let slot = strip.iter().position(|&ix| ix == wb.active);
                slot.map(|slot| (slot, strip.len()))
            },
            group: (wb.groups.focused() + 1).to_string(),
            changes: wb.marked_changes().to_string(),
            change_list: wb.change_list_context(),
            changed_files: wb.contents_context(cx),
            repositories: wb.repository_context(),
            chosen_repositories: wb.choice_context(),
            repository_rows: wb.changes.together.folds(),
            graph: wb.graph_facts(),
            last_group: wb.groups.focused() + 1 == wb.groups.grid().end,
            navigation: (wb.find_context(window, cx))
                .chain(wb.navigation_context())
                .chain(wb.part_context(window, cx))
                .chain(wb.search_context(window, cx))
                .chain(wb.problem_context(window, cx))
                .chain(wb.ports_context(window))
                .chain(wb.refactor_context())
                .chain(wb.output_context(window, cx))
                .chain(wb.task_context())
                .chain(wb.comparison_context())
                .chain(wb.quick_diff_context())
                .chain(wb.exception_context())
                .chain(wb.point_widget_context(window, cx))
                .chain(wb.disassembly_context())
                .chain(wb.peek_context(window, cx))
                .chain(wb.point_context(window))
                .chain(wb.message_context(window, cx))
                .chain(wb.list_context(window, cx))
                .chain(wb.merge_context())
                .chain(wb.multi_diff_context(window, cx))
                .chain(wb.crumb_context(window))
                .chain(wb.coverage_context())
                .chain(wb.comment_context(window, cx))
                .chain(wb.image_context(cx))
                .chain(wb.color_context(window, cx))
                .chain(wb.action_list.context())
                .chain(wb.accessible_context(cx))
                .chain(wb.notice_context(window))
                .chain(wb.modal_context(window, cx))
                .chain(wb.browser_facts())
                .chain(wb.page_finder_facts(window, cx))
                .chain(wb.guides_context())
                .chain(wb.playground_context(window, cx))
                .chain(wb.shortcut_context(window, cx))
                .chain(wb.history_context(window, cx))
                .chain(wb.parts_context(window, cx))
                .chain(wb.settings_context(window, cx))
                .collect(),
            parts: wb.part_facts(window, cx),
            merge_layout: wb.merge_layout(),
            read: wb.accessible_provider().map(str::to_owned),
            diff: wb.diff_uri().is_some(),
            diff_side: wb.compared_side(window, cx),
            pair: matches!(wb.front_tab(), Some(Tab::Images(_))),
            // The pages of a comparison are not the active editor.
            custom: (tab.filter(|_| !wb.groups.is_inner(wb.active)))
                .and_then(Tab::custom_editor)
                .map(normalized),
            conflict: wb.active_conflict().is_some(),
            snippet: doc.is_some_and(|d| d.snippet.is_some()),
            suggest: wb.suggest_context(cx),
            hover: wb.hover_context(window, cx),
            offers: wb.code_actions.context(),
            explorer: wb.explorer.focus.is_focused(window),
            sidebar: wb.sidebar_visible,
            centered: wb.centered.enabled,
            multiple_groups: wb.groups.split(),
            group_empty: wb.groups.selected(wb.groups.focused()).is_none(),
            group_locked: wb.groups.locked(wb.groups.focused()),
            maximized: wb.groups.maximized(),
            in_zen: wb.zen_active(),
            on_top: frame::on_top::now(window),
            tools: wb.developer.keys(),
            ports: wb.port_types(),
            panel: wb.bottom_visible,
            panel_focus: wb.bottom_visible && wb.parts.panel.contains_focused(window, cx),
            panel_position: wb.panel_position().key(),
            layout: wb.active_named_layout().to_owned(),
            layouts: wb.has_named_layouts(),
            update: Some(updates::state_name(cx)),
            big_update: updates::is_big(cx),
            report: wb.report_open(),
            panel_alignment: wb.alignment().key(),
            panel_maximized: wb.panel_maximized(),
            secondary_maximized: wb.secondary_maximized(),
            editors: !wb.editors_covered(),
            problems: match wb.problems_as_table() {
                true => "table",
                false => "tree",
            },
            output: wb.output_level(),
            watching: wb.testing.watching,
            test_peek: wb.results.peek.is_some(),
            test_results: !wb.results.runs.is_empty(),
            can_watch: wb.testing.can_watch,
            timeline_pair: wb.timeline.comparable(),
            timeline_chosen: wb.timeline.chosen.is_some(),
            history_selected: wb.local_history.compared.is_some(),
            search_editor: matches!(tab, Some(Tab::Search(page)) if page.focused(window, cx)),
            debug_state: match wb.debug.status {
                host::debug::Status::Idle => None,
                host::debug::Status::Starting => Some("initializing"),
                host::debug::Status::Running => Some("running"),
                host::debug::Status::Paused => Some("stopped"),
            },
            step_back: wb.debug.supports_step_back,
            debug_can: [
                wb.debug.active_session().is_some_and(|s| s.attached),
                wb.debug.ends_threads,
                wb.debug.supports_targets,
            ],
            debug_console: wb.console_focused(window, cx),
            point_type: wb.debug.chosen_type(),
            terminals: wb.terminal_keys(window, cx),
            debug_types: wb.debug.chosen_types(),
            debug_view: wb.debug.focused_view(window).or_else(|| {
                let has = wb.repl.has_focus(window, cx);
                let console = has.then_some("workbench.panel.repl.view");
                let console = console.or(wb.variables.focused_view(window));
                let console =
                    console.or_else(|| wb.refactor_has_keys(window).then_some("refactorPreview"));
                console.or_else(|| {
                    let field = |field: &Entity<InputState>| {
                        field.read(cx).focus_handle(cx).is_focused(window)
                    };
                    let (problems, comments) = (&wb.problem_view, &wb.comments);
                    let views = [
                        (
                            "workbench.view.testing",
                            wb.test_tree.focus.is_focused(window),
                        ),
                        (
                            "workbench.panel.markers.view",
                            problems.focus.is_focused(window) || field(&problems.query),
                        ),
                        (
                            "workbench.panel.comments",
                            comments.focus.is_focused(window) || field(&comments.query),
                        ),
                    ];
                    let mut focused = views.into_iter().filter(|(_, has)| *has);
                    focused.next().map(|(id, _)| id)
                })
            }),
            formatters: wb.formatters,
            several_profiles: wb.profiles.several(),
            temporary_profile: wb.profiles.temporary(),
            views: wb.view_context(),
            terminal_editor: matches!(tab, Some(Tab::Terminal(_))),
            terminal_editor_focus: matches!(tab,Some(Tab::Terminal(page)) if wb.editor_terminal(page).is_some_and(|t| t.focus_handle(cx).is_focused(window))),
            notebook,
            interactive_open: wb.has_interactive_window(),
            has_variables: wb.variables.is_known,
            recent_repl: wb.recent_repl_address(),
            editor: wb.shown_kind(wb.front_tab(), cx),
            page: (tab.filter(|tab| !matches!(tab, Tab::Custom(_))))
                .and_then(Tab::pane)
                .map(|pane| normalized(pane.view_type.as_deref().unwrap_or(""))),
            browser_storage: wb.browser_storage(),
            page_find: wb.page_find_state(window, cx),
        }
    }

    /// Whether a condition that the host has looked at is met.
    pub(super) fn agrees(&self, enabled: u32, open: &[(u32, Condition)]) -> bool {
        enabled & self.mask != 0
            || open.iter().any(|(states, rest)| {
                states & self.mask != 0 && rest.holds(&|name| self.value(name))
            })
    }

    /// What a name stands for in the condition of an extension.
    pub(in crate::workbench) fn value(&self, key: &str) -> Option<Cow<'_, str>> {
        let value = self.get(key)?;
        Some(match value.contains("_dot_") {
            true => value.replace("_dot_", ".").into(),
            false => value.into(),
        })
    }

    fn get(&self, key: &str) -> Option<&str> {
        if let Some((_, can)) = self.navigation.iter().find(|(name, _)| *name == key) {
            return Some(if *can { "true" } else { "false" });
        }
        if let Some((_, value)) = self.parts.iter().find(|(name, _)| *name == key) {
            return Some(value);
        }
        let mut fixed = (self.change_list.iter())
            .chain(&self.changed_files)
            .chain(&self.tools);
        if let Some((_, value)) = fixed.find(|(name, _)| *name == key) {
            return Some(value);
        }
        if let Some(value) = self.graph.get(key) {
            return Some(value);
        }
        if let Some((_, value)) = self.views.iter().find(|(name, _)| name == key) {
            return Some(value);
        }
        if let Some(value) = (self.quick.get(key))
            .or_else(|| self.suggest.get(key))
            .or_else(|| self.hover.get(key))
        {
            return Some(value);
        }
        let mut texts = self.offers.iter().chain(&self.ports);
        if let Some((_, value)) = texts.find(|(name, _)| *name == key) {
            return Some(value);
        }
        if let Some(value) = notebook::State::get(self.notebook.as_ref(), key) {
            return Some(value);
        }
        if let Some(value) = self.terminals.get(key) {
            return Some(value);
        }
        if let Some(yes) = self.formatters.get(key) {
            return Some(if yes { "true" } else { "false" });
        }
        let yes = match key {
            "mergeEditorLayout" => return self.merge_layout,
            "browserStorageScope" => return Some(self.browser_storage),
            "accessibleViewCurrentProviderId" => return Some(self.read.as_deref().unwrap_or("")),
            // Dots are written like this in conditions, see `normalized`.
            "activeEditor" if self.notebook.is_some() => {
                let state = self.notebook.as_ref();
                return Some(match state.map(|s| (s.interactive, s.repl)) {
                    Some((_, true)) => "workbench_dot_editor_dot_repl",
                    Some((true, _)) => "workbench_dot_editor_dot_interactive",
                    _ => "workbench_dot_editor_dot_notebook",
                });
            }
            "interactiveWindowOpen" => self.interactive_open,
            "notebookVariableViewEnabled" => self.has_variables,
            "mostRecentReplEditor" => return Some(self.recent_repl.as_deref().unwrap_or("")),
            "activeEditor" if !self.editor.is_empty() => return Some(self.editor),
            "activeCustomEditorId" => return Some(self.custom.as_deref().unwrap_or("")),
            "activeWebviewPanelId" => return Some(self.page.as_deref().unwrap_or("")),
            "webviewFindWidgetEnabled" => self.page_find[0],
            "webviewFindWidgetVisible" => self.page_find[1],
            "webviewFindWidgetFocused" => self.page_find[2],
            "editorFocus" | "editorTextFocus" => self.focus == 0,
            "inputFocus" | "textInputFocus" => {
                self.focus <= 1 || self.typing || self.debug_console || self.quick.open()
            }
            "searchInputBoxFocus" => self.focus == 1,
            "terminalFocus" => self.focus == 2,
            "terminalEditorActive" => self.terminal_editor,
            "terminalEditorFocus" => self.focus == 2 && self.terminal_editor_focus,
            "editorHasSelection" => self.selection,
            "editorColumnSelection" => self.columns,
            "editorTabMovesFocus" => self.tab_moves,
            "multiCursorModifier" if self.swapped => return Some("ctrlCmd"),
            "multiCursorModifier" => return Some("altKey"),
            "editorHasMultipleSelections" => self.multiple,
            "selectionAnchorSet" => self.anchor,
            "LinkedEditingInputVisible" => self.linked,
            "isReadingLineWithInlayHints" => self.line_hints,
            "pasteWidgetVisible" => self.pasted,
            "dropWidgetVisible" => self.dropped,
            "emptyEditorHintVisible" => self.empty_hint,
            "inlineCompletions.snoozed" => self.snoozed,
            "cancellableOperation" => self.asking,
            name if inline::edits::FLAGS.contains(&name) => self.change.contains(&name),
            "editorWordWrap" => self.wraps == Some(true),
            "canToggleWordWrap" => self.diff || self.wraps.is_some(),
            "editorIsOpen" => {
                self.scheme.is_some() || self.diff || self.pair || self.notebook.is_some()
            }
            "editorReadonly" | "activeEditorIsReadonly" => self.diff || self.pair || self.readonly,
            "activeEditorCanToggleReadonly" => self.scheme.as_deref() == Some("file"),
            "isInDiffEditor" => self.diff,
            "isInDiffLeftEditor" => self.diff_side == Some(true),
            "isInDiffRightEditor" => self.diff_side == Some(false),
            "saveConflictResolutionContext" => self.conflict,
            "activeEditorIsDirty" => self.dirty,
            "activeEditorIsPinned" => self.pinned,
            "activeEditorIsNotPreview" => !self.preview,
            "activeEditorIsFirstInGroup" => self.slot.is_some_and(|(slot, _)| slot == 0),
            "activeEditorIsLastInGroup" => self.slot.is_some_and(|(slot, size)| slot + 1 == size),
            "activeEditorGroupIndex" => return Some(&self.group),
            "quickDiffDecorationCount" => return Some(&self.changes),
            "scmRepositoryCount" | "scm.providerCount" => return Some(&self.repositories.0),
            "scmRepositorySortKey" => return Some(self.repositories.1),
            "scmRepositoryVisibleCount" => return Some(&self.chosen_repositories.0),
            "scmRepositorySelectionMode" => return Some(self.chosen_repositories.1),
            "scmViewIsAnyRepositoryCollapsible" => self.repository_rows.0,
            "scmViewAreAllRepositoriesCollapsed" => self.repository_rows.1,
            "activeEditorGroupLast" => self.last_group,
            "activeEditorIsUntitled" => self.scheme.as_deref() == Some("untitled"),
            "editorLangId" | "resourceLangId" => return Some(self.lang.as_deref().unwrap_or("")),
            "resourceExtname" => return Some(self.extension.as_deref().unwrap_or("")),
            "resourceScheme" => return Some(self.scheme.as_deref().unwrap_or("")),
            "inSnippetMode" => self.snippet,
            "explorerViewletFocus" | "filesExplorerFocus" => self.explorer,
            "sideBarVisible" => self.sidebar,
            "isCenteredLayout" => self.centered,
            "multipleEditorGroups" | "editorPartMultipleEditorGroups" => self.multiple_groups,
            "editorPartMaximizedEditorGroup" => self.maximized,
            "activeEditorGroupEmpty" => self.group_empty,
            "activeEditorGroupLocked" => self.group_locked,
            "inZenMode" => self.in_zen,
            "isWindowAlwaysOnTop" => self.on_top,
            "panelVisible" => self.panel,
            "panelFocus" => self.panel_focus,
            "panelPosition" => return Some(self.panel_position),
            "activeNamedLayout" => return Some(&self.layout),
            "hasNamedLayouts" => self.layouts,
            "updateState" => return self.update,
            "majorMinorUpdateAvailable" => self.big_update,
            "issueReporterOpen" => self.report,
            "panelAlignment" => return Some(self.panel_alignment),
            "panelMaximized" => self.panel_maximized,
            "auxiliaryBarMaximized" => self.secondary_maximized,
            "mainEditorAreaVisible" => self.editors,
            "problemsViewMode" => return Some(self.problems),
            "activeLogOutput.level" => return self.output,
            "testing.isContinuousModeOn" => self.watching,
            "testing.isPeekVisible" => self.test_peek,
            "testing.hasAnyResults" => self.test_results,
            "testing.supportsContinuousRun" => self.can_watch,
            "timelineCanCompareSelection" => self.timeline_pair,
            "git.timeline.selectedForCompare" => self.timeline_chosen,
            "localHistoryItemSelectedForCompare" => self.history_selected,
            "inSearchEditor" => self.search_editor,
            "inDebugMode" => self.debug_state.is_some(),
            "inDebugRepl" => self.debug_console,
            "breakpointItemType" => return Some(self.point_type),
            "watchItemType" => return Some(self.debug_types[0]),
            "callStackItemType" => return Some(self.debug_types[1]),
            "loadedScriptsItemType" => return Some(self.debug_types[2]),
            "focusedView" => return self.debug_view,
            "variablesFocused" => self.debug_view == Some("workbench.debug.variablesView"),
            "watchExpressionsFocused" => {
                self.debug_view == Some("workbench.debug.watchExpressionsView")
            }
            "debugState" => return Some(self.debug_state.unwrap_or("inactive")),
            "stepBackSupported" => self.step_back,
            "focusedSessionIsAttach" => self.debug_can[0],
            "terminateThreadsSupported" => self.debug_can[1],
            "stepIntoTargetsSupported" => self.debug_can[2],
            "hasProfiles" => self.several_profiles,
            "isCurrentProfileTransient" => self.temporary_profile,
            "isMac" => cfg!(target_os = "macos"),
            "isLinux" => cfg!(target_os = "linux"),
            "isWindows" => cfg!(target_os = "windows"),
            "true" => true,
            "false" => false,
            _ => {
                let mut facts = self.facts.iter();
                return facts
                    .find(|(name, _)| *name == key)
                    .map(|(_, value)| value.as_ref());
            }
        };
        Some(if yes { "true" } else { "false" })
    }

    /// The ones of these conditions that shortcuts can use.
    pub(in crate::workbench) fn known<'a>(&self, keys: &'a [String]) -> Vec<&'a str> {
        let keys = keys.iter().map(String::as_str);
        keys.filter(|key| self.get(key).is_some()).collect()
    }

    /// Whether the condition of a built-in key holds.
    pub(in crate::workbench) fn allows(&self, when: &str) -> bool {
        condition(when).is_some_and(|when| self.evaluate(&when) == Some(true))
    }

    #[cfg(test)]
    pub(in crate::workbench) fn reads(when: &str) -> bool {
        condition(when).is_some()
    }

    // An unsupported context must not turn into an unconditional shortcut
    // even if the context occurs under a negation.
    fn evaluate(&self, expr: &Predicate) -> Option<bool> {
        use Predicate::*;
        let get = |key: &str| self.get(&key.replace("_dot_", "."));
        Some(match expr {
            Identifier(k) => !matches!(get(k)?, "" | "false"),
            Equal(k, v) => normalized(get(k)?) == v.as_ref(),
            NotEqual(k, v) => normalized(get(k)?) != v.as_ref(),
            Not(a) => !self.evaluate(a)?,
            And(a, b) => self.evaluate(a)? && self.evaluate(b)?,
            Or(a, b) => self.evaluate(a)? || self.evaluate(b)?,
            Descendant(..) => return None,
        })
    }
}

impl Bindings {
    /// What extensions take away from commands of the app.
    pub(super) fn removing(shortcuts: Vec<Shortcut>, os: OperatingSystem) -> Self {
        let rules = shortcuts.into_iter();
        Self(
            rules
                .map(|shortcut| Rule::new(shortcut, None, true, os))
                .collect(),
        )
    }

    /// The keyboard has another layout now.
    pub(super) fn refit(&mut self, os: OperatingSystem) {
        for rule in &mut self.0 {
            if rule.shortcut.refit(os) {
                rule.removes_default = removes_default(&rule.shortcut, rule.remove, os);
            }
        }
    }

    #[cfg(test)]
    fn load(path: &Path, os: OperatingSystem) -> anyhow::Result<Self> {
        let (rules, fault) = Self::read(path, os)?;
        fault.map_or(Ok(rules), Err)
    }

    /// All rules that can be read. A mistake only touches what is around it.
    fn read(path: &Path, os: OperatingSystem) -> anyhow::Result<(Self, Option<anyhow::Error>)> {
        let (value, fault) = crate::jsonc::readable(path, json!([]))?;
        let entries = value
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Expected an array in keybindings.json"))?;
        let rules = entries.iter().filter_map(|v| Rule::parse(v, os)).collect();
        Ok((Self(rules), fault))
    }

    /// `path` is where the profile of the window keeps its shortcuts.
    pub(super) fn watch(
        path: anyhow::Result<PathBuf>,
        revision: usize,
        window: &Window,
        cx: &mut Context<Workbench>,
    ) -> Self {
        let Ok(path) = path else {
            return Self::default();
        };
        let os = cx.platform_info().os;
        let mut stamp = document::Stamp::read(&path);
        let (initial, fault) =
            Self::read(&path, os).unwrap_or_else(|error| (Self::default(), Some(error)));
        if let Some(error) = fault {
            cx.defer_here(window, move |wb, _, cx| wb.shortcut_fault(&error, cx));
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let file = path.clone();
                let (next, update) = cx
                    .background_spawn(async move {
                        let next = document::Stamp::read(&file);
                        (next, (next != stamp).then(|| Self::read(&file, os)))
                    })
                    .await;
                stamp = next;
                let watched = this.update(cx, |wb, cx| {
                    // The window has changed to another profile.
                    if wb.profiles.revision != revision {
                        return false;
                    }
                    match update {
                        Some(Ok((bindings, fault))) => {
                            if let Some(error) = fault {
                                wb.shortcut_fault(&error, cx);
                            }
                            wb.contributions.pending = None;
                            if !wb.developer.is_plain() {
                                wb.contributions.user = bindings;
                            }
                            if matches!(wb.picker, Some(Picker::Commands)) {
                                wb.filter(cx);
                            }
                            cx.notify();
                        }
                        Some(Err(e)) => {
                            wb.message("warn", format!("Keyboard shortcuts unchanged. {e:#}"), cx)
                        }
                        None => {}
                    }
                    true
                });
                if !matches!(watched, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        initial
    }

    /// The conditions for the extension host.
    fn conditions(&self) -> impl Iterator<Item = &str> {
        let conditions = self.0.iter().filter_map(|rule| rule.when.as_ref());
        conditions.map(|when| when.text.as_str())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn matched(
        &self,
        ctx: &Keys,
        matches: impl Fn(&[KeybindingKeystroke]) -> bool,
    ) -> Option<&Shortcut> {
        self.0
            .iter()
            .rev()
            .find(|r| !r.remove && matches(&r.shortcut.strokes) && r.applies(ctx))
            .map(|r| &r.shortcut)
    }

    /// The shortcut that `matched` finds, with its condition.
    pub(super) fn matched_rule(
        &self,
        ctx: &Keys,
        matches: impl Fn(&[KeybindingKeystroke]) -> bool,
    ) -> Option<(&Shortcut, Option<&str>)> {
        let found = self.matched(ctx, matches)?;
        let rule = self.0.iter().find(|r| std::ptr::eq(&r.shortcut, found))?;
        Some((found, rule.when.as_ref().map(|when| when.text.as_str())))
    }

    pub(super) fn count(&self, matches: impl Fn(&[KeybindingKeystroke]) -> bool) -> usize {
        let rules = self.0.iter().filter(|r| !r.remove);
        rules.filter(|r| matches(&r.shortcut.strokes)).count()
    }

    pub(super) fn removed(&self, ctx: &Keys, shortcut: &Shortcut) -> bool {
        self.0
            .iter()
            .any(|r| r.takes(&shortcut.binding.id, &shortcut.strokes) && r.applies(ctx))
    }

    /// Whether a rule removes a key from this command only.
    pub(super) fn takes_away(
        &self,
        ctx: &Keys,
        id: &str,
        matches: impl Fn(&[KeybindingKeystroke]) -> bool,
    ) -> bool {
        self.0.iter().any(|r| {
            let keys = &r.shortcut.strokes;
            r.takes(id, keys)
                && (keys.is_empty() || keys.len() == 1 && matches(keys))
                && r.applies(ctx)
        })
    }

    /// Whether a rule removes this key, which can be a sequence, from this
    /// command.
    pub(super) fn takes_away_all(
        &self,
        ctx: &Keys,
        id: &str,
        strokes: &[KeybindingKeystroke],
    ) -> bool {
        self.0
            .iter()
            .any(|r| r.takes(id, strokes) && r.applies(ctx))
    }

    pub(super) fn blocked(
        &self,
        ctx: &Keys,
        matches: impl Fn(&[KeybindingKeystroke]) -> bool,
    ) -> Option<usize> {
        self.0.iter().find_map(|r| {
            let keys = r.removes_default.iter().find(|keys| matches(keys))?;
            r.applies(ctx).then_some(keys.len())
        })
    }

    pub(super) fn shortcuts(&self) -> impl Iterator<Item = &Shortcut> {
        let rules = self.0.iter().filter(|rule| !rule.remove);
        rules.map(|rule| &rule.shortcut)
    }

    /// The shortcut of a command that works now, and one that works elsewhere.
    pub(super) fn shown(&self, ctx: &Keys, id: &str) -> (Option<&str>, Option<&str>) {
        let id = canonical(id);
        let own = |r: &&Rule| !r.remove && canonical(&r.shortcut.binding.id) == id;
        let mut rules = self.0.iter().rev().filter(own);
        let now = rules.clone().find(|r| r.applies(ctx));
        (now.map(Rule::label), rules.next().map(Rule::label))
    }

    pub(super) fn label(&self, ctx: &Keys, id: &str) -> Option<&str> {
        self.0
            .iter()
            .rev()
            .find(|r| {
                !r.remove
                    && canonical(&r.shortcut.binding.id) == id
                    && r.applies(ctx)
                    && self
                        .matched(ctx, |strokes| strokes == r.shortcut.strokes)
                        .is_some_and(|winner| std::ptr::eq(winner, &r.shortcut))
            })
            .map(|r| r.shortcut.label.as_str())
    }
}

impl Workbench {
    fn shortcut_fault(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        let text = format!("Some keyboard shortcuts don't apply. {error:#}");
        self.message("warn", text, cx);
    }

    /// Reads the own shortcuts again, or drops them for a while.
    pub(in crate::workbench) fn reload_user_keys(&mut self, cx: &mut Context<Self>) {
        let file = settings::profile().map(|dir| dir.join("keybindings.json"));
        self.contributions.pending = None;
        self.contributions.user = match file {
            Ok(file) if !self.developer.is_plain() => {
                let read = Bindings::read(&file, cx.platform_info().os);
                read.map(|(rules, _)| rules).unwrap_or_default()
            }
            _ => Bindings::default(),
        };
        cx.notify();
    }
}

pub(in crate::workbench) fn alias(id: &str) -> Option<&'static str> {
    Some(match id {
        "addCode" => "notebook.cell.insertCodeCellBelow",
        "addMarkdown" => "notebook.cell.insertMarkdownCellBelow",
        "deleteCell" => "notebook.cell.delete",
        "_notebook.selectKernel" => "notebook.selectKernel",
        id if browsers::handles(id)
            || panel_position::handles(id)
            || arrangement::handles(id)
            || arrangement::named::handles(id)
            || auxiliary::handles(id)
            || modal::handles(id)
            || halves::handles(id)
            || notebook::handles(id)
            || notebook::compare::handles(id) =>
        {
            return COMMANDS
                .iter()
                .find(|entry| entry.0 == id)
                .map(|entry| entry.0);
        }
        "workbench.action.showCommands" => "commands",
        "workbench.action.quickOpen" => "quick",
        "workbench.action.openRecent" => "recent",
        "workbench.action.clearRecentFiles" => "clearRecent",
        "workbench.action.gotoSymbol" => "gotoSymbol",
        "workbench.action.showAllSymbols" => "showAllSymbols",
        "workbench.action.splitEditor" => "split",
        "workbench.action.splitEditorDown" => "split.down",
        "workbench.action.toggleEditorGroupLayout" => "group.toggleLayout",
        id if group_navigation::indexed_alias(id).is_some() => {
            return group_navigation::indexed_alias(id);
        }
        "group.shiftLeft" => "workbench.action.moveEditorLeftInGroup",
        "group.shiftRight" => "workbench.action.moveEditorRightInGroup",
        "workbench.action.joinAllGroups" => "group.join",
        "workbench.action.navigateEditorGroups" => "group.next",
        "workbench.action.pinEditor" => "group.pin",
        "workbench.action.keepEditor" => "group.keep",
        "workbench.action.unpinEditor" | "workbench.action.unpinActiveEditor" => "group.unpin",
        "workbench.action.reopenWithEditor" | editor_types::WITH => "openWith",
        "workbench.action.closeOtherEditorTabInGroup" => closing::OTHERS,
        "workbench.action.closeUnmodifiedEditors" => "group.closeSaved",
        "workbench.action.files.save" => "save",
        "workbench.action.files.saveAll" => "saveAll",
        "workbench.action.closeActiveEditor" => "close",
        "workbench.action.reopenClosedEditor" => "reopenClosed",
        "workbench.action.findInFiles" => "search",
        "workbench.action.replaceInFiles" => "search.replace",
        "search.action.cancel" => "search.cancel",
        "search.action.replaceAll" => replacement::REVIEW,
        "workbench.action.terminal.new" => "terminalNew",
        "workbench.action.terminal.newWithProfile" => "terminalProfile",
        terminals::profiles::SELECT => terminals::profiles::SELECT,
        "workbench.action.createTerminalEditorSameGroup" => terminals::editor::NEW,
        "workbench.action.terminal.killViewOrEditor" => "workbench.action.terminal.kill",
        "workbench.action.terminal.toggleTerminal" => "terminal",
        "workbench.action.toggleSidebarVisibility" => "sidebar",
        view_locations::MOVE => view_locations::MOVE,
        view_locations::FOCUSED => view_locations::FOCUSED,
        view_locations::RESET => view_locations::RESET,
        view_locations::RESET_FOCUSED => view_locations::RESET_FOCUSED,
        view_locations::PANEL_TO_SECONDARY | "workbench.action.movePanelToSidePanel" => {
            view_locations::PANEL_TO_SECONDARY
        }
        view_locations::SECONDARY_TO_PANEL | "workbench.action.moveSidePanelToPanel" => {
            view_locations::SECONDARY_TO_PANEL
        }
        "editor.action.smartSelect.expand" | "editor.action.smartSelect.grow" => "expandSelection",
        "editor.action.smartSelect.shrink" => "shrinkSelection",
        "editor.action.wordHighlight.next" => "navigate.next",
        "editor.action.diffReview.next" => diff::viewer::NEXT,
        "editor.action.diffReview.prev" => diff::viewer::PREVIOUS,
        "editor.action.wordHighlight.prev" => "navigate.prev",
        "editor.action.wordHighlight.trigger" => "highlight.trigger",
        "editor.action.triggerSuggest" => "complete",
        "editor.action.inlineSuggest.trigger" => "inline.trigger",
        "editor.action.triggerParameterHints" => "signature",
        "editor.action.pasteAs" => "pasteAs",
        "editor.action.pasteAsText" => "pasteAsText",
        "editor.action.formatDocument" | "editor.action.formatDocument.none" => "format",
        "editor.action.formatSelection" => "formatSelection",
        "editor.action.formatChanges" => "formatChanges",
        "editor.action.showHover" => "hover",
        "editor.debug.action.showDebugHover" => "debug.showHover",
        "editor.action.revealDefinition" => "definition",
        "editor.action.goToReferences" => "references",
        "editor.action.rename" => "renameSymbol",
        "editor.action.quickFix" => "codeAction",

        "workbench.extensions.action.installVSIX" => "install",
        "workbench.extensions.action.installExtensionFromLocation" => "load",
        "workbench.action.openSettings" => "settings",
        PROFILE_IMPORT => PROFILE_IMPORT,
        PROFILE_EXPORT => PROFILE_EXPORT,
        "workbench.action.openSettingsJson" => "settings.user",
        "workbench.action.openWorkspaceSettingsFile" => "settings.workspace",
        "workbench.action.openGlobalKeybindingsFile" => "keybindings",
        shortcuts::OPEN => shortcuts::OPEN,
        "editor.action.showSnippets" => snippet_files::INSERT,
        "workbench.action.files.newUntitledFile" | "openEditors.newUntitledFile" => "new",
        "openEditors.closeAll" => closing::ALL,
        "workbench.action.showEditorsInGroup" => editor_switch::SHOW_GROUP,
        "workbench.action.files.openFile" => "open",
        "workbench.action.files.openFolder" => "folder",
        "workbench.action.openWorkspace" => "openWorkspace",
        "workbench.action.addRootFolder" | "addRootFolder" => "addFolder",
        "workbench.action.files.openFolderViaWorkspace" => projects::commands::SET,
        "workbench.action.saveWorkspaceAs" => "saveWorkspaceAs",
        "workbench.action.files.saveAs" => "saveAs",
        "workbench.action.files.revert" => "revert",
        "workbench.action.toggleAutoSave" | "workbench.action.files.toggleAutoSave" => "autoSave",
        "workbench.files.action.compareWithSaved" => "compareSaved",
        "saveAll" => "saveAll",
        "workbench.action.selectTheme" => "theme",
        "workbench.action.toggleAuxiliaryBar" => "secondary",
        "workbench.action.togglePanel" => "panel",
        "workbench.action.showNextEditor" | "workbench.action.nextEditor" => "next",
        "workbench.action.showPreviousEditor" | "workbench.action.previousEditor" => "previous",
        "workbench.action.navigateBack" => "back",
        "workbench.action.navigateForward" => "forward",
        "workbench.action.gotoLine" => "line",
        "workbench.view.explorer" | "workbench.explorer.emptyView.focus" => "explorer",
        "workbench.explorer.openEditorsView.focus" => open_editors::FOCUS,
        "workbench.panel.comments.focus" => "workbench.panel.comments",
        "~remote.forwardedPorts.open" => LIST_PORTS,
        "workbench.explorer.fileView.focus" => file_commands::FOCUS,
        "explorer.newFile" | "workbench.files.action.createFileFromExplorer" => "explorer.file",
        "explorer.newFolder" | "workbench.files.action.createFolderFromExplorer" => {
            "explorer.folder"
        }
        "workbench.files.action.collapseExplorerFolders" => "explorer.collapse",
        "workbench.files.action.refreshFilesExplorer" => "refresh",
        "filesExplorer.cut" => "explorer.cut",
        "filesExplorer.copy" => "explorer.copy",
        "filesExplorer.paste" => "explorer.paste",
        "filesExplorer.cancelCut" => "explorer.cancelCut",
        "renameFile" => "explorer.rename",
        "moveFileToTrash" => "explorer.trash",
        "deleteFile" => "explorer.delete",
        "workbench.view.scm" | "workbench.scm.focus" => "scm",
        "workbench.view.extension.test" => "workbench.view.testing",
        // They look at all results, of which the app keeps those of a run.
        "testing.reRunFailTests" => "testing.reRunFailedFromLastRun",
        "testing.debugFailTests" => "testing.debugFailedFromLastRun",
        "workbench.view.extensions" => "extensions",
        "workbench.view.debug" | "debug.openView" => "debug.view",
        "workbench.debug.variablesView.focus" => "workbench.debug.action.focusVariablesView",
        "workbench.debug.watchExpressionsView.focus" => "workbench.debug.action.focusWatchView",
        "workbench.debug.callStackView.focus" => "workbench.debug.action.focusCallStackView",
        "workbench.debug.breakPointsView.focus" => "workbench.debug.action.focusBreakpointsView",
        "workbench.debug.loadedScriptsView" => debug::scripts::FOCUS,
        "workbench.action.debug.selectDebugConsole" | "workbench.action.debug.selectRepl" => {
            "debug.selectConsole"
        }
        "workbench.action.debug.nextConsole" => "debug.nextConsole",
        "workbench.action.debug.prevConsole" => "debug.prevConsole",
        "workbench.debug.action.focusRepl" | "workbench.panel.repl.view.focus" => "debug.console",
        "workbench.debug.action.toggleRepl" => "debug.toggleConsole",
        "workbench.debug.panel.action.clearReplAction" => "debug.clearConsole",
        "repl.action.copyAll" | "workbench.debug.action.copyAll" => "debug.copyConsole",
        "list.find.replInputFocus" => repl::FIND,
        tasks::MANAGE => tasks::MANAGE,
        tasks::CONFIGURE => tasks::CONFIGURE,
        tasks::DEFAULT_BUILD => tasks::DEFAULT_BUILD,
        tasks::DEFAULT_TEST => tasks::DEFAULT_TEST,
        "workbench.action.tasks.runTask" => "runTask",
        "workbench.action.tasks.reRunTask" => "rerunTask",
        "workbench.action.tasks.restartTask" => "restartTask",
        "workbench.action.tasks.rerunAllRunningTasks" => "restartTasks",
        "workbench.action.tasks.showTasks" => "runningTasks",
        "workbench.action.tasks.build" => "buildTask",
        "workbench.action.tasks.test" => "testTask",
        "workbench.action.tasks.clean" => "cleanTask",
        "workbench.action.tasks.rebuild" => "rebuildTask",
        "workbench.action.tasks.toggleProblems" => problems::TOGGLE,
        "workbench.action.tasks.terminate" => "stopTask",
        "workbench.action.debug.start" | "workbench.action.debug.selectandstart" => {
            "debug.selectAndStart"
        }
        "workbench.action.debug.selectDebugSession" => "debug.selectSession",
        "workbench.action.debug.continue" => "debug.continue",
        "workbench.action.debug.run" => "debug.run",
        "workbench.debug.viewlet.action.addWatchExpression" => "debug.watchAdd",
        "workbench.debug.viewlet.action.removeAllWatchExpressions" => "debug.watchClear",
        "workbench.action.debug.stop" => "debug.stop",
        "workbench.action.debug.restart" => "debug.restart",
        "workbench.action.debug.disconnect" => "debug.disconnect",
        "workbench.action.debug.disconnectAndSuspend" => "debug.disconnectAndSuspend",
        "workbench.action.debug.terminateThread" => "debug.terminateThread",
        "workbench.action.debug.configure" => "debug.configure",
        "workbench.action.debug.showLoadedScripts" => "debug.loadedSources",
        "workbench.action.debug.pause" => "debug.pause",
        "workbench.action.debug.stepOver" => "debug.next",
        "workbench.action.debug.stepInto" => "debug.stepIn",
        "workbench.action.debug.stepOut" => "debug.stepOut",
        "workbench.action.debug.stepBack" => "debug.stepBack",
        "workbench.action.debug.reverseContinue" => "debug.reverseContinue",
        "workbench.action.debug.stepIntoTarget" | "editor.debug.action.stepIntoTargets" => {
            "debug.stepIntoTarget"
        }
        "editor.debug.action.runToCursor" => "debug.runToCursor",
        "debug.jumpToCursor" => "debug.jumpToCursor",
        "workbench.action.debug.restartFrame" => "debug.restartFrame",
        "workbench.action.debug.callStackTop" => "debug.callStackTop",
        "workbench.action.debug.callStackBottom" => "debug.callStackBottom",
        "workbench.action.debug.callStackUp" => "debug.callStackUp",
        "workbench.action.debug.callStackDown" => "debug.callStackDown",
        "editor.debug.action.toggleBreakpoint" => "debug.toggle",
        "editor.debug.action.conditionalBreakpoint" => "debug.condition",
        "workbench.debug.viewlet.action.toggleBreakpoint" => "debug.enableOrDisableBreakpoint",
        "editor.debug.action.addLogPoint" => "debug.logMessage",
        "workbench.debug.viewlet.action.removeBreakpoint" => "debug.removeBreakpoint",
        "workbench.debug.viewlet.action.addFunctionBreakpointAction" => "debug.functionAdd",
        "editor.action.toggleWordWrap" => "wrap",
        // The name of Go to Definition before VS Code knew about declarations.
        "editor.action.goToDeclaration" => "definition",
        "editor.action.openDeclarationToTheSide" => "editor.action.revealDefinitionAside",
        "editor.action.previewDeclaration" => "editor.action.peekDefinition",
        "editor.action.revealDeclaration" => "declaration",
        "closeReferenceSearchEditor" => "closeReferenceSearch",
        "goToNextReferenceFromEmbeddedEditor" => "goToNextReference",
        "goToPreviousReferenceFromEmbeddedEditor" => "goToPreviousReference",
        "editor.action.goToTypeDefinition" => "typeDefinition",
        "editor.action.goToImplementation" => "implementation",
        "workbench.action.editor.changeLanguageMode" => "languageMode",
        "workbench.actions.view.problems" => "problems",
        "workbench.action.showErrorsWarnings"
        | "workbench.panel.markers"
        | "workbench.panel.markers.view"
        | "workbench.panel.markers.view.focus" => "workbench.action.problems.focus",
        "workbench.action.output.toggleOutput" => "output",
        // Their names before trees had a field to find something.
        "list.toggleFilterOnType" => tree_find::MODE,
        "list.toggleKeyboardNavigation" => tree_find::TYPE,
        "workbench.panel.output" => output::FOCUS,
        "workbench.output.action.toggleAutoScroll" => "output.lock",
        _ => return None,
    })
}

pub(in crate::workbench) fn canonical(id: &str) -> &str {
    alias(id).unwrap_or(id)
}

pub(crate) fn input_action(id: &str) -> Option<Box<dyn gpui::Action>> {
    Some(match id {
        "undo" => Box::new(input::Undo),
        "redo" => Box::new(input::Redo),
        "editor.action.selectAll" => Box::new(input::SelectAll),
        "editor.action.clipboardCutAction" => Box::new(input::Cut),
        "editor.action.clipboardCopyAction" => Box::new(input::Copy),
        "editor.action.clipboardPasteAction" => Box::new(input::Paste),
        "actions.find" => Box::new(input::Search),
        "editor.action.startFindReplaceAction" => Box::new(input::Replace),
        "cursorHome" => Box::new(input::MoveHome),
        "cursorEnd" => Box::new(input::MoveEnd),
        "cursorWordLeft" => Box::new(input::MoveToPreviousWord),
        "cursorWordRight" => Box::new(input::MoveToNextWord),
        "deleteWordLeft" => Box::new(input::DeleteToPreviousWordStart),
        "deleteWordRight" => Box::new(input::DeleteToNextWordEnd),
        "deleteRight" => Box::new(input::Delete),
        "cursorUp" => Box::new(input::MoveUp),
        "cursorDown" => Box::new(input::MoveDown),
        "cursorUpSelect" => Box::new(gpui_kit::base::actions::SelectUp),
        "cursorDownSelect" => Box::new(gpui_kit::base::actions::SelectDown),
        "cancelSelection" => Box::new(input::Escape),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const MAC: OperatingSystem = OperatingSystem::Mac;

    fn bindings(value: Value) -> Bindings {
        Bindings(
            value
                .as_array()
                .unwrap()
                .iter()
                .map(|v| Rule::parse(v, MAC).unwrap())
                .collect(),
        )
    }

    #[test]
    fn view_placement_shortcuts_resolve_to_native_commands() {
        for id in [
            view_locations::MOVE,
            view_locations::FOCUSED,
            view_locations::RESET,
            view_locations::RESET_FOCUSED,
            view_locations::PANEL_TO_SECONDARY,
            view_locations::SECONDARY_TO_PANEL,
        ] {
            assert_eq!(alias(id), Some(id));
            assert!(COMMANDS.iter().any(|(command, _, _)| *command == id));
        }
    }

    #[test]
    fn user_shortcuts_preserve_args_and_resolve_from_last_to_first() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keybindings.json");
        assert!(Bindings::load(&path, MAC).unwrap().is_empty());
        std::fs::write(
            &path,
            r#"[
            // User-defined chord shared between a native and an extension command.
            {"key":"CMD+K cmd+f","command":"workbench.action.files.save"},
            {"key":"cmd+k cmd+f","command":"demo.insert","args":{"text":"🦀"},
             "when":"editorTextFocus && !editorReadonly && editorLangId == 'rust'"},
        ]"#,
        )
        .unwrap();
        let b = Bindings::load(&path, MAC).unwrap();
        let chord = parse_strokes("cmd-k cmd-f", MAC).unwrap();
        let mut ctx = Keys {
            lang: Some("rust".into()),
            ..Default::default()
        };
        let ext = b.matched(&ctx, |s| s == chord).unwrap();
        assert_eq!(ext.binding.id, "demo.insert");
        assert_eq!(ext.binding.args, Some(json!({"text":"🦀"})));
        assert_eq!(b.label(&ctx, "demo.insert"), Some(ext.label.as_str()));
        assert_eq!(b.label(&ctx, "save"), None);
        ctx.diff = true;
        assert_eq!(
            b.matched(&ctx, |s| s == chord).unwrap().binding.id,
            "workbench.action.files.save"
        );
        assert!(b.label(&ctx, "save").is_some());
        // Buttons and menus also name a shortcut that only works elsewhere.
        let (now, later) = b.shown(&ctx, "demo.insert");
        assert!(now.is_none() && later.is_some());
        assert!(b.shown(&ctx, "workbench.action.files.save").0.is_some());
        assert_eq!(b.shown(&ctx, "demo.other"), (None, None));
        std::fs::write(&path, r#"[{"bad":1}"#).unwrap();
        assert!(Bindings::load(&path, MAC).is_err());
    }

    #[test]
    fn directional_splits_stay_distinct_from_the_preferred_direction() {
        let actions = [
            "workbench.action.splitEditor",
            "workbench.action.splitEditorRight",
            "workbench.action.splitEditorLeft",
            "workbench.action.splitEditorUp",
            "workbench.action.splitEditorDown",
            "workbench.action.splitEditorOrthogonal",
        ]
        .map(canonical);
        for (index, action) in actions.iter().enumerate() {
            assert!(linked::is_split(action));
            assert!(!actions[..index].contains(action));
        }
    }

    #[test]
    fn cursor_commands_keep_arguments_and_removals_scoped_to_the_editor() {
        let args = json!({"to":"down","by":"wrappedLine","value":3,"select":true});
        let map = bindings(json!([
            {"key":"shift+down", "command":"-cursorDownSelect","when":"editorTextFocus"},
            {"key":"ctrl+j","command":"cursorMove","args":args,"when":"editorTextFocus"}
        ]));
        let down = parse_strokes("shift-down", MAC).unwrap();
        let chord = parse_strokes("ctrl-j", MAC).unwrap();
        let editor = Keys::default();
        let search = Keys {
            focus: 1,
            ..Default::default()
        };
        assert_eq!(map.blocked(&editor, |k| k == down), Some(1));
        assert_eq!(map.blocked(&search, |k| k == down), None);
        assert_eq!(
            map.matched(&editor, |k| k == chord).unwrap().binding.args,
            Some(args)
        );
        assert!(map.matched(&search, |k| k == chord).is_none());
    }

    #[test]
    fn word_keys_follow_the_platform_and_respect_removals() {
        let win = OperatingSystem::Windows;
        for (os, keys, id) in [
            (MAC, "alt-left", Some("cursorWordLeft")),
            (MAC, "alt-shift-right", Some("cursorWordEndRightSelect")),
            (MAC, "ctrl-alt-left", Some("cursorWordPartLeft")),
            (MAC, "ctrl-alt-right", Some("cursorWordPartRight")),
            (MAC, "cmd-alt-left", None),
            (MAC, "ctrl-left", None),
            (win, "ctrl-right", Some("cursorWordEndRight")),
            (win, "ctrl-shift-left", Some("cursorWordLeftSelect")),
            (win, "ctrl-alt-right", None),
            (win, "alt-left", None),
        ] {
            let key = Keystroke::parse_with_os(keys, os).unwrap();
            assert_eq!(word_key(&key, os), id, "{keys}");
        }
        let map = bindings(json!([
            {"key":"alt+left", "command":"-cursorWordLeft", "when":"editorTextFocus"}
        ]));
        let left = parse_strokes("alt-left", MAC).unwrap();
        assert_eq!(map.blocked(&Keys::default(), |k| k == left), Some(1));
    }

    #[test]
    fn tab_overrides_distinguish_extension_bindings_from_native_indent() {
        let emmet = "editor.emmet.action.expandAbbreviation";
        let shortcut = Rule::parse(&json!({"key":"tab","command":emmet}), MAC)
            .unwrap()
            .shortcut;
        let tab = Keystroke::parse("tab").unwrap();
        let matches = |keys: &[KeybindingKeystroke]| tab.should_match(&keys[0]);
        assert!(matches(&shortcut.strokes));
        assert!(
            !Keystroke::parse("shift-tab")
                .unwrap()
                .should_match(&shortcut.strokes[0])
        );

        let editor = Keys::default();
        let remove_emmet = bindings(json!([{"key":"tab","command":format!("-{emmet}")}]));
        assert!(remove_emmet.removed(&editor, &shortcut));
        assert_eq!(remove_emmet.blocked(&editor, matches), None);

        let remove_indent =
            bindings(json!([{"key":"tab","command":"-tab","when":"editorTextFocus"}]));
        assert!(!remove_indent.removed(&editor, &shortcut));
        assert_eq!(remove_indent.blocked(&editor, matches), Some(1));
        let search = Keys {
            focus: 1,
            ..Default::default()
        };
        assert_eq!(remove_indent.blocked(&search, matches), None);
    }

    #[test]
    fn removes_only_a_matching_command_and_key_under_its_condition() {
        let b = bindings(json!([
            {"key":"cmd+k cmd+t", "command":"-workbench.action.selectTheme"},
            {"key":"cmd+s", "command":"-demo.save", "when":"activeEditorIsDirty"},
            {"key":"cmd+b", "command":"-workbench.action.files.save"}
        ]));
        let mut ctx = Keys::default();
        let save = parse_strokes("cmd-s", MAC).unwrap();
        assert!(b.blocked(&ctx, |keys| keys == save).is_none());
        assert_eq!(
            b.blocked(&ctx, |keys| Keystroke::parse("cmd-k")
                .unwrap()
                .should_match(&keys[0])),
            Some(2)
        );
        let extension = |id: &str| {
            Shortcut::parse(
                Binding {
                    id: id.to_owned(),
                    key: "cmd-s".into(),
                    args: None,
                    enabled: 0xffff,
                    ..Default::default()
                },
                MAC,
            )
            .unwrap()
        };
        assert!(!b.removed(&ctx, &extension("demo.save")));
        ctx.dirty = true;
        assert!(b.removed(&ctx, &extension("demo.save")));
        assert!(!b.removed(&ctx, &extension("demo.other")));
        assert_eq!(
            b.blocked(&ctx, |keys| keys == parse_strokes("cmd-b", MAC).unwrap()),
            None
        );
    }

    #[test]
    fn the_extension_host_knows_more_conditions() {
        let mode = "demo.mode =~ /^i/ && terminalFocus";
        let answers: HashMap<String, host::Answer> = serde_json::from_value(json!({
            "config.demo.on":{"enabled":1},
            mode:{"enabled":0,"open":[[2,{"all":[{"is":"terminalFocus"},{"not":"inDebugMode"}]}]]},
            "editorReadonly":{"enabled":0}
        }))
        .unwrap();
        let mut ctx = Keys {
            mask: 1,
            readonly: true,
            answers: answers.into(),
            ..Default::default()
        };
        let applies = |ctx: &Keys, when: &str| {
            let rule = json!({"key":"cmd+s", "command":"save", "when":when});
            Rule::parse(&rule, MAC).unwrap().applies(ctx)
        };
        assert!(applies(&ctx, "config.demo.on"));
        assert!(!applies(&ctx, mode));
        // Its answer goes before what the window reads from the text.
        assert!(!applies(&ctx, "editorReadonly"));
        ctx.focus = 2;
        assert!(!applies(&ctx, mode));
        ctx.mask = 2;
        assert!(applies(&ctx, mode) && !applies(&ctx, "config.demo.on"));
        // It doesn't know this editor yet.
        ctx.mask = 0;
        ctx.focus = 0;
        assert!(applies(&ctx, "editorReadonly") && !applies(&ctx, mode));
    }

    #[test]
    fn an_extension_takes_keys_away_while_its_condition_holds() {
        let removal = json!({
            "owner":"demo", "id":"workbench.action.files.save", "key":"cmd-s", "removes":true,
            "enabled":0, "open":[[3,{"is":"terminalFocus"}]]
        });
        let shortcut = Shortcut::parse(serde_json::from_value(removal).unwrap(), MAC).unwrap();
        let map = Bindings::removing(vec![shortcut], MAC);
        let save = parse_strokes("cmd-s", MAC).unwrap();
        let mut ctx = Keys {
            mask: 1,
            ..Default::default()
        };
        assert!(map.blocked(&ctx, |keys| keys == save).is_none());
        ctx.focus = 2;
        assert_eq!(map.blocked(&ctx, |keys| keys == save), Some(1));
        assert!(map.takes_away(&ctx, "save", |keys| keys == save));
        assert!(!map.takes_away(&ctx, "saveAll", |keys| keys == save));
        assert!(map.matched(&ctx, |keys| keys == save).is_none());
    }

    #[test]
    fn terminal_shortcuts_distinguish_panel_focus_from_an_active_editor() {
        let mut ctx = Keys {
            focus: 2,
            terminal_editor: true,
            ..Default::default()
        };
        assert_eq!(ctx.get("terminalFocus"), Some("true"));
        assert_eq!(ctx.get("terminalEditorActive"), Some("true"));
        assert_eq!(ctx.get("terminalEditorFocus"), Some("false"));
        ctx.terminal_editor_focus = true;
        assert_eq!(ctx.get("terminalEditorFocus"), Some("true"));
        ctx.focus = 1;
        assert_eq!(ctx.get("terminalEditorFocus"), Some("false"));
        assert_eq!(ctx.get("terminalEditorActive"), Some("true"));
    }

    #[test]
    fn when_supports_grouping_and_ignores_unknown_contexts_even_under_negation() {
        let ctx = Keys {
            focus: 1,
            extension: Some(normalized(".rs")),
            ..Default::default()
        };
        let matches = |when: &str| {
            Rule::parse(
                &json!({
                    "key": "cmd+s", "command": "save", "when": when,
                }),
                MAC,
            )
            .is_some_and(|r| r.applies(&ctx))
        };
        assert!(matches(
            "(editorTextFocus || searchInputBoxFocus) && resourceExtname == .rs"
        ));
        assert!(matches("inputFocus && resourceExtname != .js"));
        assert!(!matches("terminalFocus"));
        assert!(!matches("!unknownProvider"));
        assert!(!matches("editorTextFocus ||"));
        assert!(!matches("!unsupported =~ /something/"));
    }

    #[test]
    fn when_reads_names_of_views_with_dots() {
        let views = [
            ("view.a.list.visible", "true"),
            ("focusedView", "a.list"),
            ("activePanel", ""),
        ];
        let ctx = Keys {
            views: views.map(|(key, value)| (key.into(), value.into())).into(),
            ..Default::default()
        };
        let asks = |when: &str| {
            let rule = json!({"key": "cmd+s", "command": "save", "when": when});
            Rule::parse(&rule, MAC).is_some_and(|rule| rule.applies(&ctx))
        };
        for when in [
            "view.a.list.visible && focusedView == 'a.list'",
            "!activePanel && focusedView != 'a.tree'",
            "!testing.isPeekVisible",
        ] {
            assert!(asks(when), "{when}");
        }
        assert!(!asks("view.other.visible") && !asks("!view.other.visible"));
    }

    #[test]
    fn panel_moves_use_native_bindings_with_position_and_focus_conditions() {
        let mut keys = Keys {
            panel: true,
            panel_focus: true,
            panel_position: "left",
            ..Default::default()
        };
        for (_, id, _) in panel_position::Position::MENU {
            assert_eq!(alias(id), Some(id));
        }
        assert_eq!(alias(panel_position::RESET), Some(panel_position::RESET));
        let rule = Rule::parse(
            &json!({"key":"cmd+l", "command":panel_position::RIGHT,
                "when":"panelVisible && panelFocus && panelPosition == left"}),
            MAC,
        )
        .unwrap();
        assert!(rule.applies(&keys));
        keys.panel_focus = false;
        assert!(!rule.applies(&keys));
        keys.panel_focus = true;
        keys.panel_position = "right";
        assert!(!rule.applies(&keys));
    }

    #[test]
    fn start_and_continue_shortcuts_route_to_different_debug_commands() {
        assert_eq!(
            alias("workbench.action.debug.start"),
            Some("debug.selectAndStart")
        );
        assert_eq!(
            alias("workbench.action.debug.selectandstart"),
            Some("debug.selectAndStart")
        );
        assert_eq!(
            alias("workbench.action.debug.continue"),
            Some("debug.continue")
        );
        assert_eq!(
            alias("workbench.action.debug.selectDebugSession"),
            Some("debug.selectSession")
        );
    }

    #[test]
    fn console_shortcuts_only_match_the_focused_input() {
        let rule = Rule::parse(
            &json!({
                "key":"cmd+f10", "command":"workbench.action.debug.nextConsole",
                "when":"inDebugRepl && inputFocus && !editorFocus",
            }),
            MAC,
        )
        .unwrap();
        let mut ctx = Keys {
            focus: 3,
            ..Keys::default()
        };
        assert!(!rule.applies(&ctx));
        ctx.debug_console = true;
        assert!(rule.applies(&ctx));
        assert_eq!(
            alias("workbench.action.debug.nextConsole"),
            Some("debug.nextConsole")
        );
        assert_eq!(
            alias("workbench.action.debug.prevConsole"),
            Some("debug.prevConsole")
        );
        assert_eq!(
            alias("workbench.action.debug.selectDebugConsole"),
            Some("debug.selectConsole")
        );
    }

    #[test]
    fn reverse_shortcuts_follow_debug_context() {
        assert_eq!(
            alias("workbench.action.debug.stepBack"),
            Some("debug.stepBack")
        );
        assert_eq!(
            alias("workbench.action.debug.reverseContinue"),
            Some("debug.reverseContinue")
        );
        let rule = Rule::parse(
            &json!({
                "key":"cmd+f10", "command":"workbench.action.debug.stepBack",
                "when":"inDebugMode && debugState == stopped && stepBackSupported",
            }),
            MAC,
        )
        .unwrap();
        let mut ctx = Keys::default();
        assert!(!rule.applies(&ctx));
        ctx.debug_state = Some("stopped");
        assert!(!rule.applies(&ctx));
        ctx.step_back = true;
        assert!(rule.applies(&ctx));
        ctx.debug_state = Some("running");
        assert!(!rule.applies(&ctx));
    }

    #[test]
    fn punctuation_and_os_variants_follow_the_gpui_keymap() {
        assert_eq!(chord("ctrl+- alt++").as_deref(), Some("ctrl-- alt-+"));
        let strokes = |keys: &str| parse_strokes(&chord(keys).unwrap(), MAC).unwrap();
        assert_eq!(
            strokes("cmd+shift+[ option+arrowleft"),
            strokes("Cmd-Shift-[ alt+left")
        );
        assert!(chord("meta+").is_none());
        // Tests have the layout of the United States.
        assert_eq!(chord("Cmd+[KeyB]").as_deref(), Some("cmd-[keyb]"));
        assert_eq!(
            strokes("cmd+[KeyK] shift+[Digit1] [F5]"),
            strokes("cmd+k shift+1 f5")
        );
        assert!(chord("cmd+[KeyÄ]").is_none());
        let value = json!({"command":"-workbench.action.files.save","key":"ctrl+s"});
        let removed = |os| Rule::parse(&value, os).unwrap().removes_default.len();
        assert_eq!([removed(MAC), removed(OperatingSystem::Linux)], [0, 1]);
        assert_eq!(alias("workbench.action.openSettings"), Some("settings"));
        assert_eq!(
            alias("workbench.action.openGlobalKeybindingsFile"),
            Some("keybindings")
        );
    }
}
