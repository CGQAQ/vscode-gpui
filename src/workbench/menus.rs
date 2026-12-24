//! Native commands and shortcuts contributed by Code - OSS extensions.
mod alternatives;
mod bar;
mod explorer;
mod group_titles;
mod line;
mod notebook_toolbar;
mod page;
mod places;
pub(super) mod pressed;
mod run_button;
mod scm;
mod spots;
mod title;
mod tree;
pub(super) mod user;
use super::*;
pub(super) use alternatives::Choice;
pub(super) use bar::Added;
#[cfg(feature = "smoke")]
pub(super) use explorer::ExplorerAction;
use gpui::{App, FocusHandle, KeybindingKeystroke, Keystroke, OperatingSystem, Subscription};
use gpui_kit::component::input;
use host::{Binding, MenuEntry, Menus};
pub(super) use notebook_toolbar::NotebookButton;
#[cfg(all(windows, feature = "smoke"))]
pub(super) use page::{PageCommand, Shown};
use parts::toolbar::Pressed;
pub(super) use places::PlaceButton;
pub(super) use scm::{ScmCommand, ScmTarget};
pub(super) use spots::{MenuSpot, between};
use std::time::Instant;
use terminals::skip::Bound;
pub(super) use title::{TitleArt, name as entry_name};
pub(super) use tree::{TreeCommand, TreeTarget};
pub(super) use user::{alias as native_id, shortcuts};

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct MenuCommand {
    pub id: String,
    pub resource: Option<PathBuf>,
    pub explorer: bool,
    pub menu_uri: Option<String>,
}

type Pointer = gpui::Point<gpui::Pixels>;

struct TabRequest {
    id: u64,
    /// From Open Editors.
    list: bool,
    context: Value,
    position: Pointer,
    _fallback: Task<()>,
}

struct ExplorerRequest {
    id: u64,
    path: PathBuf,
    folder: bool,
    position: Pointer,
    _fallback: Task<()>,
}

struct Shortcut {
    binding: Binding,
    strokes: Vec<KeybindingKeystroke>,
    label: String,
}

impl Shortcut {
    fn parse(binding: Binding, os: OperatingSystem) -> Option<Self> {
        let strokes = parse_strokes(&binding.key, os)?;
        let label = key_label(&strokes, os);
        Some(Self {
            binding,
            strokes,
            label,
        })
    }

    /// Whether the condition of the extension is met.
    fn holds(&self, ctx: &user::Keys) -> bool {
        let Binding { enabled, open, .. } = &self.binding;
        ctx.agrees(*enabled, open)
    }
}

/// Keys as VS Code writes them in menus and lists: "Ctrl+Shift+P" or "⇧⌘P".
pub(super) fn key_label(strokes: &[KeybindingKeystroke], os: OperatingSystem) -> String {
    let one = |stroke: &KeybindingKeystroke| {
        let stroke = stroke.inner();
        if os == OperatingSystem::Mac {
            return stroke.display(os).to_string();
        }
        let held = stroke.modifiers;
        let mut text = String::new();
        for (held, name) in [
            (held.control, "Ctrl+"),
            (held.shift, "Shift+"),
            (held.alt, "Alt+"),
            (
                held.platform,
                if os == OperatingSystem::Windows {
                    "Windows+"
                } else {
                    "Super+"
                },
            ),
        ] {
            if held {
                text.push_str(name);
            }
        }
        match stroke.key.as_str() {
            "left" => text.push_str("LeftArrow"),
            "right" => text.push_str("RightArrow"),
            "up" => text.push_str("UpArrow"),
            "down" => text.push_str("DownArrow"),
            "pageup" => text.push_str("PageUp"),
            "pagedown" => text.push_str("PageDown"),
            "back" => text.push_str("BrowserBack"),
            "forward" => text.push_str("BrowserForward"),
            key => {
                let mut rest = key.chars();
                text.extend(rest.next().into_iter().flat_map(char::to_uppercase));
                text.push_str(rest.as_str());
            }
        }
        text
    };
    strokes.iter().map(one).collect::<Vec<_>>().join(" ")
}

fn parse_strokes(key: &str, os: OperatingSystem) -> Option<Vec<KeybindingKeystroke>> {
    key.split_whitespace()
        .map(|part| {
            Keystroke::parse_with_os(part, os)
                .ok()
                .map(KeybindingKeystroke::from_keystroke)
        })
        .collect::<Option<Vec<_>>>()
        .filter(|v| !v.is_empty())
}

/// The keys that an editor has of its own, with what they run.
pub(super) fn text_keys(os: OperatingSystem) -> impl Iterator<Item = (&'static str, &'static str)> {
    shortcuts::extra_keys(os)
}

/// Whether a pressed key is the one that a list of keys names.
pub(super) fn is_key(key: &Keystroke, name: &str, os: OperatingSystem) -> bool {
    let strokes = parse_strokes(&user::native_keys(name, os), os);
    strokes.is_some_and(|all| matches!(all.as_slice(), [only] if key.should_match(only)))
}

/// Whether AltGr is the same as Ctrl+Alt. It only exists on Windows.
pub(super) const ALT_GR: &str = "keyboard.mapAltGrToCtrlAlt";

/// GPUI leaves out its shortcuts if a key could type something.
fn run_binding(event: &gpui::KeystrokeEvent, w: &mut Window, cx: &mut App) -> bool {
    let keys = cx.key_bindings();
    let (found, _) = (keys.borrow())
        .bindings_for_input(std::slice::from_ref(&event.keystroke), &event.context_stack);
    let Some(binding) = found.first() else {
        return false;
    };
    w.dispatch_action(binding.action().boxed_clone(), cx);
    true
}

struct Pending {
    // Each key as reported, and as a shortcut file spells it if that differs.
    strokes: Vec<(Keystroke, Option<Keystroke>)>,
    focus: Option<FocusHandle>,
    started: Instant,
}

pub(super) struct Contributions {
    state: Option<Menus>,
    user: user::Bindings,
    pub(super) palette_keys: user::Keys,
    pub(super) palette_focus: u16,
    pub(super) define: Option<shortcuts::Define>,
    shortcuts: Vec<Shortcut>,
    /// Keys that extensions take away from commands of the app.
    removals: user::Bindings,
    /// What the host says about conditions of the user's own shortcuts.
    answers: std::rc::Rc<std::collections::HashMap<String, host::Answer>>,
    /// What extensions ask for in conditions, and the last answer.
    pub(super) asked: user::Asked,
    alt_held: bool,
    pub(super) spots: spots::Spots,
    pending: Option<Pending>,
    explorer: Option<ExplorerRequest>,
    tab: Option<TabRequest>,
    page: Option<page::Request>,
    line: Option<line::Request>,
    /// The places with buttons that the host knows.
    places: Option<Value>,
    /// The command that somebody chose last to run a file.
    last_run: Option<String>,
    waiting: Option<spots::Waiting>,
    #[cfg(feature = "smoke")]
    pub(super) shown: Option<page::Shown>,
    sequence: u64,
    _interceptor: Subscription,
}

