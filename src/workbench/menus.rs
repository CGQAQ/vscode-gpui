//! Native commands and shortcuts contributed by Code - OSS extensions.
mod notebook_toolbar;
mod scm;
mod title;
mod tree;
mod user;
use super::*;
use gpui::{App, FocusHandle, KeybindingKeystroke, Keystroke, OperatingSystem, Subscription};
use gpui_kit::component::{input, native_menu::NativeMenu};
use host::{Binding, MenuEntry, Menus};
pub(super) use notebook_toolbar::NotebookButton;
pub(super) use scm::{ScmCommand, ScmTarget};
use std::time::Instant;
pub(super) use title::TitleArt;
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

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) enum ExplorerAction {
    Open(PathBuf),
    OpenToSide(PathBuf),
    Timeline(PathBuf),
    Create(PathBuf, bool),
    Rename(PathBuf, bool),
    Trash(PathBuf),
    Toggle(PathBuf),
    RemoveFolder(PathBuf),
    MoveFolder(PathBuf, bool),
    Copy(PathBuf),
}

type Pointer = gpui::Point<gpui::Pixels>;

struct TabRequest {
    id: u64,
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

struct Pending {
    // Each key as reported, and as a shortcut file spells it if that differs.
    strokes: Vec<(Keystroke, Option<Keystroke>)>,
    focus: Option<FocusHandle>,
    started: Instant,
}

pub(super) struct Contributions {
    state: Option<Menus>,
    user: user::Bindings,
    palette_keys: user::Keys,
    palette_focus: u16,
    shortcuts: Vec<Shortcut>,
    pending: Option<Pending>,
    explorer: Option<ExplorerRequest>,
    tab: Option<TabRequest>,
    sequence: u64,
    _interceptor: Subscription,
}

impl Contributions {
    pub(super) fn new(window: &Window, cx: &mut Context<Workbench>) -> Self {
        // A per-window interceptor lets us unload bindings on a host restart
        // without leaving app-wide shortcuts in other windows' keymaps.
        let owner = cx.weak_entity();
        let handle = window.window_handle();
        let subscription = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != handle {
                return;
            }
            let _ = owner.update(cx, |wb, cx| {
                // A recorder must consume the chord before text input, user
                // rules, extension commands or the global keymap can see it.
                let written = shifted::written(&event.keystroke, cx);
                let recorded = written.as_ref().unwrap_or(&event.keystroke);
                if wb.shortcuts_key(recorded, window, cx)
                    || wb.preferences_key(&event.keystroke, window, cx)
                {
                    wb.contributions.pending = None;
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                // Bound cursor actions can consume the event before key capture.
                if let Some(editor) = wb.tabs.get(wb.active).and_then(Tab::editor)
                    && editor.focus_handle(cx).is_focused(window)
                {
                    wb.selection_input.key(editor.entity_id(), cx);
                }
                // Text input (including IME input) breaks an Escape sequence
                // even though it bypasses command and extension keybindings.
                if event.keystroke.key != "escape" {
                    wb.zen.escape = None;
                }
                if event.input_preference == gpui::InputPreference::CharacterInput {
                    // A chord may deliberately end in a printable key. Only
                    // resume a live chord from the same focused control.
                    if wb.contributions.pending.as_ref().is_some_and(|p| {
                        p.focus == window.focused(cx)
                            && p.started.elapsed() < Duration::from_secs(5)
                    }) && wb.extension_key(&event.keystroke, window, cx)
                    {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                    return;
                }
                if wb.replacement_key(&event.keystroke,window,cx)
                    || wb.comment_key(&event.keystroke, window, cx)
                    || wb.console_key(&event.keystroke, window, cx)
                    // Tab accepts a visible suggestion or advances a snippet
                    // before an extension binding (e.g. Emmet) can claim it.
                    || wb.inline_key(&event.keystroke, window, cx)
                    || wb.completion_key(&event.keystroke, window, cx)
                    || wb.signature_key(&event.keystroke, window, cx)
                    || wb.snippet_key(&event.keystroke, window, cx)
                    || wb.extension_key(&event.keystroke, window, cx)
                    || wb.problem_key(&event.keystroke, window, cx)
                    // Input's own arrow keys run before view key listeners.
                    || wb.search_editor_key(&event.keystroke, window, cx)
                    || wb.console_cycle_key(&event.keystroke, window, cx)
                    || wb.terminal_key(&event.keystroke, window, cx)
                {
                    wb.zen.escape = None;
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });
        });
        Self {
            state: None,
            user: user::Bindings::watch(window, cx),
            palette_keys: user::Keys::default(),
            palette_focus: 0,
            shortcuts: vec![],
            pending: None,
            explorer: None,
            tab: None,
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
        if menus.is_none() {
            self.explorer = None;
            self.tab = None;
        }
        if let Some(state) = &mut menus {
            self.shortcuts.extend(
                state
                    .bindings
                    .drain(..)
                    .filter_map(|binding| Shortcut::parse(binding, cx.platform_info().os)),
            );
        }
        self.state = menus;
    }

    fn shortcut(&self, id: &str, mask: u32) -> Option<&str> {
        self.shortcuts
            .iter()
            .rev()
            .find(|s| s.binding.id == id && s.binding.enabled & mask != 0)
            .map(|s| s.label.as_str())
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
        let mut menu = NativeMenu::new();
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
        match self.tabs.get(self.active)? {
            Tab::Web(pane) => Some(&pane.id),
            _ => None,
        }
    }

    pub(super) fn menu_uri(&self) -> Option<&str> {
        match self.tabs.get(self.active)? {
            Tab::Virtual(doc) => Some(&doc.uri),
            _ => self.diff_uri(),
        }
    }

    // Each bit represents one combination of focus, dirty state and selection.
    // Keep the bit order in sync with host/src/menus.mjs.
    fn menu_mask(&self, focus: u16, cx: &App) -> u32 {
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
        if self
            .tabs
            .get(self.active)
            .and_then(Tab::editor)
            .is_some_and(|editor| editor.read(cx).selections().len() > 1)
        {
            index |= 16;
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
        if bindings.matched(ctx, same).is_some() || bindings.blocked(ctx, same).is_some() {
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
                                    && s.binding.enabled & mask != 0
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

    pub(super) fn editor_menu_at(
        &self,
        title: bool,
        width: f32,
        focus: u16,
        cx: &App,
    ) -> NativeMenu {
        let mask = self.menu_mask(focus, cx);
        let mut menu = if title {
            self.title_overflow(width, mask)
        } else if let Some(state) = &self.contributions.state {
            self.contributions
                .append(&state.editor, mask, self.active_path(), false)
        } else {
            NativeMenu::new()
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
        if title {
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
                    .menu("Kill Terminal", Box::new(Cmd(terminals::editor::KILL)));
            } else if self.diff_uri().is_some() {
                menu = menu
                    .menu("Go to Previous Change", Box::new(Cmd("navigate.prev")))
                    .menu("Go to Next Change", Box::new(Cmd("navigate.next")));
            } else {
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
            menu.menu("Close Editor", Box::new(Cmd("close")))
                .menu(
                    "Close Saved Editors in Group",
                    Box::new(Cmd(closing::SAVED)),
                )
                .menu("Close All Editors in Group", Box::new(Cmd(closing::GROUP)))
        } else if let Some(doc) = self.tabs.get(self.active).and_then(Tab::doc) {
            let capabilities = doc
                .editor
                .read(cx)
                .context_menu_capabilities()
                .code_editor(false);
            if self.host.is_some() {
                if self.link_at_cursor(cx) {
                    menu = menu.menu("Open Link", Box::new(Cmd("editor.action.openLink")));
                }
                // Only show commands installed in this build of the workbench.
                for id in [
                    "definition",
                    "references",
                    "gotoSymbol",
                    "editor.showCallHierarchy",
                    "editor.showTypeHierarchy",
                    "editor.action.linkedEditing",
                    "renameSymbol",
                    "codeAction",
                    "format",
                    "formatSelection",
                ] {
                    if let Some((_, title, _)) = COMMANDS.iter().find(|entry| entry.0 == id) {
                        menu = menu.menu(*title, Box::new(Cmd(id)));
                    }
                }
                menu = menu.separator();
            }
            let menu = input::default_context_menu(menu, capabilities);
            menu.menu("Paste As...", Box::new(Cmd("pasteAs")))
        } else if let Some(Tab::Virtual(doc)) = self.tabs.get(self.active) {
            let capabilities = doc
                .editor
                .read(cx)
                .context_menu_capabilities()
                .code_editor(false);
            input::default_context_menu(menu, capabilities)
        } else {
            menu
        }
    }

    pub(super) fn has_tab_contributions(&self) -> bool {
        self.contributions.state.as_ref().is_some_and(|s| s.tab)
    }

    pub(super) fn open_tab_menu(
        &mut self,
        ix: usize,
        position: Pointer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.contributions.explorer = None;
        self.contributions.tab = None;
        let Some(context) = self.tab_context(ix, cx) else {
            return;
        };
        if !self.has_tab_contributions() {
            self.tab_menu(ix, NativeMenu::new())
                .show(position, window, cx);
            return;
        }
        self.contributions.sequence += 1;
        let id = self.contributions.sequence;
        let fallback = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = this.update_in(cx, |wb, window, cx| wb.tab_reply(id, &[], window, cx));
        });
        self.send(json!({"type":"tabMenu","id":id,"tab":context}));
        self.contributions.tab = Some(TabRequest {
            id,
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
                Box::new(tabs::TabAction::Extension(tab_id.into(), command.into())),
            )
        });
        #[cfg(feature = "smoke")]
        if std::env::var_os("CODE_GPUI_TAB_CONTEXT_PROBE").is_some() {
            assert!(!menu.is_empty());
            smoke::select_tab_command(items, tab_id, window, cx);
            return;
        }
        self.tab_menu(ix, menu).show(request.position, window, cx);
    }

    pub(super) fn explorer_menu(
        &mut self,
        path: PathBuf,
        folder: bool,
        position: Pointer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.explorer.selection.contains(&path) {
            self.explorer.selection.single(Some(path.clone()));
        } else {
            self.explorer.selection.cursor = Some(path.clone());
        }
        window.focus(&self.explorer.focus, cx);
        cx.notify();
        self.contributions.tab = None;
        self.contributions.sequence += 1;
        let id = self.contributions.sequence;
        let contributed = self
            .contributions
            .state
            .as_ref()
            .is_some_and(|s| s.explorer);
        // If the Node process is busy, still offer local actions promptly.
        let fallback = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = this.update_in(cx, |wb, window, cx| wb.explorer_reply(id, &[], window, cx));
        });
        if contributed {
            let language = (!folder).then(|| document::language(&path));
            self.send(
                json!({"type":"explorerMenu","id":id,"path":path,"folder":folder,
                "languageId":language,"root":self.workspace.project.is_root(&path)}),
            );
        }
        self.contributions.explorer = Some(ExplorerRequest {
            id,
            path,
            folder,
            position,
            _fallback: fallback,
        });
        if !contributed {
            self.explorer_reply(id, &[], window, cx);
        }
    }

    pub(super) fn explorer_reply(
        &mut self,
        id: u64,
        items: &[MenuEntry],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .contributions
            .explorer
            .as_ref()
            .is_some_and(|request| request.id == id)
        {
            return;
        }
        let request = self.contributions.explorer.take().unwrap();
        let path = request.path;
        let relative = self.workspace.project.relative(&path);
        let mut menu = self
            .contributions
            .append(items, self.menu_mask(3, cx), Some(&path), true);
        if !menu.is_empty() {
            menu = menu.separator();
        }
        if request.folder {
            menu = menu
                .menu(
                    "New File…",
                    Box::new(ExplorerAction::Create(path.clone(), false)),
                )
                .menu(
                    "New Folder…",
                    Box::new(ExplorerAction::Create(path.clone(), true)),
                )
                .separator();
            menu = menu.menu(
                "Expand / Collapse",
                Box::new(ExplorerAction::Toggle(path.clone())),
            );
        } else {
            menu = menu
                .menu("Open", Box::new(ExplorerAction::Open(path.clone())))
                .menu(
                    "Open to the Side",
                    Box::new(ExplorerAction::OpenToSide(path.clone())),
                )
                .menu(
                    "Open Timeline",
                    Box::new(ExplorerAction::Timeline(path.clone())),
                );
        }
        menu = menu.separator();
        if !self.workspace.project.is_root(&path) {
            menu = menu
                .menu("Cut", Box::new(Cmd("explorer.cut")))
                .menu("Copy", Box::new(Cmd("explorer.copy")));
        }
        if self.explorer.clipboard.is_some() {
            menu = menu.menu("Paste…", Box::new(Cmd("explorer.paste")));
        }
        menu = menu.menu("Copy Path", Box::new(ExplorerAction::Copy(path.clone())));
        if !relative.as_os_str().is_empty() {
            menu = menu.menu(
                "Copy Relative Path",
                Box::new(ExplorerAction::Copy(relative.to_owned())),
            );
        }
        let folders = &self.workspace.project.folders;
        if folders.len() > 1
            && let Some(index) = folders.iter().position(|f| f.path == path)
        {
            menu = menu.separator();
            if index > 0 {
                menu = menu.menu(
                    "Move Folder Up…",
                    Box::new(ExplorerAction::MoveFolder(path.clone(), true)),
                );
            }
            if index + 1 < folders.len() {
                menu = menu.menu(
                    "Move Folder Down…",
                    Box::new(ExplorerAction::MoveFolder(path.clone(), false)),
                );
            }
            menu = menu.menu(
                "Remove Folder from Workspace…",
                Box::new(ExplorerAction::RemoveFolder(path.clone())),
            );
        }
        if !self.workspace.project.is_root(&path) && !self.explorer.selection.multiple() {
            menu = menu
                .separator()
                .menu(
                    "Rename…",
                    Box::new(ExplorerAction::Rename(path.clone(), request.folder)),
                )
                .menu(
                    explorer::MOVE_TO_TRASH,
                    Box::new(ExplorerAction::Trash(path)),
                );
        }
        menu.separator()
            .menu("Refresh Explorer", Box::new(Cmd("refresh")))
            .show(request.position, window, cx);
    }

    pub(super) fn explorer_action(
        &mut self,
        action: &ExplorerAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            ExplorerAction::Create(parent, folder) => {
                self.edit_entry(parent.clone(), *folder, false, window, cx)
            }
            ExplorerAction::Rename(path, folder) => {
                self.edit_entry(path.clone(), *folder, true, window, cx)
            }
            ExplorerAction::Trash(path) => self.ask_trash(path.clone(), window, cx),
            ExplorerAction::Open(path) => {
                self.open_file(path, None, window, cx);
            }
            ExplorerAction::Timeline(path) => {
                self.timeline_command("files.openTimeline", Some(path.clone()), window, cx)
            }
            ExplorerAction::OpenToSide(path) => self.open_to_side(path, window, cx),
            ExplorerAction::RemoveFolder(path) => {
                self.change_folders(Some(path), vec![], window, cx)
            }
            ExplorerAction::MoveFolder(path, up) => self.move_folder(path, *up, window, cx),
            ExplorerAction::Toggle(path) => {
                if !self.workspace.project.multi() && path == &self.workspace.root {
                    self.expanded = !self.expanded;
                } else {
                    self.workspace.toggle(path);
                }
                cx.notify();
            }
            ExplorerAction::Copy(path) => cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                path.to_string_lossy().into_owned(),
            )),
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