impl Contributions {
    pub(super) fn menus(&self) -> Option<&Menus> {
        self.state.as_ref()
    }

    /// Whether somebody took keys away or added some, except for extensions
    /// that only add them.
    fn has_rules(&self) -> bool {
        !self.user.is_empty() || !self.removals.is_empty()
    }

    /// Whether this key no longer runs this command.
    fn takes_away(
        &self,
        ctx: &user::Keys,
        id: &str,
        matches: impl Fn(&[KeybindingKeystroke]) -> bool,
    ) -> bool {
        self.user.takes_away(ctx, id, &matches) || self.removals.takes_away(ctx, id, &matches)
    }

    /// The length of a shortcut of the app that is gone.
    fn blocked(
        &self,
        ctx: &user::Keys,
        matches: impl Fn(&[KeybindingKeystroke]) -> bool,
    ) -> Option<usize> {
        let own = self.user.blocked(ctx, &matches);
        own.or_else(|| self.removals.blocked(ctx, &matches))
    }

    /// How many conditions of the user the host has answered.
    #[cfg(feature = "smoke")]
    pub(super) fn answered(&self) -> usize {
        self.answers.len()
    }

    pub(super) fn has_user_keys(&self) -> bool {
        !self.user.is_empty()
    }

    /// Whether the next key ends a chord.
    pub(super) fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Take the user's own shortcuts from another file.
    pub(super) fn follow_keys(
        &mut self,
        keys: anyhow::Result<PathBuf>,
        revision: usize,
        window: &Window,
        cx: &mut Context<Workbench>,
    ) {
        self.user = user::Bindings::watch(keys, revision, window, cx);
        self.pending = None;
    }