    fn invoke_binding(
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

    pub(super) fn show_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_commands_filtered("", window, cx);
    }

    pub(super) fn show_commands_filtered(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.parts.previous = window.focused(cx).map(|focus| focus.downgrade());
        self.contributions.palette_focus = self.binding_focus(window, cx);
        self.contributions.palette_keys =
            user::Keys::new(self, self.contributions.palette_focus, window, cx);
        self.pick_with_query(Picker::Commands, command_filter(id), window, cx);
    }

    pub(super) fn binding_focus(&self, window: &Window, cx: &App) -> u16 {
        if (self.diff_uri().is_some() && self.focus.is_focused(window))
            || self
                .tabs
                .get(self.active)
                .and_then(Tab::editor)
                .is_some_and(|editor| editor.focus_handle(cx).is_focused(window))
        {
            0
        } else if self.search.focused(window, cx)
            || matches!(self.tabs.get(self.active), Some(Tab::Settings(page)) if page.input_focused(window,cx))
            || matches!(self.tabs.get(self.active), Some(Tab::Shortcuts(page)) if page.query.focus_handle(cx).is_focused(window))
            || matches!(self.tabs.get(self.active), Some(Tab::Search(page)) if page.search.focused(window, cx))
            || (self.bottom_visible
                && self.bottom == Bottom::Problems
                && self.problem_view.query.focus_handle(cx).is_focused(window))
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

    fn extension_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let word = user::word_key(key, cx.platform_info().os);
        if (word.is_none()
            && self.contributions.shortcuts.is_empty()
            && self.contributions.user.is_empty())
            || self.picker.is_some()
            || self.explorer.edit.is_some()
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
        let mask = self.menu_mask(kind, cx);
        let bindings = &self.contributions.user;
        let ctx = if bindings.is_empty() {
            user::Keys::default()
        } else {
            user::Keys::new(self, kind, window, cx)
        };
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
        let custom = bindings.matched(&ctx, matches);
        if let Some(shortcut) = custom.or_else(|| {
            self.contributions.shortcuts.iter().rev().find(|s| {
                s.binding.enabled & mask != 0 && matches(&s.strokes) && !bindings.removed(&ctx, s)
            })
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
                if kind == 0
                    && self.editor_command(
                        &id,
                        arg.as_ref().unwrap_or(&Value::Null),
                        false,
                        window,
                        cx,
                    )
                {
                    return true;
                }
                if cursor_motion::handles(&id) && kind == 0 {
                    return self.move_cursor(
                        &id,
                        arg.as_ref().unwrap_or(&Value::Null),
                        false,
                        window,
                        cx,
                    );
                } else if custom && let Some(action) = user::input_action(&id) {
                    window.dispatch_action(action, cx);
                } else if cursor_motion::handles(&id) {
                    // Editor-only shortcuts must not move a background file
                    // while a terminal, picker or search field has focus.
                    return false;
                } else if id == "editor.action.selectToBracket" {
                    let exclude_brackets =
                        arg.as_ref().is_some_and(|v| v["selectBrackets"] == false);
                    self.line_command(
                        &id,
                        line_commands::Options {
                            exclude_brackets,
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                } else if custom && let Some(&(native, _, _)) = COMMANDS.iter().find(|e| e.0 == id)
                {
                    self.command(&Cmd(native), window, cx);
                } else if !id.is_empty() {
                    self.invoke_binding(&id, arg, None, window, cx);
                }
            }
            return true;
        }
        // Removed native chords must still reserve their shared prefix, or
        // GPUI's global keymap could dispatch the removed command.
        if let Some(len) = bindings.blocked(&ctx, matches) {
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
                Box::new(tabs::TabAction::Extension("text:1".into(), id.into())),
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