    /// `keys` is the file with the user's own shortcuts.
    pub(super) fn new(
        keys: anyhow::Result<PathBuf>,
        window: &Window,
        cx: &mut Context<Workbench>,
    ) -> Self {
        // An interceptor of its own lets us unload bindings on a host restart
        // without leaving app-wide shortcuts in the keymaps of others.
        let owner = cx.weak_entity();
        let subscription = cx.intercept_keystrokes(move |event, window, cx| {
            let shown = view::popup_menu::workbench_of(window, cx);
            // What the app draws over the window has all keys.
            if shown.as_ref() != Some(&owner)
                || window.has_active_prompt()
                || view::popup_menu::is_open(window, cx)
            {
                return;
            }
            let _ = owner.update(cx, |wb, cx| {
                if wb.developer_key(event, window, cx) {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                // A recorder must consume the chord before text input, user
                // rules, extension commands or the global keymap can see it.
                let written = shifted::written(&event.keystroke, cx);
                let recorded = written.as_ref().unwrap_or(&event.keystroke);
                if wb.shortcuts_key(recorded, window, cx)
                    || wb.tool_key(&event.keystroke, window, cx)
                    || wb.preferences_key(&event.keystroke, window, cx)
                    || wb.modal_key(&event.keystroke, window, cx)
                {
                    wb.contributions.pending = None;
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                // Bound cursor actions can consume the event before key capture.
                if let Some(editor) = wb.tabs.get(wb.active).and_then(Tab::text_editor)
                    && editor.focus_handle(cx).is_focused(window)
                {
                    wb.selection_input.key(editor.entity_id(), cx);
                    let held = event.keystroke.modifiers;
                    wb.completion.erasing = event.keystroke.key == "backspace"
                        && !(held.control || held.alt || held.platform || held.function);
                }
                // Text input (including IME input) breaks an Escape sequence
                // even though it bypasses command and extension keybindings.
                if event.keystroke.key != "escape" {
                    wb.zen.escape = None;
                }
                // A key that was typed after a suggestion was accepted must
                // not get in front of its text.
                if wb.hold_key(&event.keystroke, window, cx)
                    || wb.commit_key(&event.keystroke, window, cx)
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if wb.action_list_key(&event.keystroke, window, cx)
                    || wb.accessible_key(&event.keystroke, window, cx)
                    || wb.hover_key(&event.keystroke, window, cx)
                    || wb.color_key(&event.keystroke, window, cx)
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                match wb.toolbar_key(&event.keystroke, window, cx) {
                    Pressed::Done => {
                        window.prevent_default();
                        return cx.stop_propagation();
                    }
                    Pressed::Button => return,
                    Pressed::Other => {}
                }
                if event.input_preference == gpui::InputPreference::CharacterInput {
                    // A chord may deliberately end in a printable key. Only
                    // resume a live chord from the same focused control.
                    let is_chord = wb.contributions.pending.as_ref().is_some_and(|p| {
                        p.focus == window.focused(cx)
                            && p.started.elapsed() < Duration::from_secs(5)
                    });
                    let is_shortcut = wb.settings.get(ALT_GR, "") == true;
                    if (is_chord || is_shortcut) && wb.extension_key(&event.keystroke, window, cx)
                        || is_shortcut && run_binding(event, window, cx)
                    {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                    return;
                }
                // The user gave a key of a part of the window to a command.
                if let Some(is_done) = wb.given_key(&event.keystroke, window, cx) {
                    if is_done {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                    return;
                }
                if (wb.extension_goes_first(&event.keystroke, window, cx)
                    && wb.extension_key(&event.keystroke, window, cx))
                    || wb.replacement_key(&event.keystroke,window,cx)
                    || wb.comment_key(&event.keystroke, window, cx)
                    || wb.console_key(&event.keystroke, window, cx)
                    // Tab accepts a visible suggestion or advances a snippet
                    // before an extension binding (e.g. Emmet) can claim it.
                    || wb.names_key(&event.keystroke, window, cx)
                    || wb.choices_key(&event.keystroke, window, cx)
                    || wb.inline_key(&event.keystroke, window, cx)
                    || wb.completion_key(&event.keystroke, window, cx)
                    || wb.signature_key(&event.keystroke, window, cx)
                    || wb.filter_tab(&event.keystroke, window, cx)
                    || wb.snippet_key(&event.keystroke, window, cx)
                    || wb.shell_key(&event.keystroke, window, cx)
                    || wb.notice_key(&event.keystroke, window, cx)
                    || wb.tab_focus_key(&event.keystroke, window, cx)
                    || wb.peek_key(&event.keystroke, window, cx)
                    || wb.stop_key(&event.keystroke, window, cx)
                    || wb.extension_key(&event.keystroke, window, cx)
                    || wb.part_key(&event.keystroke, window, cx)
                    || wb.recall_key(&event.keystroke, window, cx)
                    || wb.parts_key(&event.keystroke, window, cx)
                    || wb.problem_key(&event.keystroke, window, cx)
                    || wb.refactor_key(&event.keystroke, window, cx)
                    || wb.output_key(&event.keystroke, window, cx)
                    || wb.comment_list_key(&event.keystroke, window, cx)
                    || wb.test_peek_key(&event.keystroke, window, cx)
                    || wb.task_key(&event.keystroke, window, cx)
                    // Input's own arrow keys run before view key listeners.
                    || wb.search_editor_key(&event.keystroke, window, cx)
                    || wb.console_cycle_key(&event.keystroke, window, cx)
                    || wb.console_part_key(&event.keystroke, window, cx)
                    || wb.terminal_key(&event.keystroke, window, cx)
                    || wb.terminal_shortcut(&event.keystroke, window, cx)
                    || wb.empty_hint_key(&event.keystroke, window, cx)
                {
                    wb.zen.escape = None;
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });
        });
        Self {
            state: None,
            user: user::Bindings::watch(keys, 0, window, cx),
            palette_keys: user::Keys::default(),
            palette_focus: 0,
            define: None,
            shortcuts: vec![],
            removals: Default::default(),
            answers: Default::default(),
            asked: Default::default(),
            alt_held: false,
            spots: Default::default(),
            pending: None,
            explorer: None,
            tab: None,
            page: None,
            line: None,
            places: None,
            last_run: None,
            waiting: None,
            #[cfg(feature = "smoke")]
            shown: None,
            sequence: 0,
            _interceptor: subscription,
        }
    }

    pub(super) fn set(&mut self, mut menus: Option<Menus>, cx: &App) {
        if menus.is_none()
            || menus.as_ref().map(|s| (&s.path, &s.menu_uri, &s.panel))
                != self
                    .state
                    .as_ref()
                    .map(|s| (&s.path, &s.menu_uri, &s.panel))
        {
            self.pending = None;
        }
        self.shortcuts.clear();
        self.removals = Default::default();
        self.answers = Default::default();
        if menus.is_none() {
            self.explorer = None;
            self.tab = None;
            self.line = None;
            self.asked = Default::default();
            self.spots = Default::default();
        }
        if let Some(state) = &mut menus {
            let os = cx.platform_info().os;
            let (removals, added): (Vec<_>, Vec<_>) = (state.bindings.drain(..))
                .filter_map(|binding| Shortcut::parse(binding, os))
                .partition(|shortcut| shortcut.binding.removes);
            self.answers = std::mem::take(&mut state.rules).into();
            self.shortcuts = added;
            self.removals = user::Bindings::removing(removals, os);
        }
        self.state = menus;
    }

    /// The shortcut that buttons and menus name: the user's before those of extensions.
    fn shortcut(&self, id: &str, mask: u32) -> Option<&str> {
        let keys = user::Keys::state(mask, &self.answers);
        let (now, later) = self.user.shown(&keys, id);
        let left = |s: &&Shortcut| s.binding.id == id && !self.user.removed(&keys, s);
        let mut own = self.shortcuts.iter().rev().filter(left);
        let first = own.clone().find(|s| s.binding.enabled & mask != 0);
        let open = |s: &&Shortcut| s.binding.open.iter().any(|(states, _)| states & mask != 0);
        let own = first.or_else(|| own.find(open)).map(|s| s.label.as_str());
        now.or(own).or(later)
    }

    fn append(
        &self,
        entries: &[MenuEntry],
        mask: u32,
        path: Option<&Path>,
        explorer: bool,
    ) -> NativeMenu {
        Self::build_menu(entries, mask, &|item, id| {
            let action = MenuCommand {
                id: id.to_owned(),
                resource: path.map(Path::to_owned),
                menu_uri: self.state.as_ref().and_then(|s| s.menu_uri.clone()),
                explorer,
            };
            let label = match self.shortcut(id, mask) {
                Some(shortcut) => format!("{}    {}", item.title, shortcut),
                None => item.title.clone(),
            };
            (label, Box::new(action))
        })
    }

    pub(super) fn build_menu<'a>(
        entries: impl IntoIterator<Item = &'a MenuEntry>,
        mask: u32,
        make_action: &impl Fn(&MenuEntry, &str) -> (String, Box<dyn gpui::Action>),
    ) -> NativeMenu {
        Self::add_to_menu(NativeMenu::new(), entries, mask, make_action)
    }

    /// The same below what the menu has already.
    pub(super) fn add_to_menu<'a>(
        mut menu: NativeMenu,
        entries: impl IntoIterator<Item = &'a MenuEntry>,
        mask: u32,
        make_action: &impl Fn(&MenuEntry, &str) -> (String, Box<dyn gpui::Action>),
    ) -> NativeMenu {
        let mut group = None;
        for item in entries {
            if item.visible & mask == 0 {
                continue;
            }
            let children = if item.children.is_empty() {
                None
            } else {
                let submenu = Self::build_menu(&item.children, mask, make_action);
                if submenu.is_empty() {
                    continue;
                }
                Some(submenu)
            };
            if group.is_some_and(|g| g != item.group.as_str()) {
                menu = menu.separator();
            }
            group = Some(item.group.as_str());
            if let Some(children) = children {
                menu = menu.submenu(item.title.clone(), children);
            } else if let Some(id) = &item.id {
                let (label, action) = make_action(item, id);
                menu = menu.menu_with_disabled(label, item.enabled & mask == 0, action);
            }
        }
        menu
    }
}

impl Workbench {
    fn menu_panel(&self) -> Option<&str> {
        (self.tabs.get(self.active)?.pane()).map(|pane| pane.id.as_str())
    }

    pub(super) fn menu_uri(&self) -> Option<&str> {
        match self.tabs.get(self.active)? {
            Tab::Virtual(doc) => Some(&doc.uri),
            Tab::Doc(doc) if doc.path.is_none() => doc.address.as_deref()?.to_str(),
            Tab::Images(pair) => Some(&pair.modified),
            _ => self.diff_uri(),
        }
    }

    /// Whether the active editor can be split or stand beside a new file.
    pub(super) fn has_split_tools(&self) -> bool {
        matches!(self.tabs.get(self.active), Some(Tab::Doc(_))) || self.menu_uri().is_none()
    }

    // Each bit represents one combination of focus, dirty state and selection.
    // The bit for several selections says in a comparison that the cursor is
    // in the original side.
    // Keep the bit order in sync with host/src/menus.mjs.
    pub(super) fn menu_mask(&self, focus: u16, cx: &App) -> u32 {
        let Some(state) = &self.contributions.state else {
            return 0;
        };
        let current = match self.tabs.get(self.active) {
            Some(Tab::Doc(doc)) => Some(doc),
            _ => None,
        };
        let book = match self.tabs.get(self.active) {
            Some(Tab::Notebook(book)) => Some(&book.id),
            _ => None,
        };
        if state.notebook.as_ref().map(|menu| &menu.id) != book
            || state.path.as_deref() != current.and_then(|doc| doc.path.as_deref())
            || state.menu_uri.as_deref() != self.menu_uri()
            || state.panel.as_deref() != self.menu_panel()
        {
            return 0;
        }
        let mut index = focus << 2;
        let cell = self.focused_cell().filter(|_| focus == 0);
        if self
            .tabs
            .get(self.active)
            .and_then(Tab::editor)
            .or(cell)
            .is_some_and(|editor| editor.read(cx).selections().len() > 1)
        {
            index |= 16;
        }
        if cell.is_some_and(|cell| !cell.read(cx).selected_range().is_empty()) {
            index |= 1;
        }
        if self.active_comparison().is_some()
            && let Some((is_old, selects)) = self.compared_selection(cx)
        {
            index = index & !16 | u16::from(selects) | u16::from(is_old) << 4;
        }
        if let Some(Tab::Virtual(doc)) = self.tabs.get(self.active) {
            if !doc.editor.read(cx).selected_range().is_empty() {
                index |= 1;
            }
            if doc.dirty() {
                index |= 2;
            }
        }
        if let Some(doc) = current {
            if !doc.editor.read(cx).selected_range().is_empty() {
                index |= 1;
            }
            if doc.dirty() {
                index |= 2;
            }
        }
        1 << index
    }

    pub(super) fn palette_shortcut(&self, id: &str, default: &str, cx: &App) -> String {
        let bindings = &self.contributions.user;
        let ctx = &self.contributions.palette_keys;
        if let Some(label) = bindings.label(ctx, id) {
            return label.to_owned();
        }
        let os = cx.platform_info().os;
        let Some(keys) = parse_strokes(&user::native_keys(default, os), os) else {
            return String::new();
        };
        let same = |strokes: &[KeybindingKeystroke]| strokes == keys;
        if bindings.matched(ctx, same).is_some()
            || self.contributions.blocked(ctx, same).is_some()
            || self.contributions.takes_away(ctx, id, same)
        {
            return String::new();
        }
        key_label(&keys, os)
    }

    pub(super) fn palette_entries<'a>(
        &'a self,
        cx: &App,
    ) -> impl Iterator<Item = (&'a host::Contribution, Option<&'a str>)> {
        let mask = self.menu_mask(self.contributions.palette_focus, cx);
        self.extensions
            .iter()
            .flat_map(|ext| &ext.commands)
            .chain(&self.builtin_commands)
            // Profile commands are also available before the host starts.
            .filter(|cmd| !matches!(cmd.id.as_str(), PROFILE_IMPORT | PROFILE_EXPORT))
            .filter_map(move |cmd| {
                let state = self.contributions.state.as_ref()?;
                let enabled = *state.palette.get(&cmd.id)?;
                let keys = &self.contributions.palette_keys;
                let bindings = &self.contributions.user;
                (enabled & mask != 0).then(|| {
                    let label = bindings.label(keys, &cmd.id).or_else(|| {
                        self.contributions
                            .shortcuts
                            .iter()
                            .rev()
                            .find(|s| {
                                s.binding.id == cmd.id
                                    && s.holds(keys)
                                    && !bindings.removed(keys, s)
                                    && bindings
                                        .matched(keys, |strokes| strokes == s.strokes)
                                        .is_none()
                            })
                            .map(|s| s.label.as_str())
                    });
                    (cmd, label)
                })
            })
    }

    pub(super) fn editor_menu(&self, title: bool, cx: &App) -> NativeMenu {
        self.editor_menu_at(title, 0., 0, cx)
    }

    /// What extensions have in the menu of an editor.
    pub(super) fn contributed_menu(&self, mask: u32) -> NativeMenu {
        match &self.contributions.state {
            Some(state) => {
                (self.contributions).append(&state.editor, mask, self.active_path(), false)
            }
            None => NativeMenu::new(),
        }
    }

    pub(super) fn editor_menu_at(
        &self,
        title: bool,
        width: f32,
        focus: u16,
        cx: &App,
    ) -> NativeMenu {
        let mask = self.menu_mask(focus, cx);
        let mut menu = if title {
            self.title_overflow(width, mask, cx)
        } else {
            self.contributed_menu(mask)
        };
        if !menu.is_empty() {
            menu = menu.separator();
        }
        if !title {
            menu = self.cursor_debug_menu(menu, cx);
            if self.can_comment(false, cx) {
                menu = menu.menu("Add Comment", Box::new(Cmd("workbench.action.addComment")));
            }
            if self.can_comment(true, cx) {
                menu = menu.menu(
                    "Add File Comment",
                    Box::new(Cmd("workbench.action.addFileComment")),
                );
            }
        }
        if title && self.edits_message() {
            let discard = source_control::helper::DISCARD;
            menu = menu.menu("Cancel", Box::new(Cmd(discard))).separator();
        }
        if title {
            let bar = self.toolbar(toolbars::EDITOR, cx);
            let hidden = (self.own_title_tools().into_iter())
                .filter(|(id, _)| bar.hides(shortcuts::known_name(id)));
            menu = hidden.fold(menu, |menu, (id, title)| {
                menu.menu(title, Box::new(Cmd(id)))
            });
            menu = menu.menu("Show All Commands…", Box::new(Cmd("commands")));
            if matches!(self.tabs.get(self.active), Some(Tab::Terminal(_))) {
                menu = menu
                    .menu(
                        "New Terminal in Editor Area",
                        Box::new(Cmd(terminals::editor::NEW)),
                    )
                    .menu(
                        "New Terminal to the Side",
                        Box::new(Cmd(terminals::editor::SIDE)),
                    )
                    .menu(
                        "Move Terminal into Panel",
                        Box::new(Cmd(terminals::editor::TO_PANEL)),
                    )
                    .menu(
                        "Move Terminal into New Window",
                        Box::new(Cmd(auxiliary::MOVE_TERMINAL)),
                    )
                    .menu("Kill Terminal", Box::new(Cmd(terminals::editor::KILL)));
            } else if self.diff_uri().is_some() {
                menu = menu
                    .menu(
                        "Go to Previous Change",
                        Box::new(Cmd(diff::commands::PREVIOUS)),
                    )
                    .menu("Go to Next Change", Box::new(Cmd(diff::commands::NEXT)));
                menu = self.comparison_menu(menu);
            } else if let Some(page) = self.active_multi_diff() {
                menu = self.comparison_menu(page.menu(menu));
            } else if self.active_shortcuts().is_some() {
                menu = shortcuts::title_menu(menu.separator());
            } else if self.active_merge().is_some() {
                menu = self.merge_menu(menu);
            } else {
                if let Some(layout) = self.customize_menu() {
                    menu = menu.submenu("Customize Notebook...", layout).separator();
                }
                if self.active_path().is_some() {
                    menu = menu.menu(
                        "Compare Active File with Saved",
                        Box::new(Cmd("compareSaved")),
                    );
                }
                menu = menu
                    .menu("Toggle Word Wrap", Box::new(Cmd("wrap")))
                    .menu("Toggle Minimap", Box::new(Cmd(minimap::TOGGLE)))
                    .menu("Toggle Sticky Scroll", Box::new(Cmd(sticky::TOGGLE)))
                    .menu("Fold", Box::new(Cmd("editor.fold")))
                    .menu("Unfold", Box::new(Cmd("editor.unfold")))
                    .menu("Fold All", Box::new(Cmd("editor.foldAll")))
                    .menu("Unfold All", Box::new(Cmd("editor.unfoldAll")));
            }
            if self.groups.split() {
                menu = menu
                    .menu(
                        "Toggle Editor Group Layout",
                        Box::new(Cmd("group.toggleLayout")),
                    )
                    .menu("Move Editor into Other Group", Box::new(Cmd("group.move")))
                    .menu(
                        "Join Group with Next Group",
                        Box::new(Cmd(group_merge::JOIN)),
                    )
                    .menu("Join All Editor Groups", Box::new(Cmd("group.join")))
                    .menu_with_check(
                        "Lock Group",
                        self.groups.locked_focus(),
                        Box::new(Cmd(group_merge::TOGGLE)),
                    );
            }
            menu = menu
                .menu("Split Editor", Box::new(Cmd("split")))
                .menu(
                    "Split Editor Orthogonal",
                    Box::new(Cmd("workbench.action.splitEditorOrthogonal")),
                )
                .submenu(
                    "Editor Layout",
                    self.halves_menu(
                        NativeMenu::new()
                            .menu("Split Up", Box::new(Cmd("workbench.action.splitEditorUp")))
                            .menu("Split Down", Box::new(Cmd("split.down")))
                            .menu(
                                "Split Left",
                                Box::new(Cmd("workbench.action.splitEditorLeft")),
                            )
                            .menu(
                                "Split Right",
                                Box::new(Cmd("workbench.action.splitEditorRight")),
                            ),
                    ),
                );
            if !self.tabs.is_empty() {
                if self.groups.is_preview(self.active) {
                    menu = menu.menu("Keep Open", Box::new(Cmd("group.keep")));
                }
                menu = if self.groups.is_pinned(self.active) {
                    menu.menu("Unpin Editor", Box::new(Cmd("group.unpin")))
                } else {
                    menu.menu("Pin Editor", Box::new(Cmd("group.pin")))
                };
            }
            let previews = self.settings.get("workbench.editor.enablePreview", "") != false;
            menu = menu.menu_with_check(
                "Enable Preview Editors",
                previews,
                Box::new(Cmd(view::tab_strip::KEEP)),
            );
            menu.menu("Close Editor", Box::new(Cmd("close")))
                .menu(
                    "Close Saved Editors in Group",
                    Box::new(Cmd(closing::SAVED)),
                )
                .menu("Close All Editors in Group", Box::new(Cmd(closing::GROUP)))
                .separator()
                .menu(
                    "Configure Editors",
                    Box::new(Cmd(settings::filtered::EDITORS)),
                )
        } else if let Some(doc) = self.tabs.get(self.active).and_then(Tab::text) {
            let capabilities = doc
                .editor
                .read(cx)
                .context_menu_capabilities()
                .code_editor(false)
                .selection(self.can_copy(&doc.editor, cx));
            if self.host.is_some() {
                if self.link_at_cursor(cx) {
                    menu = menu.menu("Open Link", Box::new(Cmd("editor.action.openLink")));
                }
                // Only show commands installed in this build of the workbench.
                for id in [
                    "definition",
                    "references",
                    "gotoSymbol",
                    "editor.action.linkedEditing",
                    "renameSymbol",
                    "codeAction",
                    "format",
                    formatters::DOCUMENT_WITH,
                    "formatSelection",
                    formatters::SELECTION_WITH,
                ] {
                    if self.formatters.hide(id) {
                        continue;
                    }
                    if let Some((_, title, _)) = COMMANDS.iter().find(|entry| entry.0 == id) {
                        menu = menu.menu(*title, Box::new(Cmd(id)));
                    }
                }
                menu = menu
                    .submenu(
                        "Peek",
                        NativeMenu::new()
                            .menu(
                                "Peek Definition",
                                Box::new(Cmd("editor.action.peekDefinition")),
                            )
                            .menu(
                                "Peek Declaration",
                                Box::new(Cmd("editor.action.peekDeclaration")),
                            )
                            .menu(
                                "Peek Type Definition",
                                Box::new(Cmd("editor.action.peekTypeDefinition")),
                            )
                            .menu(
                                "Peek Implementations",
                                Box::new(Cmd("editor.action.peekImplementation")),
                            )
                            .menu(
                                "Peek References",
                                Box::new(Cmd("editor.action.referenceSearch.trigger")),
                            )
                            .menu(
                                "Peek Call Hierarchy",
                                Box::new(Cmd("editor.showCallHierarchy")),
                            )
                            .menu(
                                "Peek Type Hierarchy",
                                Box::new(Cmd("editor.showTypeHierarchy")),
                            ),
                    )
                    .separator();
            }
            menu.text(capabilities)
                .menu("Paste As...", Box::new(Cmd("pasteAs")))
        } else {
            menu
        }
    }

    pub(super) fn has_tab_contributions(&self) -> bool {
        self.contributions.state.as_ref().is_some_and(|s| s.tab)
    }

    /// The menu of an editor in Open Editors.
    pub(super) fn open_list_menu(
        &mut self,
        ix: usize,
        position: Pointer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let own = self
            .contributions
            .state
            .as_ref()
            .is_some_and(|state| state.open_editors);
        self.request_tab_menu(ix, true, own, position, window, cx);
    }

    pub(super) fn open_tab_menu(
        &mut self,
        ix: usize,
        position: Pointer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let own = self.has_tab_contributions();
        self.request_tab_menu(ix, false, own, position, window, cx);
    }

    /// Extensions fill in their entries first, when they have any. `list`
    /// asks for the menu of Open Editors.
    fn request_tab_menu(
        &mut self,
        ix: usize,
        list: bool,
        contributed: bool,
        position: Pointer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.contributions.explorer = None;
        self.contributions.tab = None;
        let Some(context) = self.tab_context(ix, cx) else {
            return;
        };
        if !contributed {
            self.menu_of_tab(ix, list, NativeMenu::new())
                .show(position, window, cx);
            return;
        }
        self.contributions.sequence += 1;
        let id = self.contributions.sequence;
        let fallback = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = this.update_here(cx, |wb, window, cx| wb.tab_reply(id, &[], window, cx));
        });
        self.send(json!({"type":"tabMenu","id":id,"tab":context,"list":list}));
        self.contributions.tab = Some(TabRequest {
            id,
            list,
            context,
            position,
            _fallback: fallback,
        });
    }

    pub(super) fn tab_reply(
        &mut self,
        id: u64,
        items: &[MenuEntry],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .contributions
            .tab
            .as_ref()
            .is_some_and(|request| request.id == id)
        {
            return;
        }
        let request = self.contributions.tab.take().unwrap();
        let Some(tab_id) = request.context["id"].as_str() else {
            return;
        };
        let Some(ix) = self.tabs.iter().position(|t| t.tab_id() == tab_id) else {
            return;
        };
        // A host reply can race a move, pin, Save As, or another right click.
        if self.tab_context(ix, cx).as_ref() != Some(&request.context) {
            return;
        }
        let menu = Contributions::build_menu(items, 1, &|item, command| {
            (
                item.title.clone(),
                Box::new(tabs::TabAction::Extension(
                    tab_id.into(),
                    command.into(),
                    request.list,
                )),
            )
        });
        #[cfg(feature = "smoke")]
        if std::env::var_os("CODE_GPUI_TAB_CONTEXT_PROBE").is_some() {
            assert!(!menu.is_empty());
            smoke::select_tab_command(items, tab_id, window, cx);
            return;
        }
        #[cfg(feature = "smoke")]
        if smoke::keeps_menu(self.tabs[ix].title(), request.position) {
            return;
        }
        self.menu_of_tab(ix, request.list, menu)
            .show(request.position, window, cx);
    }

    fn menu_of_tab(&self, ix: usize, list: bool, menu: NativeMenu) -> NativeMenu {
        if list {
            self.list_menu(ix, menu)
        } else {
            self.tab_menu(ix, menu)
        }
    }

    pub(super) fn run_menu(
        &mut self,
        action: &MenuCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !action.explorer && action.menu_uri.as_deref() != self.menu_uri() {
            return;
        }
        if !action.explorer
            && let Some(uri) = &action.menu_uri
        {
            self.send(json!({"type":"command","id":action.id,"args":[],"resourceUri":uri}));
        } else if action.explorer || action.resource.as_deref() == self.active_path() {
            self.invoke_binding(&action.id, None, action.resource.as_deref(), window, cx);
        }
    }

    pub(super) fn invoke_binding(
        &mut self,
        id: &str,
        arg: Option<Value>,
        resource: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if cursor_motion::handles(id) {
            self.move_cursor(id, arg.as_ref().unwrap_or(&Value::Null), false, window, cx);
            return;
        }
        if id == "tab" {
            self.editor_tab(window, cx);
            return;
        }
        let args = arg.as_ref().unwrap_or(&Value::Null);
        if self.editor_command(id, args, false, window, cx) {
            return;
        }
        if id == "editor.action.pasteAs" {
            self.paste_action(false, arg, window, cx);
            return;
        }
        if updates::handles(id) {
            self.update_command(id, args, window, cx);
            return;
        }
        if arg.is_some() && self.log_command_with(id, args, window, cx) {
            return;
        }
        if tab_moves::handles(id) {
            self.move_editor_command(id, arg.as_ref().unwrap_or(&Value::Null), window, cx);
            return;
        }
        if linked::is_split(id) {
            self.split_editor(id, window, cx);
            return;
        }
        let task_filter = arg.is_some()
            && matches!(
                id,
                "workbench.action.tasks.runTask"
                    | "workbench.action.tasks.terminate"
                    | "workbench.action.tasks.restartTask"
            );
        if task_filter
            && (!self.require_trust(cx) || (self.host.is_none() && !self.start_host(window, cx)))
        {
            return;
        }
        if let Some(native) = user::alias(id)
            && !task_filter
            && !(id == "editor.action.insertSnippet" && arg.is_some())
        {
            self.command(&Cmd(native), window, cx);
        } else {
            let args: Vec<Value> = arg.into_iter().collect();
            self.send(json!({"type":"command","id":id,"args":args,"resource":resource}));
        }
    }

    pub(super) fn show_commands_filtered(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_quick(&format!(">{}", command_filter(id)), window, cx);
    }

    pub(super) fn binding_focus(&self, window: &Window, cx: &App) -> u16 {
        if (self.diff_uri().is_some() && self.focus.is_focused(window))
            || self
                .tabs
                .get(self.active)
                .and_then(Tab::editor)
                .is_some_and(|editor| editor.focus_handle(cx).is_focused(window))
            || (self.focused_cell()).is_some_and(|cell| cell.focus_handle(cx).is_focused(window))
        {
            0
        } else if self.search.focused(window, cx)
            || self.find_field(window, cx).is_some()
            || matches!(self.tabs.get(self.active), Some(Tab::Settings(page)) if page.input_focused(window,cx))
            || matches!(self.tabs.get(self.active), Some(Tab::Shortcuts(page)) if page.typing(window, cx))
            || matches!(self.tabs.get(self.active), Some(Tab::Search(page)) if page.search.focused(window, cx))
            || matches!(self.tabs.get(self.active), Some(Tab::Profiles(page)) if page.typing(window, cx))
            || (self.tab_open(Bottom::Problems)
                && self.problem_view.query.focus_handle(cx).is_focused(window))
            || (self.comments.query.focus_handle(cx)).is_focused(window)
            || self.filter_focused(window, cx)
        {
            1
        } else if self
            .focused_terminal(window, cx)
            .is_some_and(|t| t.focus_handle(cx).is_focused(window))
        {
            2
        } else {
            3
        }
    }

    /// The key handlers around an editor ask the workbench first. They must
    /// not when the workbench is what sends the key.
    pub(super) fn send_key(
        &self,
        focus: &gpui::FocusHandle,
        action: &dyn gpui::Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sends_key.set(true);
        focus.dispatch_action(action, window, cx);
        self.sends_key.set(false);
    }

    // Extensions can invoke the built-in "tab" command when expansion fails.
    // Dispatch the input action directly: replaying the key would re-enter the
    // extension binding, and a deferred action could run after the host reply.
    pub(super) fn editor_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let editor = match self.tabs.get(self.active) {
            Some(Tab::Doc(doc)) => &doc.editor,
            Some(Tab::Virtual(doc)) if doc.writable => &doc.editor,
            _ => return false,
        }
        .clone();
        let focus = editor.focus_handle(cx);
        let state = editor.read(cx);
        if !focus.is_focused(window)
            || !focus.is_rendered(window)
            || !state.is_editable()
            || state.is_composing()
        {
            return false;
        }
        // A late inline result should not be accepted by IndentInline.
        self.cancel_inline(false, cx);
        if !self.tab(&editor, window, cx) {
            self.send_key(&focus, &input::IndentInline, window, cx);
        }
        if matches!(self.tabs[self.active], Tab::Virtual(_)) {
            self.virtual_changed(self.active, None, window, cx);
        } else {
            self.changed(self.active, window, cx);
        }
        true
    }

    /// Whether the user gave a key to something else, or took it away from
    /// this command. Commands that only work in a list ask before they run.
    pub(super) fn takes_key(&self, id: &str, key: &Keystroke, window: &Window, cx: &App) -> bool {
        let bindings = &self.contributions.user;
        if !self.contributions.has_rules() {
            return false;
        }
        let context = user::Keys::new(self, self.binding_focus(window, cx), window, cx);
        let written = shifted::written(key, cx);
        let matches = |keys: &[KeybindingKeystroke]| {
            keys.first().is_some_and(|target| {
                key.should_match(target)
                    || written.as_ref().is_some_and(|key| key.should_match(target))
            })
        };
        bindings.matched(&context, matches).is_some()
            || self.contributions.takes_away(&context, id, matches)
    }

    /// Whether the user took a key, which can be a sequence, away from this
    /// command.
    pub(super) fn is_removed(&self, id: &str, keys: &str, window: &Window, cx: &App) -> bool {
        let Contributions { user, removals, .. } = &self.contributions;
        if !self.contributions.has_rules() {
            return false;
        }
        let os = cx.platform_info().os;
        let context = user::Keys::new(self, self.binding_focus(window, cx), window, cx);
        parse_strokes(&user::native_keys(keys, os), os).is_some_and(|strokes| {
            [user, removals].map(|rules| rules.takes_away_all(&context, id, &strokes)) != [false; 2]
        })
    }

    /// The ones of these conditions that shortcuts can use.
    pub(super) fn known_keys<'a>(
        &self,
        keys: &'a [String],
        window: &Window,
        cx: &App,
    ) -> Vec<&'a str> {
        user::Keys::new(self, self.binding_focus(window, cx), window, cx).known(keys)
    }

    /// Whether the key belongs to a chord that has begun.
    pub(super) fn in_chord(&self, window: &Window, cx: &App) -> bool {
        self.contributions.pending.as_ref().is_some_and(|pending| {
            pending.focus == window.focused(cx)
                && pending.started.elapsed() < Duration::from_secs(5)
        })
    }

    /// What the user or an extension bound a key to.
    pub(super) fn bound_by_rules(&self, key: &Keystroke, window: &Window, cx: &App) -> Bound {
        let bindings = &self.contributions.user;
        let written = shifted::written(key, cx);
        let matches = |keys: &[KeybindingKeystroke]| {
            keys.first().is_some_and(|target| {
                key.should_match(target)
                    || written.as_ref().is_some_and(|key| key.should_match(target))
            })
        };
        let context = self.condition_keys(matches, window, cx);
        let found = bindings.matched(&context, matches).or_else(|| {
            let mut shortcuts = self.contributions.shortcuts.iter().rev();
            shortcuts.find(|s| {
                matches(&s.strokes) && s.holds(&context) && !bindings.removed(&context, s)
            })
        });
        match found {
            Some(found) if found.strokes.len() > 1 => Bound::Chord,
            Some(found) => Bound::Command(found.binding.id.clone()),
            None => match self.contributions.blocked(&context, matches) {
                Some(1) => Bound::Removed,
                Some(_) => Bound::Chord,
                None => Bound::Nothing,
            },
        }
    }

    /// What conditions of shortcuts with these keys can ask for.
    fn condition_keys(
        &self,
        matches: impl Fn(&[KeybindingKeystroke]) -> bool,
        window: &Window,
        cx: &App,
    ) -> user::Keys {
        let mut shortcuts = self.contributions.shortcuts.iter();
        if self.contributions.has_rules() || shortcuts.any(|s| matches(&s.strokes)) {
            user::Keys::new(self, self.binding_focus(window, cx), window, cx)
        } else {
            user::Keys::default()
        }
    }

    /// Whether an extension has a shortcut for the key that works now. Lists
    /// beside the cursor get the key only after that. Tab is different, or
    /// Emmet would take it from the suggestions.
    fn extension_goes_first(&self, key: &Keystroke, window: &Window, cx: &App) -> bool {
        let Contributions {
            user,
            pending,
            shortcuts,
            ..
        } = &self.contributions;
        if shortcuts.is_empty() || pending.is_some() || key.key == "tab" {
            return false;
        }
        // A shell has its say before them.
        if (self.focused_terminal(window, cx))
            .is_some_and(|term| term.focus_handle(cx).is_focused(window))
        {
            return false;
        }
        let written = shifted::written(key, cx);
        let matches = |keys: &[KeybindingKeystroke]| {
            key.should_match(&keys[0])
                || written
                    .as_ref()
                    .is_some_and(|key| key.should_match(&keys[0]))
        };
        let mut same = shortcuts.iter().filter(|s| matches(&s.strokes)).peekable();
        if same.peek().is_none() {
            return false;
        }
        let ctx = user::Keys::new(self, self.binding_focus(window, cx), window, cx);
        user.matched(&ctx, matches).is_none()
            && same.any(|s| s.holds(&ctx) && !user.removed(&ctx, s))
    }

    /// How to write the key of a command that only works in a list. The
    /// user can have chosen another one or none.
    pub(super) fn list_key(
        &self,
        id: &str,
        mut keys: impl Iterator<Item = &'static str>,
        window: &Window,
        cx: &App,
    ) -> Option<String> {
        let context = user::Keys::new(self, self.binding_focus(window, cx), window, cx);
        if let Some(label) = self.contributions.user.label(&context, id) {
            return Some(label.to_owned());
        }
        let os = cx.platform_info().os;
        let key = keys.find_map(|keys| {
            let key = Keystroke::parse_with_os(keys, os).ok()?;
            (!self.takes_key(id, &key, window, cx)).then_some(key)
        })?;
        Some(key_label(&[KeybindingKeystroke::from_keystroke(key)], os))
    }

    /// Shortcuts that run one of these commands with arguments. A later one
    /// counts more.
    pub(super) fn keys_with_args(&self, ids: &[&str]) -> Vec<(String, Value, String)> {
        let own = self.contributions.user.shortcuts();
        let all = self.contributions.shortcuts.iter().chain(own);
        all.filter(|shortcut| ids.contains(&shortcut.binding.id.as_str()))
            .map(|shortcut| {
                let Binding { id, args, .. } = &shortcut.binding;
                let args = args.clone().unwrap_or_default();
                (id.clone(), args, shortcut.label.clone())
            })
            .collect()
    }

    pub(super) fn extension_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let quick = self.picker.is_some();
        let word = user::word_key(key, cx.platform_info().os).filter(|_| !quick);
        if (word.is_none()
            && self.contributions.shortcuts.is_empty()
            && !self.contributions.has_rules())
            || self.explorer.edit.is_some()
            || self.local_history.edit.is_some()
        {
            self.contributions.pending = None;
            return false;
        }
        let focus = window.focused(cx);
        let kind = self.binding_focus(window, cx);
        if kind == 0
            && key.key == "tab"
            && !key.modifiers.modified()
            && self.tabs[self.active]
                .editor()
                .is_some_and(|editor| editor.read(cx).is_composing())
        {
            self.contributions.pending = None;
            return false;
        }
        let mut pressed = self
            .contributions
            .pending
            .take()
            .filter(|p| p.focus == focus && p.started.elapsed() < Duration::from_secs(5))
            .map(|p| p.strokes)
            .unwrap_or_default();
        if !pressed.is_empty() && key.key == "escape" {
            return true;
        }
        pressed.push((key.clone(), shifted::written(key, cx)));
        let matches = |keys: &[KeybindingKeystroke]| {
            keys.len() >= pressed.len()
                && pressed.iter().zip(keys).all(|((key, written), target)| {
                    key.should_match(target)
                        || written.as_ref().is_some_and(|key| key.should_match(target))
                })
        };
        let ctx = self.condition_keys(matches, window, cx);
        let bindings = &self.contributions.user;
        let custom = bindings.matched(&ctx, matches);
        if let Some(shortcut) = custom.or_else(|| {
            let mut shortcuts = self.contributions.shortcuts.iter().rev();
            shortcuts.find(|s| matches(&s.strokes) && s.holds(&ctx) && !bindings.removed(&ctx, s))
        }) {
            if pressed.len() < shortcut.strokes.len() {
                self.contributions.pending = Some(Pending {
                    strokes: pressed,
                    focus,
                    started: Instant::now(),
                });
            } else {
                let id = shortcut.binding.id.clone();
                let arg = shortcut.binding.args.clone();
                let custom = custom.is_some();
                return self.run_rule(&id, arg, custom, kind, window, cx);
            }
            return true;
        }
        // Removed native chords must still reserve their shared prefix, or
        // GPUI's global keymap could dispatch the removed command.
        if let Some(len) = self.contributions.blocked(&ctx, matches) {
            if pressed.len() < len {
                self.contributions.pending = Some(Pending {
                    strokes: pressed,
                    focus,
                    started: Instant::now(),
                });
            }
            return true;
        }
        if pressed.len() > 1 {
            // A contributed chord may share its prefix with a native chord.
            let os = cx.platform_info().os;
            let in_book = (self.notebook_state(window, cx)).is_some_and(|s| s.list || s.text);
            let same = |keys: &str| {
                parse_strokes(&user::native_keys(keys, os), os)
                    .is_some_and(|keys| pressed.len() == keys.len() && matches(&keys))
            };
            if in_book && let Some((_, keys)) = notebook::listed(os).find(|(_, keys)| same(keys)) {
                window.dispatch_action(Box::new(notebook::Pressed(keys)), cx);
                return true;
            }
            if self.page_chord(same, window, cx) {
                return true;
            }
            for &(id, _, keys) in COMMANDS {
                if keys.contains(' ')
                    && let Some(strokes) = parse_strokes(&user::native_keys(keys, os), os)
                    && pressed.len() == strokes.len()
                    && matches(&strokes)
                {
                    self.command(&Cmd(id), window, cx);
                    return true;
                }
            }
            self.message("info", "No command is bound to this key combination.", cx);
            return true;
        }
        // Ctrl+Right moves by word on Windows and Linux, but can also finish a
        // native chord such as Ctrl+K Ctrl+Right that GPUI is still tracking.
        if kind == 0
            && !window.has_pending_keystrokes()
            && let Some(id) = word
        {
            return self.move_cursor(id, &Value::Null, false, window, cx);
        }
        false
    }

    /// Run the command of a shortcut. `custom` is for one of the user.
    pub(super) fn run_rule(
        &mut self,
        id: &str,
        arg: Option<Value>,
        custom: bool,
        kind: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if id == run_commands::RUN {
            self.run_commands(arg.as_ref().unwrap_or(&Value::Null), window, cx);
            return true;
        }
        let finds = finder::handles(id) && self.find_field(window, cx).is_some();
        if (kind == 0 || finds)
            && self.editor_command(id, arg.as_ref().unwrap_or(&Value::Null), false, window, cx)
        {
            return true;
        }
        if cursor_motion::handles(id) && kind == 0 {
            return self.move_cursor(id, arg.as_ref().unwrap_or(&Value::Null), false, window, cx);
        } else if custom && let Some(action) = user::input_action(id) {
            window.dispatch_action(action, cx);
        } else if cursor_motion::handles(id) {
            // Editor-only shortcuts must not move a background file
            // while a terminal, picker or search field has focus.
            return false;
        } else if id == "editor.action.selectToBracket" {
            let exclude_brackets = arg.as_ref().is_some_and(|v| v["selectBrackets"] == false);
            self.line_command(
                id,
                line_commands::Options {
                    exclude_brackets,
                    ..Default::default()
                },
                window,
                cx,
            );
        } else if native_commands::takes_fields(id)
            && let Some(fields) = arg.as_ref().filter(|arg| arg.is_object())
        {
            self.native_command(id, fields, window, cx);
        } else if custom
            && let Some(arg) = &arg
            && self.run_terminal_command(id, arg, window, cx)
        {
        } else if custom
            && let Some(arg) = &arg
            && gallery::releases::handles(id)
        {
            self.gallery_request(id, arg, window, cx);
        } else if custom && let Some(&(native, _, _)) = COMMANDS.iter().find(|e| e.0 == id) {
            self.command(&Cmd(native), window, cx);
        } else if !id.is_empty() {
            self.invoke_binding(id, arg, None, window, cx);
        }
        true
    }
}

// Native commands are searched by title. Contributed commands also expose
// their full identifier as the searchable detail in the palette.
fn command_filter(id: &str) -> &str {
    let local = user::alias(id).unwrap_or(id);
    COMMANDS
        .iter()
        .find(|(key, _, _)| *key == local)
        .map_or(id, |(_, title, _)| *title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn related_results_filter_native_and_contributed_commands_without_executing() {
        let host::Event::RevealRelated {
            setting: false,
            key,
        } = serde_json::from_value(json!({
            "type":"revealRelated","setting":false,"key":"workbench.action.openSettings"
        }))
        .unwrap()
        else {
            panic!()
        };
        assert_eq!(
            command_filter(&key),
            COMMANDS
                .iter()
                .find(|entry| entry.0 == "settings")
                .unwrap()
                .1
        );
        assert_eq!(command_filter("extension.run"), "extension.run");
        assert_eq!(command_filter(""), "");
    }

    #[test]
    fn clicked_tab_menu_uses_its_own_visibility_mask_and_keeps_disabled_items() {
        let data = json!({"type":"tabMenu", "id":5,"items":[
            {"title":"Tools","visible":1,"group":"navigation","children":[
                {"id":"tab.hidden","title":"Hidden","visible":0,"enabled":1,"group":""},
                {"id":"tab.disabled","title":"Disabled","visible":1,"enabled":0,"group":""},
                {"id":"tab.inspect","title":"Inspect","visible":1,"enabled":1,"group":""}
            ]}
        ]});
        let host::Event::TabMenu { id: 5, items } = serde_json::from_value(data).unwrap() else {
            panic!()
        };
        let actions = std::cell::RefCell::new(Vec::new());
        let menu = Contributions::build_menu(&items, 1, &|entry, id| {
            actions.borrow_mut().push((id.to_owned(), entry.enabled));
            (
                entry.title.clone(),
                Box::new(tabs::TabAction::Extension(
                    "text:1".into(),
                    id.into(),
                    false,
                )),
            )
        });
        assert!(!menu.is_empty());
        assert_eq!(
            actions.into_inner(),
            [
                ("tab.disabled".to_owned(), 0),
                ("tab.inspect".to_owned(), 1)
            ]
        );
        assert!(Contributions::build_menu(&items, 2, &|_, _| unreachable!()).is_empty());
    }

    #[test]
    fn matches_platform_chords_and_punctuation() {
        let keys = parse_strokes("cmd-k cmd-7", OperatingSystem::Mac).unwrap();
        assert_eq!(keys.len(), 2);
        assert!(Keystroke::parse("cmd-k").unwrap().should_match(&keys[0]));
        assert!(!Keystroke::parse("ctrl-k").unwrap().should_match(&keys[0]));
        assert!(Keystroke::parse("cmd-7").unwrap().should_match(&keys[1]));
        let minus = parse_strokes("ctrl--", OperatingSystem::Linux).unwrap();
        assert!(Keystroke::parse("ctrl--").unwrap().should_match(&minus[0]));
        assert!(parse_strokes("", OperatingSystem::Mac).is_none());
    }
}
