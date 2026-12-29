pub(crate) mod accessible_view;
mod accounts;
mod action_list;
mod activity;
pub(crate) mod ages;
pub(crate) mod app_links;
mod arrangement;
mod auto_indent;
mod auxiliary;
mod bound;
mod brackets;
mod bridge;
mod browsers;
mod bundled;
mod cards;
mod centered;
mod chosen_editors;
mod chosen_tabs;
pub(crate) mod clipboard;
mod closing;
pub(crate) mod code_actions;
mod color_themes;
mod colors;
mod comparing;
pub(crate) mod completions;
#[cfg(test)]
pub(crate) mod conform;
mod control_letters;
mod coverage;
mod crumbs;
mod cursor_motion;
mod custom;
mod custom_navigation;
pub(crate) mod debug;
#[cfg(feature = "smoke")]
mod debug_smoke;
pub(crate) mod launcher;
mod zen;
pub(crate) use debug::EditorAssets;
mod blame;
mod comment_threads;
pub(crate) mod decorations;
mod details;
pub(crate) mod detection;
pub(crate) mod developer;
pub(crate) mod development;
mod diagnostics;
mod diff;
mod distant;
mod document_links;
mod edit_sequence;
pub(crate) mod editor_commands;
mod editor_layout;
mod editor_limit;
mod editor_switch;
mod editor_types;
mod editor_walk;
mod empty_hint;
pub(crate) mod empty_view;
mod encoding;
mod eol;
pub(crate) mod explorer;
mod file_commands;
mod file_decorations;
mod file_dialogs;
mod file_icons;
mod file_settings;
mod files;
pub(crate) mod finder;
mod folding;
mod fonts;
mod formatters;
mod formulas;
pub(crate) mod frame;
mod front;
mod gallery;
mod goto;
mod group_merge;
mod group_navigation;
mod group_sizing;
mod groups;
mod guides;
pub(crate) mod halves;
mod held;
mod help;
mod hierarchy;
mod highlights;
mod hovers;
pub(crate) mod icons;
mod indentation;
mod inline;
mod insets;
mod installs;
mod kept_undo;
#[cfg(keyring)]
pub(crate) mod keyring;
mod keys;
mod language;
mod languages;
mod large_files;
mod layers;
mod lenses;
pub(crate) mod line_commands;
mod line_ends;
pub mod line_hints;
mod linked;
pub mod linked_editing;
mod list_commands;
mod list_extras;
mod local_history;
mod locations;
mod lookalikes;
pub(crate) mod main_menu;
mod managed;
mod media;
pub(crate) mod menu_key;
mod menus;
mod metered;
mod minimap;
pub(crate) mod modal;
mod more_editors;
mod multi_cursor;
mod native_commands;
mod navigation;
mod new_file;
mod new_path;
mod new_tab;
mod notebook;
mod notices;
mod offers;
mod open_editors;
mod outline;
mod output;
mod page_keys;
mod page_reload;
mod page_searches;
mod panel_position;
mod part_keys;
pub(crate) mod parts;
mod paste;
mod paste_choices;
mod peek;
mod picker;
mod placement;
pub(crate) mod playground;
pub(crate) mod ports;
mod problems;
pub(crate) mod profiles;
mod projects;
pub(crate) mod proxy_sign_in;
mod quick_access;
pub mod quick_diff;
mod quick_input;
pub(crate) mod reading;
mod readonly;
pub(crate) mod startup_file;
pub(crate) use browsers::{keys as browser_keys, open_key as browser_open_key};
pub use completions::keys::trigger_keys;
pub(crate) use crumbs::PICK as PICK_CRUMBS;
pub(crate) use details::find::keys as details_find_keys;
pub(crate) use diff::commands::key_context as diff_key_context;
pub(crate) use diff::many::commands::key_context as multi_diff_key_context;
pub(crate) use distant::menu::SHOW as SHOW_REMOTE_MENU;
pub(crate) use editor_walk::LAST as LAST_IN_GROUP;
pub(crate) use file_dialogs::local::keys as local_file_keys;
pub(crate) use gallery::trust::{approve as trust_publishers, review as review_publishers};
pub use notebook::bind as bind_notebook_keys;
pub use notebook::is_repl_command;
pub use page_keys::bind as bind_page_keys;
pub use readonly::Reason as ReadonlyReason;
pub use saving::tidy::Step as TidyStep;
pub(crate) use source_control::api::Call as GitCall;
pub(crate) use source_control::key_context as git_key_context;
pub(crate) use source_control::merge::key_context as merge_key_context;
pub use text_keys::bind as bind_text_keys;
pub(crate) use text_keys::of_editor as editor_text_keys;
pub(crate) use texts::in_every_text;
pub(crate) use view::suggestions::edges as suggestion_edges;
pub(crate) mod locale;
mod recent;
mod reduced_motion;
pub(crate) mod refactor;
mod reload;
pub(crate) mod reopen;
mod reopen_with;
mod repl;
mod replacement;
mod restricted;
mod review;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
mod routing;
mod ruler;
mod run_commands;
mod saving;
mod scm_gutter;
mod scroll_lock;
mod scrolling;
mod search;
mod search_editor;
mod secondary;
pub(crate) mod selecting;
mod selection_input;
mod services;
mod session;
mod settings;
/// Where everything of the user is.
pub(crate) fn data_folder() -> anyhow::Result<PathBuf> {
    settings::profile()
}
mod shell_command;
pub(crate) mod shifted;
mod signals;
mod signatures;
pub(crate) mod sites;
mod smart_select;
#[cfg(feature = "smoke")]
pub(crate) mod smoke;
mod snippet_files;
mod source_control;
mod startup;
mod sticky;
mod symbols;
mod syntax;
mod syntax_tokens;
mod system_drag;
mod system_look;
mod tab_copies;
mod tab_focus;
mod tab_moves;
mod tab_names;
mod tabs;
mod tasks;
mod terminals;
mod test_filter;
mod test_marks;
mod test_notes;
mod test_results;
mod test_tree;
mod test_view;
pub(crate) mod tests_here;
mod text_history;
mod text_keys;
mod text_watch;
mod texts;
mod timeline;
mod toolbars;
mod tracked;
mod tree_find;
mod tree_keys;
mod tree_pins;
mod trust;
mod type_ahead;
mod typing;
mod typography;
mod undo_all;
mod unopened;
mod updates;
mod view;
mod view_locations;
mod view_parts;
mod view_states;
mod virtual_editor;
mod wait;
pub(crate) mod walkthroughs;
mod warnings;
pub(crate) mod webviews;
mod window_focus;
pub(crate) mod windows;
mod word_locales;
mod word_wrap;
mod words;

use crate::{
    Launch,
    document::{self, Document, Pos, name},
    external,
    host::{self, Host},
    policies, proxies,
    terminal::Terminal,
    theme::{self, Marks as _},
    webview::Panel,
    workspace::{self, Workspace},
};
use bound::{Here as _, UpdateHere as _};
use gpui::{
    Context, Entity, FocusHandle, Focusable, KeyDownEvent, PromptLevel, ScrollStrategy,
    SharedString, Task, UniformListScrollHandle, Window, prelude::*,
};
use gpui_kit::component::input::{EditorState, InputEvent, InputState, TabSize};
use locale::{Ask as _, NativeMenu, Tooltip, phrase, say, translated};
use picker::{Choice, Picker};
use quick_access::fuzzy;
use reload::REVERT_CLOSE;
use search::commands as find_view;
pub(crate) use search::commands::keys as search_keys;
use secondary::maximized;
use serde_json::{Value, json};
pub(crate) use source_control::changes::in_message;
use source_control::{changes, graph, repositories};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub struct Cmd(pub &'static str);

// An empty editor group can own keyboard focus while other groups have tabs.
const NO_EDITOR: usize = usize::MAX;

const PROFILE_IMPORT: &str = "workbench.profiles.actions.importProfile";
const PROFILE_EXPORT: &str = "workbench.profiles.actions.exportProfile";
const FORWARD_PORT: &str = "remote.tunnel.forwardCommandPalette";
const LIST_PORTS: &str = "~remote.forwardedPorts.focus";
const COPY_PORT: &str = "remote.tunnel.copyAddressCommandPalette";
const VERIFY_PORT: &str = "codeGPUI.ports.verifyBrowserConnection";
const STOP_PORT: &str = "remote.tunnel.closeCommandPalette";
const OPEN_PORT: &str = "remote.tunnel.openCommandPalette";

pub const COMMANDS: &[(&str, &str, &str)] = &[
    ("commands", "View: Show All Commands", "cmd-shift-p"),
    ("quick", "Go to File…", "cmd-p"),
    ("workbench.action.quickOpenWithModes", "Quick Open", ""),
    (
        "workbench.action.quickTextSearch",
        "Search: Quick Search",
        "",
    ),
    (
        notices::SHOW,
        "Notifications: Show Notifications",
        "cmd-k cmd-shift-n",
    ),
    (notices::HIDE, "Notifications: Hide Notifications", ""),
    (notices::TOGGLE, "Toggle Notifications", ""),
    (
        notices::CLEAR_ALL,
        "Notifications: Clear All Notifications",
        "",
    ),
    (
        notices::ACCEPT,
        "Notifications: Accept Notification Primary Action",
        "",
    ),
    (
        notices::DISTURB,
        "Notifications: Toggle Do Not Disturb Mode",
        "",
    ),
    (
        notices::DISTURB_BY,
        "Notifications: Toggle Do Not Disturb Mode By Source...",
        "",
    ),
    (notices::HIDE_TOASTS, "Hide Notification Toasts", ""),
    (
        notices::FOCUS_TOASTS,
        "Notifications: Focus Notification Toast",
        "",
    ),
    (notices::NEXT, "Focus Next Notification Toast", ""),
    (notices::PREVIOUS, "Focus Previous Notification Toast", ""),
    (notices::FIRST, "Focus First Notification Toast", ""),
    (notices::LAST, "Focus Last Notification Toast", ""),
    (notices::CLEAR, "Clear Notification", ""),
    (notices::EXPAND, "Expand Notification", ""),
    (notices::COLLAPSE, "Collapse Notification", ""),
    (notices::TOGGLE_ONE, "Toggle Notification", ""),
    (
        notices::PLACES[0].1,
        "Notifications Position: Bottom Right",
        "",
    ),
    (
        notices::PLACES[1].1,
        "Notifications Position: Bottom Left",
        "",
    ),
    (
        notices::PLACES[2].1,
        "Notifications Position: Top Right",
        "",
    ),
    (
        "workbench.action.focusNextPart",
        "View: Focus Next Part",
        "f6",
    ),
    (
        "workbench.action.focusPreviousPart",
        "View: Focus Previous Part",
        "shift-f6",
    ),
    (
        "workbench.action.focusSideBar",
        "View: Focus into Primary Side Bar",
        "cmd-0",
    ),
    (
        "workbench.action.focusAuxiliaryBar",
        "View: Focus into Secondary Side Bar",
        "",
    ),
    ("workbench.action.focusPanel", "View: Focus into Panel", ""),
    (
        "workbench.action.focusActivityBar",
        "View: Focus Activity Bar",
        "",
    ),
    (
        "workbench.action.focusStatusBar",
        "View: Focus Status Bar",
        "",
    ),
    (
        "workbench.action.focusTitleBar",
        "View: Focus Title Bar",
        "",
    ),
    (
        "workbench.actions.menubar.focus",
        "Focus Application Menu",
        "",
    ),
    (
        "workbench.action.navigateLeft",
        "View: Navigate to the View on the Left",
        "",
    ),
    (
        "workbench.action.navigateRight",
        "View: Navigate to the View on the Right",
        "",
    ),
    (
        "workbench.action.navigateUp",
        "View: Navigate to the View Above",
        "",
    ),
    (
        "workbench.action.navigateDown",
        "View: Navigate to the View Below",
        "",
    ),
    (
        "workbench.action.nextSideBarView",
        "View: Next Primary Side Bar View",
        "",
    ),
    (
        "workbench.action.previousSideBarView",
        "View: Previous Primary Side Bar View",
        "",
    ),
    (
        "workbench.action.nextAuxiliaryBarView",
        "View: Next Secondary Side Bar View",
        "",
    ),
    (
        "workbench.action.previousAuxiliaryBarView",
        "View: Previous Secondary Side Bar View",
        "",
    ),
    (
        "workbench.action.nextPanelView",
        "View: Next Panel View",
        "",
    ),
    (
        "workbench.action.previousPanelView",
        "View: Previous Panel View",
        "",
    ),
    (
        "workbench.action.closeSidebar",
        "View: Close Primary Side Bar",
        "",
    ),
    (
        "workbench.action.closeAuxiliaryBar",
        "View: Hide Secondary Side Bar",
        "",
    ),
    ("workbench.action.closePanel", "View: Hide Panel", ""),
    (
        "workbench.statusBar.focusPrevious",
        "Status Bar: Focus Previous Item",
        "",
    ),
    (
        "workbench.statusBar.focusNext",
        "Status Bar: Focus Next Item",
        "",
    ),
    (
        "workbench.statusBar.focusFirst",
        "Status Bar: Focus First Item",
        "",
    ),
    (
        "workbench.statusBar.focusLast",
        "Status Bar: Focus Last Item",
        "",
    ),
    (
        "workbench.statusBar.clearFocus",
        "Status Bar: Leave Item",
        "",
    ),
    ("workbench.action.openView", "View: Open View…", ""),
    (
        "workbench.action.quickOpenView",
        "View: Quick Open View",
        if cfg!(target_os = "linux") {
            ""
        } else {
            "ctrl-q"
        },
    ),
    (
        "workbench.action.quickOpenTerm",
        "Terminal: Switch Active Terminal",
        "",
    ),
    (
        "workbench.action.clearCommandHistory",
        "Clear Command History",
        "",
    ),
    (
        "workbench.action.clearEditorHistory",
        "Clear Editor History",
        "",
    ),
    (
        "workbench.action.clearEditorHistoryWithoutConfirm",
        "Clear Editor History without Confirmation",
        "",
    ),
    (
        "workbench.action.openPreviousEditorFromHistory",
        "View: Quick Open Previous Editor from History",
        "",
    ),
    (
        "workbench.action.quickOpenPreviousEditor",
        "View: Quick Open with the Previous Editor",
        "",
    ),
    (
        "workbench.action.quickOpenNavigateNext",
        "Navigate Next in Quick Open",
        "",
    ),
    (
        "workbench.action.quickOpenNavigatePrevious",
        "Navigate Previous in Quick Open",
        "",
    ),
    (
        "workbench.action.quickOpenNavigateNextInFilePicker",
        "Navigate Next in the File List",
        "",
    ),
    (
        "workbench.action.quickOpenNavigatePreviousInFilePicker",
        "Navigate Previous in the File List",
        "",
    ),
    (
        "workbench.action.quickOpenNavigateNextInViewPicker",
        "Navigate Next in the View List",
        "",
    ),
    (
        "workbench.action.quickOpenNavigatePreviousInViewPicker",
        "Navigate Previous in the View List",
        "",
    ),
    (
        "workbench.action.quickOpenSelectNext",
        "Select Next in Quick Open",
        "",
    ),
    (
        "workbench.action.quickOpenSelectPrevious",
        "Select Previous in Quick Open",
        "",
    ),
    (
        "workbench.action.quickOpenNavigateNextInEditorPicker",
        "Navigate Next in the Editor List",
        "",
    ),
    (
        "workbench.action.quickOpenNavigatePreviousInEditorPicker",
        "Navigate Previous in the Editor List",
        "",
    ),
    (
        "workbench.action.quickOpenNavigateNextInTerminalPicker",
        "Navigate Next in the Terminal List",
        "",
    ),
    (
        "workbench.action.quickOpenNavigatePreviousInTerminalPicker",
        "Navigate Previous in the Terminal List",
        "",
    ),
    (
        "workbench.action.quickOpenNavigateNextInRecentFilesPicker",
        "Navigate Next in the Recent List",
        "",
    ),
    (
        "workbench.action.quickOpenNavigatePreviousInRecentFilesPicker",
        "Navigate Previous in the Recent List",
        "",
    ),
    (
        "workbench.action.quickOpenRecent",
        "File: Quick Open Recent…",
        "",
    ),
    (
        "workbench.action.alignQuickInputTop",
        "Align Quick Input Top",
        "",
    ),
    (
        "workbench.action.alignQuickInputCenter",
        "Align Quick Input Center",
        "",
    ),
    ("workbench.action.focusQuickOpen", "Focus Quick Open", ""),
    (
        "workbench.action.acceptSelectedQuickOpenItem",
        "Accept the Selected Quick Open Item",
        "",
    ),
    (
        "workbench.action.alternativeAcceptSelectedQuickOpenItem",
        "Accept the Selected Quick Open Item and Keep It Open",
        "",
    ),
    ("workbench.action.closeQuickOpen", "Close Quick Open", ""),
    (
        "workbench.action.quickPickManyToggle",
        "Toggle the Selected Quick Pick Item",
        "",
    ),
    (
        "workbench.action.quickInputBack",
        "Go Back in Quick Input",
        "",
    ),
    ("settings", "Preferences: Open Settings", "cmd-,"),
    (settings::files::PAGE, "Preferences: Open Settings (UI)", ""),
    (browsers::OPEN, "Browser: Open Integrated Browser", ""),
    (
        browsers::OPEN_FILE,
        "Browser: Open in Integrated Browser",
        "",
    ),
    (browsers::OPEN_OR_LIST, "Browser", ""),
    (browsers::NEW, "Browser: New Tab", "cmd-t"),
    (
        browsers::LIST,
        "Browser: Quick Open Browser Tab...",
        "cmd-shift-a",
    ),
    (browsers::ADDRESS, "Browser: Focus URL Input", "cmd-l"),
    (
        browsers::BACK,
        "Browser: Go Back",
        if cfg!(target_os = "macos") {
            "cmd-["
        } else {
            "alt-left"
        },
    ),
    (
        browsers::FORWARD,
        "Browser: Go Forward",
        if cfg!(target_os = "macos") {
            "cmd-]"
        } else {
            "alt-right"
        },
    ),
    (browsers::RELOAD, "Browser: Reload", "cmd-r"),
    (browsers::HARD_RELOAD, "Browser: Hard Reload", "cmd-shift-r"),
    (browsers::STOP, "Browser: Stop Loading", ""),
    (browsers::FAVORITE, "Browser: Add to Favorites", "cmd-d"),
    (browsers::HISTORY, "Browser: History", ""),
    (browsers::OUTSIDE, "Browser: Open in External Browser", ""),
    (browsers::SETTINGS, "Browser: Browser Settings", ""),
    (browsers::DUPLICATE, "Browser: Duplicate Tab", ""),
    (browsers::ZOOM_IN, "Browser: Zoom In", "cmd-="),
    (browsers::ZOOM_OUT, "Browser: Zoom Out", "cmd--"),
    (
        browsers::ZOOM_RESET,
        "Browser: Reset Zoom",
        if cfg!(target_os = "macos") {
            "cmd-0"
        } else {
            "ctrl-numpad0"
        },
    ),
    (browsers::FIND, "Browser: Find in Page", "cmd-f"),
    (browsers::FIND_CLOSE, "Browser: Close Find Widget", ""),
    (browsers::FIND_NEXT, "Browser: Find Next", ""),
    (browsers::FIND_PREVIOUS, "Browser: Find Previous", ""),
    (browsers::TOOLS, "Browser: Developer Tools", "f12"),
    (browsers::RIGHTS, "Browser: Site Permissions", ""),
    (browsers::DEVICE, "Browser: Device Emulation", ""),
    (browsers::MOBILE, "Browser: Toggle Mobile Emulation", ""),
    (browsers::PRESET, "Browser: Emulate Device...", ""),
    (browsers::USER_AGENT, "Browser: Emulate User Agent...", ""),
    (browsers::DEVICE_RESET, "Browser: Reset Emulation", ""),
    (
        browsers::CLEAR_GLOBAL,
        "Browser: Clear Storage (Global)",
        "",
    ),
    (
        browsers::CLEAR_WORKSPACE,
        "Browser: Clear Storage (Workspace)",
        "",
    ),
    (
        browsers::CLEAR_PRIVATE,
        "Browser: Clear Storage (Ephemeral)",
        "",
    ),
    (browsers::CLOSE_ALL, "Browser: Close All Browser Tabs", ""),
    (
        browsers::CLOSE_GROUP,
        "Browser: Close All Browser Tabs in Group",
        "",
    ),
    (PROFILE_IMPORT, "Profiles: Import Profile...", ""),
    (PROFILE_EXPORT, "Profiles: Export Profile...", ""),
    (
        profiles::IMPORT_SOME,
        "Profiles: Import Single Preferences...",
        "",
    ),
    (
        profiles::EXPORT_SOME,
        "Profiles: Export Single Preferences...",
        "",
    ),
    (profiles::MANAGE, "Preferences: Open Profiles (UI)", ""),
    (profiles::SWITCH, "Profiles: Switch Profile...", ""),
    (profiles::CREATE, "Profiles: New Profile...", ""),
    (
        profiles::SAVE_AS,
        "Profiles: Save Current Profile As...",
        "",
    ),
    (profiles::DELETE, "Profiles: Delete Profile...", ""),
    (
        profiles::NEW_WINDOW,
        "Profiles: New Window with Profile...",
        "",
    ),
    (
        profiles::TEMPORARY,
        "Profiles: New Window with Temporary Profile",
        "",
    ),
    (profiles::HELP, "Help: Profiles", ""),
    (profiles::CLEAN_UP, "Developer: Cleanup Profiles", ""),
    (
        profiles::RESET,
        "Developer: Reset Workspace Profiles Associations",
        "",
    ),
    (FORWARD_PORT, "Ports: Forward a Port...", ""),
    (LIST_PORTS, "Ports: Focus on Ports View", ""),
    (OPEN_PORT, "Ports: Open Port in Browser", ""),
    (ports::ADD, "Ports: Forward a Port", ""),
    (ports::LABEL, "Ports: Set Port Label", ""),
    (ports::STOP, "Ports: Stop Forwarding Port", ""),
    (ports::COPY, "Ports: Copy Local Address", ""),
    (ports::MOVE, "Ports: Change Local Address Port", ""),
    (ports::OPEN, "Ports: Open in Browser", ""),
    (ports::PREVIEW, "Ports: Preview in Editor", ""),
    (ports::HTTP, "Ports: Change Port Protocol to HTTP", ""),
    (ports::HTTPS, "Ports: Change Port Protocol to HTTPS", ""),
    (COPY_PORT, "Ports: Copy Local Address...", ""),
    (VERIFY_PORT, "Ports: Verify Browser Connection...", ""),
    (STOP_PORT, "Ports: Stop Forwarding...", ""),
    (ports::UNUSED, "Remote: Close Unused Forwarded Ports", ""),
    (ports::TOGGLE, "Toggle Forwarded Ports View", ""),
    (
        "settings.user",
        "Preferences: Open User Settings (JSON)",
        "",
    ),
    (
        "settings.workspace",
        "Preferences: Open Workspace Settings (JSON)",
        "",
    ),
    (
        "workbench.action.openGlobalSettings",
        "Preferences: Open User Settings",
        "",
    ),
    (
        "workbench.action.openWorkspaceSettings",
        "Preferences: Open Workspace Settings",
        "",
    ),
    (
        "workbench.action.openFolderSettings",
        "Preferences: Open Folder Settings",
        "",
    ),
    (
        "workbench.action.openFolderSettingsFile",
        "Preferences: Open Folder Settings (JSON)",
        "",
    ),
    (
        "workbench.action.openApplicationSettingsJson",
        "Preferences: Open Application Settings (JSON)",
        "",
    ),
    (
        distant::settings::PAGE,
        "Preferences: Open Remote Settings",
        "",
    ),
    (
        distant::settings::FILE,
        "Preferences: Open Remote Settings (JSON)",
        "",
    ),
    (
        "workbench.action.openAccessibilitySettings",
        "Preferences: Open Accessibility Settings",
        "",
    ),
    (
        "workbench.action.openRawDefaultSettings",
        "Preferences: Open Default Settings (JSON)",
        "",
    ),
    (
        "workbench.action.openDefaultKeybindingsFile",
        "Preferences: Open Default Keyboard Shortcuts (JSON)",
        "",
    ),
    (
        "workbench.action.configureLanguageBasedSettings",
        "Preferences: Configure Language Specific Settings...",
        "",
    ),
    (settings::filtered::ONLINE, "Online Services Settings", ""),
    (
        "settings.filterUntrusted",
        "Show untrusted workspace settings",
        "",
    ),
    ("settings.switchToJSON", "Open Settings (JSON)", ""),
    (
        "settings.action.search",
        "Preferences: Focus Settings Search",
        "",
    ),
    (
        "settings.action.clearSearchResults",
        "Preferences: Clear Settings Search Results",
        "",
    ),
    (
        "settings.action.focusSettingsFile",
        "Focus settings file",
        "",
    ),
    (
        "settings.action.focusSettingsFromSearch",
        "Focus settings file",
        "",
    ),
    (
        "settings.action.showPreviousSearch",
        "Show Previous Search in Settings",
        "",
    ),
    (
        "settings.action.focusSettingsFromSearchOnEnter",
        "Focus First Setting from Search",
        "",
    ),
    (
        "settings.action.focusSearchFromSettings",
        "Focus Settings Search from Settings",
        "",
    ),
    (
        "settings.action.focusSettingsList",
        "Focus settings list",
        "",
    ),
    (
        settings::keys::CATEGORIES,
        "Preferences: Focus Settings Table of Contents",
        "",
    ),
    (settings::keys::CONTROL, "Focus Setting Control", ""),
    (
        settings::keys::MENU,
        "Preferences: Show Setting Context Menu",
        "",
    ),
    (
        "settings.action.focusLevelUp",
        "Preferences: Move Focus Up One Level",
        "",
    ),
    ("settings.resetSetting", "Reset Setting", ""),
    ("settings.copySettingId", "Copy Setting ID", ""),
    ("settings.copySettingAsJSON", "Copy Setting as JSON", ""),
    (
        "settings.applyToAllProfiles",
        "Apply Setting to all Profiles",
        "",
    ),
    (settings::filtered::EDITORS, "View: Configure Editors", ""),
    (settings::filtered::TABS, "View: Configure Tabs", ""),
    (
        settings::filtered::TRUST,
        "Workspaces: Configure Workspace Trust Settings",
        "",
    ),
    (
        "workbench.action.editListItem",
        "Preferences: Edit Item",
        "",
    ),
    (
        "workbench.action.removeListItem",
        "Preferences: Remove Item",
        "",
    ),
    (
        "workbench.action.resetListItem",
        "Preferences: Reset Item",
        "",
    ),
    (
        menus::shortcuts::OPEN,
        "Preferences: Open Keyboard Shortcuts",
        "cmd-k cmd-s",
    ),
    (
        "keybindings",
        "Preferences: Open Keyboard Shortcuts (JSON)",
        "",
    ),
    ("theme", "Preferences: Color Theme", "cmd-k cmd-t"),
    (
        color_themes::TOGGLE,
        "Preferences: Toggle between Light/Dark Themes",
        "",
    ),
    (
        color_themes::TRY_NEW,
        "Preferences: Try New Default Themes",
        "",
    ),
    (
        color_themes::BROWSE,
        "Preferences: Browse Color Themes in Marketplace",
        "",
    ),
    (
        color_themes::GENERATE,
        "Developer: Generate Color Theme From Current Settings",
        "",
    ),
    (
        color_themes::PREVIEW,
        "Developer: Preview Color Theme File",
        "",
    ),
    (
        "workbench.action.selectIconTheme",
        "Preferences: File Icon Theme",
        "",
    ),
    (
        "workbench.action.selectProductIconTheme",
        "Preferences: Product Icon Theme",
        "",
    ),
    (trust::MANAGE, "Workspaces: Manage Workspace Trust", ""),
    (parts::banner::SHOW, "View: Focus Banner", ""),
    ("workbench.banner.focusBanner", "Banner: Focus Banner", ""),
    (
        "workbench.banner.focusNextAction",
        "Banner: Focus Next Action",
        "",
    ),
    (
        "workbench.banner.focusPreviousAction",
        "Banner: Focus Previous Action",
        "",
    ),
    (metered::CONFIGURE, "Configure Metered Connection", ""),
    ("quickInput.next", "Quick Input: Next Item", ""),
    ("quickInput.previous", "Quick Input: Previous Item", ""),
    ("quickInput.pageNext", "Quick Input: Next Page", ""),
    ("quickInput.pagePrevious", "Quick Input: Previous Page", ""),
    ("quickInput.first", "Quick Input: First Item", ""),
    ("quickInput.last", "Quick Input: Last Item", ""),
    (
        "quickInput.nextSeparatorWithQuickAccessFallback",
        "Quick Input: Next Group or Item",
        "",
    ),
    (
        "quickInput.previousSeparatorWithQuickAccessFallback",
        "Quick Input: Previous Group or Item",
        "",
    ),
    ("quickInput.nextSeparator", "Quick Input: Next Group", ""),
    (
        "quickInput.previousSeparator",
        "Quick Input: Previous Group",
        "",
    ),
    ("quickInput.accept", "Quick Input: Accept", ""),
    (
        "quickInput.acceptInBackground",
        "Quick Input: Accept and Keep Open",
        "",
    ),
    ("quickInput.hide", "Quick Input: Close", ""),
    (
        "acceptRenameInputWithPreview",
        "Rename: Preview Changes",
        "",
    ),
    (
        "focusNextRenameSuggestion",
        "Focus Next Rename Suggestion",
        "",
    ),
    (
        "focusPreviousRenameSuggestion",
        "Focus Previous Rename Suggestion",
        "",
    ),
    (goto::STOP, "Cancel Operation", ""),
    (
        "quickInput.toggleCheckbox",
        "Quick Input: Toggle Check Box",
        "",
    ),
    (
        "quickInput.toggleHover",
        "Quick Input: Toggle Explanation",
        "",
    ),
    ("line", "Go to Line/Column…", "ctrl-g"),
    ("workbench.action.gotoOffset", "Go to Offset…", ""),
    (eol::COMMAND, "Change End of Line Sequence", ""),
    ("indentation", "Change Indentation", ""),
    ("editor.action.indentUsingTabs", "Indent Using Tabs", ""),
    ("editor.action.indentUsingSpaces", "Indent Using Spaces", ""),
    (
        "editor.action.changeTabDisplaySize",
        "Change Tab Display Size",
        "",
    ),
    (
        "editor.action.detectIndentation",
        "Detect Indentation from Content",
        "",
    ),
    (
        "editor.action.indentationToTabs",
        "Convert Indentation to Tabs",
        "",
    ),
    (
        "editor.action.indentationToSpaces",
        "Convert Indentation to Spaces",
        "",
    ),
    ("editor.action.indentLines", "Indent Line", ""),
    ("editor.action.outdentLines", "Outdent Line", ""),
    (
        "expandSelection",
        "Expand Selection",
        if cfg!(target_os = "macos") {
            "ctrl-cmd-shift-right"
        } else {
            "alt-shift-right"
        },
    ),
    (
        "shrinkSelection",
        "Shrink Selection",
        if cfg!(target_os = "macos") {
            "ctrl-cmd-shift-left"
        } else {
            "alt-shift-left"
        },
    ),
    (
        "editor.action.addSelectionToNextFindMatch",
        "Add Next Occurrence",
        "cmd-d",
    ),
    (
        "editor.action.addSelectionToPreviousFindMatch",
        "Add Previous Occurrence",
        "",
    ),
    (
        "editor.action.selectHighlights",
        "Select All Occurrences",
        "cmd-shift-l",
    ),
    (
        "editor.action.insertCursorAtEndOfEachLineSelected",
        "Add Cursors to Line Ends",
        "alt-shift-i",
    ),
    ("editor.action.insertCursorAbove", "Add Cursor Above", ""),
    ("editor.action.insertCursorBelow", "Add Cursor Below", ""),
    ("removeSecondaryCursors", "Remove Secondary Cursors", ""),
    (
        "editor.action.moveSelectionToNextFindMatch",
        "Move Last Selection to Next Find Match",
        "cmd-k cmd-d",
    ),
    (
        "editor.action.moveSelectionToPreviousFindMatch",
        "Move Last Selection to Previous Find Match",
        "",
    ),
    (
        "editor.action.changeAll",
        "Change All Occurrences",
        "cmd-f2",
    ),
    (
        "editor.action.addCursorsToBottom",
        "Add Cursors to Bottom",
        "",
    ),
    ("editor.action.addCursorsToTop", "Add Cursors to Top", ""),
    ("editor.action.focusNextCursor", "Focus Next Cursor", ""),
    (
        "editor.action.focusPreviousCursor",
        "Focus Previous Cursor",
        "",
    ),
    ("cursorUndo", "Cursor Undo", "cmd-u"),
    ("cursorRedo", "Cursor Redo", ""),
    ("expandLineSelection", "Expand Line Selection", "cmd-l"),
    (
        "editor.action.setSelectionAnchor",
        "Set Selection Anchor",
        "cmd-k cmd-b",
    ),
    (
        "editor.action.goToSelectionAnchor",
        "Go to Selection Anchor",
        "",
    ),
    (
        "editor.action.selectFromAnchorToCursor",
        "Select from Anchor to Cursor",
        "cmd-k cmd-k",
    ),
    (
        "editor.action.cancelSelectionAnchor",
        "Cancel Selection Anchor",
        "",
    ),
    (menus::shortcuts::DEFINE, "Define Keybinding", "cmd-k cmd-k"),
    (run_commands::RUN, "Run Commands", ""),
    (text_history::PREVIOUS, "Show Previous Text", ""),
    (text_history::NEXT, "Show Next Text", ""),
    (view_parts::PREVIOUS, "Focus Previous Part of View", ""),
    (view_parts::NEXT, "Focus Next Part of View", ""),
    (
        "keybindings.editor.defineKeybinding",
        "Keyboard Shortcuts: Change Keybinding...",
        "",
    ),
    (
        "keybindings.editor.addKeybinding",
        "Keyboard Shortcuts: Add Keybinding...",
        "",
    ),
    (
        "keybindings.editor.defineWhenExpression",
        "Keyboard Shortcuts: Change When Expression",
        "",
    ),
    (
        "keybindings.editor.acceptWhenExpression",
        "Keyboard Shortcuts: Accept When Expression",
        "",
    ),
    (
        "keybindings.editor.rejectWhenExpression",
        "Keyboard Shortcuts: Cancel When Expression",
        "",
    ),
    (
        "keybindings.editor.removeKeybinding",
        "Keyboard Shortcuts: Remove Keybinding",
        "",
    ),
    (
        "keybindings.editor.resetKeybinding",
        "Keyboard Shortcuts: Reset Keybinding",
        "",
    ),
    (
        "keybindings.editor.searchKeybindings",
        "Keyboard Shortcuts: Focus Search",
        "",
    ),
    (
        "keybindings.editor.focusKeybindings",
        "Keyboard Shortcuts: Focus List",
        "",
    ),
    (
        "keybindings.editor.clearSearchResults",
        "Keyboard Shortcuts: Clear Search Results",
        "",
    ),
    (
        "keybindings.editor.clearSearchHistory",
        "Preferences: Clear Keyboard Shortcuts Search History",
        "",
    ),
    (
        "keybindings.editor.recordSearchKeys",
        "Keyboard Shortcuts: Record Keys",
        "",
    ),
    (
        "keybindings.editor.toggleSortByPrecedence",
        "Keyboard Shortcuts: Sort by Precedence (Highest first)",
        "",
    ),
    (
        "keybindings.editor.showConflicts",
        "Keyboard Shortcuts: Show Same Keybindings",
        "",
    ),
    (
        "keybindings.editor.copyKeybindingEntry",
        "Keyboard Shortcuts: Copy",
        "",
    ),
    (
        "keybindings.editor.copyCommandKeybindingEntry",
        "Keyboard Shortcuts: Copy Command ID",
        "",
    ),
    (
        "keybindings.editor.copyCommandTitle",
        "Keyboard Shortcuts: Copy Command Title",
        "",
    ),
    (
        "keybindings.editor.showDefaultKeybindings",
        "Keyboard Shortcuts: Show System Keybindings",
        "",
    ),
    (
        "keybindings.editor.showExtensionKeybindings",
        "Keyboard Shortcuts: Show Extension Keybindings",
        "",
    ),
    (
        "keybindings.editor.showUserKeybindings",
        "Keyboard Shortcuts: Show User Keybindings",
        "",
    ),
    ("deleteInsideWord", "Delete Word", ""),
    (
        "editor.action.moveCarretLeftAction",
        "Move Selected Text Left",
        "",
    ),
    (
        "editor.action.moveCarretRightAction",
        "Move Selected Text Right",
        "",
    ),
    ("editor.action.transposeLetters", "Transpose Letters", ""),
    ("editor.action.reindentlines", "Reindent Lines", ""),
    (
        "editor.action.reindentselectedlines",
        "Reindent Selected Lines",
        "",
    ),
    (
        "editor.action.insertFinalNewLine",
        "Insert Final New Line",
        "",
    ),
    (
        "editor.action.inPlaceReplace.up",
        "Replace with Previous Value",
        "cmd-shift-,",
    ),
    (
        "editor.action.inPlaceReplace.down",
        "Replace with Next Value",
        "cmd-shift-.",
    ),
    (
        "editor.action.jumpToBracket",
        "Go to Bracket",
        "cmd-shift-\\",
    ),
    ("editor.action.selectToBracket", "Select to Bracket", ""),
    (
        "editor.action.removeBrackets",
        "Remove Brackets",
        "cmd-alt-backspace",
    ),
    ("editor.action.commentLine", "Toggle Line Comment", "cmd-/"),
    (
        "editor.action.addCommentLine",
        "Add Line Comment",
        "cmd-k cmd-c",
    ),
    (
        "editor.action.removeCommentLine",
        "Remove Line Comment",
        "cmd-k cmd-u",
    ),
    (
        "editor.action.blockComment",
        "Toggle Block Comment",
        if cfg!(target_os = "linux") {
            "cmd-shift-a"
        } else {
            "alt-shift-a"
        },
    ),
    ("editor.action.moveLinesUpAction", "Move Line Up", "alt-up"),
    (
        "editor.action.moveLinesDownAction",
        "Move Line Down",
        "alt-down",
    ),
    (
        "editor.action.copyLinesUpAction",
        "Copy Line Up",
        if cfg!(target_os = "linux") {
            "ctrl-alt-shift-up"
        } else {
            "alt-shift-up"
        },
    ),
    (
        "editor.action.copyLinesDownAction",
        "Copy Line Down",
        if cfg!(target_os = "linux") {
            "ctrl-alt-shift-down"
        } else {
            "alt-shift-down"
        },
    ),
    (
        "editor.action.duplicateSelection",
        "Duplicate Selection",
        "",
    ),
    ("editor.action.deleteLines", "Delete Line", "cmd-shift-k"),
    (
        "editor.action.insertLineBefore",
        "Insert Line Above",
        "cmd-shift-enter",
    ),
    (
        "editor.action.insertLineAfter",
        "Insert Line Below",
        "cmd-enter",
    ),
    (
        "editor.action.joinLines",
        "Join Lines",
        if cfg!(target_os = "macos") {
            "ctrl-j"
        } else {
            ""
        },
    ),
    (
        "editor.action.sortLinesAscending",
        "Sort Lines Ascending",
        "",
    ),
    (
        "editor.action.sortLinesDescending",
        "Sort Lines Descending",
        "",
    ),
    ("editor.action.reverseLines", "Reverse Lines", ""),
    (
        "editor.action.removeDuplicateLines",
        "Delete Duplicate Lines",
        "",
    ),
    (
        "editor.action.trimTrailingWhitespace",
        "Trim Trailing Whitespace",
        "cmd-k cmd-x",
    ),
    (
        "editor.action.transpose",
        "Transpose Characters around the Cursor",
        "",
    ),
    ("deleteAllLeft", "Delete All Left", ""),
    ("deleteAllRight", "Delete All Right", ""),
    (
        "editor.action.transformToUppercase",
        "Transform to Uppercase",
        "",
    ),
    (
        "editor.action.transformToLowercase",
        "Transform to Lowercase",
        "",
    ),
    (
        "editor.action.transformToTitlecase",
        "Transform to Title Case",
        "",
    ),
    (
        "editor.action.transformToCamelcase",
        "Transform to Camel Case",
        "",
    ),
    (
        "editor.action.transformToPascalcase",
        "Transform to Pascal Case",
        "",
    ),
    (
        "editor.action.transformToSnakecase",
        "Transform to Snake Case",
        "",
    ),
    (
        "editor.action.transformToKebabcase",
        "Transform to Kebab Case",
        "",
    ),
    ("gotoSymbol", "Go to Symbol in Editor…", "cmd-shift-o"),
    ("showAllSymbols", "Go to Symbol in Workspace…", "cmd-t"),
    ("new", "File: New Untitled Text File", "cmd-n"),
    (new_file::CREATE, "Create File", ""),
    (
        new_file::LIST,
        "Create: New File...",
        if cfg!(target_os = "macos") {
            "cmd-alt-ctrl-n"
        } else {
            "ctrl-alt-super-n"
        },
    ),
    ("open", "File: Open File…", "cmd-o"),
    (file_dialogs::local::FILE, "Open Local File...", ""),
    (file_dialogs::local::FOLDER, "Open Local Folder...", ""),
    (file_dialogs::local::EITHER, "Open Local...", ""),
    (file_dialogs::local::SAVE, "Save Local File...", ""),
    ("openEncoding", "File: Open File with Encoding…", ""),
    (encoding::COMMAND, "Change File Encoding", ""),
    (
        local_history::FIND,
        "Local History: Find Entry to Restore...",
        "",
    ),
    (
        local_history::RESTORE,
        "Local History: Restore Contents...",
        "",
    ),
    (local_history::CREATE, "Local History: Create Entry", ""),
    (
        "workbench.action.localHistory.compareWithFile",
        "Local History: Compare with File...",
        "",
    ),
    (
        "workbench.action.localHistory.compareWithPrevious",
        "Local History: Compare with Previous...",
        "",
    ),
    (
        "workbench.action.localHistory.selectForCompare",
        "Local History: Select for Compare...",
        "",
    ),
    (
        "workbench.action.localHistory.compareWithSelected",
        "Local History: Compare with Selected...",
        "",
    ),
    (
        "workbench.action.localHistory.open",
        "Local History: Show Contents...",
        "",
    ),
    (
        local_history::RESTORE_SHOWN,
        "Local History: Restore Shown Entry",
        "",
    ),
    (
        "workbench.action.localHistory.revealInOS",
        "Local History: Show Entry on Disk...",
        "",
    ),
    (
        "workbench.action.localHistory.rename",
        "Local History: Rename Entry...",
        "",
    ),
    (
        "workbench.action.localHistory.delete",
        "Local History: Delete Entry...",
        "",
    ),
    (local_history::CLEAR, "Local History: Delete All", ""),
    ("recent", "File: Open Recent…", "ctrl-r"),
    ("clearRecent", "File: Clear Recently Opened", ""),
    ("addFolder", "File: Add Folder to Workspace…", ""),
    (projects::commands::SET, "Workspaces: Replace Folders…", ""),
    (new_tab::TEXT, "New Untitled Text File", ""),
    (new_tab::MARKDOWN, "New Markdown Document", ""),
    (new_tab::PAGE, "New Integrated Browser", ""),
    (
        projects::commands::REMOVE_ROOT,
        "Workspaces: Remove Folder",
        "",
    ),
    ("saveWorkspaceAs", "File: Save Workspace As…", ""),
    ("openWorkspace", "File: Open Workspace from File…", ""),
    (projects::commands::EITHER, "File: Open…", ""),
    (
        projects::commands::EITHER_NEW,
        "File: Open in New Window…",
        "",
    ),
    (
        projects::commands::FILE_NEW,
        "File: Open File in New Window…",
        "",
    ),
    (
        projects::commands::FOLDER_NEW,
        "File: Open Folder in New Window…",
        "",
    ),
    (
        projects::commands::WORKSPACE_NEW,
        "File: Open Workspace in New Window…",
        "",
    ),
    (
        projects::commands::CONFIG,
        "Workspaces: Open Workspace Configuration File",
        "",
    ),
    (
        projects::commands::REMOVE,
        "Workspaces: Remove Folder from Workspace…",
        "",
    ),
    (
        projects::commands::DUPLICATE,
        "Workspaces: Duplicate As Workspace in New Window",
        "",
    ),
    (projects::from_editor::OPEN, "Open Workspace", ""),
    ("folder", "File: Open Folder…", "cmd-k cmd-o"),
    ("openWith", "View: Reopen Editor With…", ""),
    (
        editor_types::AS_TEXT,
        "View: Reopen Editor with Text Editor",
        "",
    ),
    (editor_types::TOGGLE, "View: Toggle Editor Type", ""),
    ("save", "File: Save", "cmd-s"),
    ("saveAs", "File: Save As…", "cmd-shift-s"),
    ("revert", "File: Revert File", ""),
    (
        saving::conflict::ACCEPT,
        "File: Use Your Changes and Overwrite File Contents",
        "",
    ),
    (
        saving::conflict::DISCARD,
        "File: Discard Your Changes and Revert to File Contents",
        "",
    ),
    (REVERT_CLOSE, "View: Revert and Close Editor", ""),
    (
        "compareSaved",
        "File: Compare Active File with Saved",
        "cmd-k d",
    ),
    (
        review::CLIPBOARD,
        "File: Compare Active File with Clipboard",
        "cmd-k c",
    ),
    (
        "workbench.action.editor.nextChange",
        "Go to Next Change",
        "alt-f5",
    ),
    (
        "workbench.action.editor.previousChange",
        "Go to Previous Change",
        "alt-shift-f5",
    ),
    (diff::commands::NEXT, "Go to Next Change", "alt-f5"),
    (
        diff::viewer::NEXT,
        "Accessible Diff Viewer: Go to Next Difference",
        "f7",
    ),
    (
        diff::viewer::PREVIOUS,
        "Accessible Diff Viewer: Go to Previous Difference",
        "shift-f7",
    ),
    (
        diff::commands::PREVIOUS,
        "Go to Previous Change",
        "alt-shift-f5",
    ),
    (
        diff::commands::TOGGLE_INLINE,
        "Compare: Toggle Inline View",
        "",
    ),
    (diff::commands::INLINE, "Inline", ""),
    (diff::commands::SIDE_BY_SIDE, "Side by Side", ""),
    (diff::commands::AUTOMATIC, "Automatic", ""),
    (
        diff::commands::SPACE,
        "Toggle Use Inline View When Space Is Limited",
        "",
    ),
    (
        diff::commands::WHITESPACE,
        "Show Leading/Trailing Whitespace Differences",
        "",
    ),
    (
        diff::commands::COLLAPSE,
        "Toggle Collapse Unchanged Regions",
        "",
    ),
    (
        diff::commands::COLLAPSE_ALL,
        "Diff Editor: Collapse All Unchanged Regions",
        "",
    ),
    (
        diff::commands::SHOW_ALL,
        "Diff Editor: Show All Unchanged Regions",
        "",
    ),
    (diff::commands::MOVES, "Toggle Show Moved Code Blocks", ""),
    (diff::commands::SYNC, "Resize All Diffs Together", ""),
    (diff::commands::LEAVE_MOVE, "Exit Compare Move", ""),
    (diff::commands::REVERT, "Diff Editor: Revert", ""),
    (diff::commands::SWITCH, "Diff Editor: Switch Side", ""),
    (diff::commands::PRIMARY, "Focus the Modified Side", ""),
    (diff::commands::SECONDARY, "Focus the Original Side", ""),
    (diff::commands::OTHER, "Focus the Other Side", ""),
    (
        diff::commands::OPEN_SIDE,
        "Open Active Diff Side",
        "cmd-k shift-o",
    ),
    (
        diff::commands::SWAP,
        "Compare: Swap Left and Right Editor Side",
        "",
    ),
    (
        diff::many::commands::NEXT,
        "Multi Diff Editor: Go to Next Change",
        "alt-f5",
    ),
    (
        diff::many::commands::PREVIOUS,
        "Multi Diff Editor: Go to Previous Change",
        "alt-shift-f5",
    ),
    (
        diff::many::contents::TOGGLE,
        "Multi Diff Editor: Toggle Files",
        "",
    ),
    (
        diff::many::contents::FOCUS,
        "Multi Diff Editor: Focus File List",
        "",
    ),
    (
        diff::many::contents::AS_LIST,
        "Multi Diff Editor: View as List",
        "",
    ),
    (
        diff::many::contents::AS_TREE,
        "Multi Diff Editor: View as Tree",
        "",
    ),
    (diff::many::contents::LEFT, "Multi Diff Editor: Left", ""),
    (diff::many::contents::RIGHT, "Multi Diff Editor: Right", ""),
    (
        diff::many::commands::COLLAPSE_ALL,
        "Multi Diff Editor: Collapse All Diffs",
        "",
    ),
    (
        diff::many::commands::EXPAND_ALL,
        "Multi Diff Editor: Expand All Diffs",
        "",
    ),
    (
        diff::many::commands::OPEN,
        "Multi Diff Editor: Open File",
        "",
    ),
    (quick_diff::NEXT, "Show Next Change", "alt-f3"),
    (quick_diff::PREVIOUS, "Show Previous Change", "shift-alt-f3"),
    (quick_diff::CLOSE, "Close Comparison of Changed Lines", ""),
    (
        quick_diff::FOCUS,
        "Switch Between Text and Comparison of Changed Lines",
        "",
    ),
    (media::search::FIND, "PDF: Find", ""),
    (media::search::NEXT, "PDF: Find Next", ""),
    (media::search::PREVIOUS, "PDF: Find Previous", ""),
    (media::search::SAVE_AS, "PDF: Save As...", ""),
    (media::ZOOM_IN, "Image Preview: Zoom In", ""),
    (media::ZOOM_OUT, "Image Preview: Zoom Out", ""),
    (media::ZOOM_LEVEL, "Image Preview: Select Zoom Level", ""),
    (media::COPY, "Image Preview: Copy", ""),
    (media::AS_TEXT, "Image Preview: Reopen as Source Text", ""),
    (
        media::AS_PREVIEW,
        "Image Preview: Reopen as Image Preview",
        "",
    ),
    ("navigate.next", "Go to Next Symbol Highlight", "f7"),
    (
        "navigate.prev",
        "Go to Previous Symbol Highlight",
        "shift-f7",
    ),
    ("highlight.trigger", "Trigger Symbol Highlight", ""),
    ("autoSave", "File: Toggle Auto Save", ""),
    (
        readonly::SET,
        "File: Set Active Editor Read-only in Session",
        "",
    ),
    (
        readonly::CLEAR,
        "File: Set Active Editor Writeable in Session",
        "",
    ),
    (
        readonly::TOGGLE,
        "File: Toggle Active Editor Read-only in Session",
        "",
    ),
    (
        readonly::RESET,
        "File: Reset Active Editor Read-only in Session",
        "",
    ),
    (
        "saveAll",
        "File: Save All",
        if cfg!(windows) {
            "cmd-k s"
        } else if cfg!(target_os = "macos") {
            "cmd-alt-s"
        } else {
            ""
        },
    ),
    (saving::commands::FILES, "File: Save All Files", ""),
    (saving::commands::GROUP, "File: Save All in Group", ""),
    (
        saving::commands::RAW,
        "File: Save without Formatting",
        if cfg!(windows) {
            "cmd-k cmd-shift-s"
        } else {
            "cmd-k s"
        },
    ),
    ("close", "View: Close Editor", "cmd-w"),
    ("reopenClosed", "View: Reopen Closed Editor", "cmd-shift-t"),
    ("explorer", "View: Show Explorer", "cmd-shift-e"),
    (find_view::FIND, "Search: Find in Files", "cmd-shift-f"),
    (
        find_view::REPLACING,
        "Search: Replace in Files",
        "cmd-shift-h",
    ),
    (find_view::VIEW, "View: Show Search", ""),
    (find_view::REFRESH, "Search: Refresh", ""),
    (find_view::CLEAR, "Search: Clear Search Results", ""),
    (find_view::TREE, "Search: View as Tree", ""),
    (find_view::LIST, "Search: View as List", ""),
    (find_view::COLLAPSE, "Search: Collapse All", ""),
    (find_view::EXPAND, "Search: Expand All", ""),
    (find_view::CLEAR_HISTORY, "Search: Clear Search History", ""),
    (find_view::FOCUS_LIST, "Search: Focus List", ""),
    (find_view::NEXT, "Search: Focus Next Search Result", "f4"),
    (
        find_view::PREVIOUS,
        "Search: Focus Previous Search Result",
        "shift-f4",
    ),
    (find_view::ON_TYPE, "Search: Toggle Search on Type", ""),
    (
        find_view::ONLY_OPEN,
        "Search: Toggle Search Only in Open Editors",
        "",
    ),
    (find_view::FROM_VIEW, "Search: Open New Search Editor", ""),
    (find_view::NEXT_INPUT, "Search: Focus Next Input", ""),
    (
        find_view::PREVIOUS_INPUT,
        "Search: Focus Previous Input",
        "",
    ),
    (
        find_view::FROM_RESULTS,
        "Search: Focus Search from Results",
        "",
    ),
    (find_view::OPEN, "Search: Open Result", ""),
    (find_view::OPEN_SIDE, "Search: Open Result to the Side", ""),
    (find_view::CURSORS, "Search: Add Cursors at Results", ""),
    (find_view::CLOSE_REPLACE, "Search: Close Replace", ""),
    (find_view::CASE, "Search: Toggle Match Case", ""),
    (find_view::WORD, "Search: Toggle Match Whole Word", ""),
    (find_view::REGEX, "Search: Toggle Regular Expression", ""),
    (find_view::PRESERVE, "Search: Toggle Preserve Case", ""),
    (find_view::DETAILS, "Search: Toggle Search Details", ""),
    (find_view::REMOVE, "Search: Dismiss", ""),
    (find_view::REPLACE, "Search: Replace", ""),
    (find_view::REPLACE_FILE, "Search: Replace All in File", ""),
    (
        find_view::REPLACE_FOLDER,
        "Search: Replace All in Folder",
        "",
    ),
    (find_view::COPY, "Search: Copy", ""),
    (find_view::COPY_PATH, "Search: Copy Path", ""),
    (find_view::COPY_ALL, "Search: Copy All", ""),
    (find_view::RESTRICT, "Search: Restrict to Folder", ""),
    (find_view::EXCLUDE, "Search: Exclude Folder", ""),
    (find_view::INCLUDE_TYPE, "Search: Include File Type", ""),
    (find_view::EXCLUDE_TYPE, "Search: Exclude File Type", ""),
    (find_view::EXPAND_ALL, "Search: Expand Recursively", ""),
    (find_view::EDITOR, "Search: Focus Active Editor", ""),
    (find_view::REVEAL, "Search: Reveal in Explorer View", ""),
    (find_view::ANYWHERE, "Search: Find in Workspace", ""),
    (replacement::REVIEW, "Search: Review Replacements…", ""),
    (replacement::CANCEL, "Search: Cancel Search", ""),
    (
        find_view::EXCLUDES,
        "Search: Toggle Exclude Settings and Ignore Files",
        "",
    ),
    (search_editor::NEW, "Search: New Search Editor", ""),
    (search_editor::OPEN, "Search: Open Search Editor", ""),
    (
        search_editor::SIDE,
        "Search: Open New Search Editor to the Side",
        "",
    ),
    (
        search_editor::HANDOFF,
        "Search: Open Results in Editor",
        if cfg!(target_os = "macos") {
            "cmd-enter"
        } else {
            "alt-enter"
        },
    ),
    (
        search_editor::RERUN,
        "Search Editor: Search Again",
        "cmd-shift-r",
    ),
    (
        search_editor::FOCUS,
        "Search Editor: Focus Search Editor Input",
        "",
    ),
    (
        search_editor::INCLUDE,
        "Search Editor: Focus Files to Include",
        "",
    ),
    (
        search_editor::EXCLUDE,
        "Search Editor: Focus Files to Exclude",
        "",
    ),
    (
        search_editor::CONTEXT,
        "Search Editor: Toggle Context Lines",
        "",
    ),
    (
        search_editor::MORE,
        "Search Editor: Increase Context Lines",
        "",
    ),
    (
        search_editor::LESS,
        "Search Editor: Decrease Context Lines",
        "",
    ),
    (
        search_editor::ONLY_OPEN,
        "Search Editor: Toggle Open Editors Only",
        "",
    ),
    (
        search_editor::IGNORE,
        "Search Editor: Toggle Exclude Settings and Ignore Files",
        "",
    ),
    (
        search_editor::REMOVE,
        "Search Editor: Delete File Results",
        "",
    ),
    (search_editor::ALL, "Search Editor: Select All Matches", ""),
    (search_editor::CLEAN, "Search Editor: Clean State", ""),
    (search_editor::CASE, "Search Editor: Toggle Match Case", ""),
    (
        search_editor::WORD,
        "Search Editor: Toggle Match Whole Word",
        "",
    ),
    (
        search_editor::REGEX,
        "Search Editor: Toggle Use Regular Expression",
        "",
    ),
    ("scm", "View: Show Source Control", "ctrl-shift-g"),
    (changes::LIST, "Source Control: View as List", ""),
    (changes::TREE, "Source Control: View as Tree", ""),
    (changes::LIST_TOO, "Source Control: View as List", ""),
    (changes::TREE_TOO, "Source Control: View as Tree", ""),
    (changes::BY_NAME, "Source Control: Sort Changes by Name", ""),
    (changes::BY_PATH, "Source Control: Sort Changes by Path", ""),
    (
        changes::BY_STATUS,
        "Source Control: Sort Changes by Status",
        "",
    ),
    (changes::COLLAPSE, "Source Control: Collapse All", ""),
    (changes::NEXT_INPUT, "Source Control: Focus Next Input", ""),
    (
        changes::PREVIOUS_INPUT,
        "Source Control: Focus Previous Input",
        "",
    ),
    (
        changes::NEXT_GROUP,
        "Source Control: Focus Next Resource Group",
        "",
    ),
    (
        changes::PREVIOUS_GROUP,
        "Source Control: Focus Previous Resource Group",
        "",
    ),
    (changes::ACCEPT, "Source Control: Accept Input", "cmd-enter"),
    (changes::CLEAR, "Source Control: Clear Input", "escape"),
    (
        changes::HIDE_NOTE,
        "Source Control: Clear Validation",
        "escape",
    ),
    (changes::NEXT, "Source Control: View Next Commit", "down"),
    (
        changes::PREVIOUS,
        "Source Control: View Previous Commit",
        "up",
    ),
    (
        changes::FORCE_NEXT,
        "Source Control: View Next Commit",
        "alt-down",
    ),
    (
        changes::FORCE_PREVIOUS,
        "Source Control: View Previous Commit",
        "alt-up",
    ),
    (
        repositories::CHOOSE,
        "Source Control: Select Active Repository",
        "",
    ),
    (
        repositories::SHELL,
        "Source Control: Open in Integrated Terminal",
        "",
    ),
    (
        repositories::TERMINAL,
        "Source Control: Open in External Terminal",
        "",
    ),
    (
        repositories::BY_TIME,
        "Source Control: Sort Repositories by Discovery Time",
        "",
    ),
    (
        repositories::BY_NAME,
        "Source Control: Sort Repositories by Name",
        "",
    ),
    (
        repositories::BY_PATH,
        "Source Control: Sort Repositories by Path",
        "",
    ),
    (
        changes::together::SINGLE,
        "Source Control: Select Single Repository",
        "",
    ),
    (
        changes::together::MULTIPLE,
        "Source Control: Select Multiple Repositories",
        "",
    ),
    (
        changes::together::COLLAPSE_ALL,
        "Source Control: Collapse All Repositories",
        "",
    ),
    (
        changes::together::EXPAND_ALL,
        "Source Control: Expand All Repositories",
        "",
    ),
    (graph::FOCUS, "Source Control: Focus on Graph View", ""),
    (graph::REPOSITORY, "Source Control: Repository Picker", ""),
    (graph::FILE, "Source Control: Open File", ""),
    (
        repositories::FOCUS,
        "Source Control: Focus on Repositories View",
        "",
    ),
    (
        graph::NAMES,
        "Source Control: History Item Reference Picker",
        "",
    ),
    (
        graph::CURRENT,
        "Source Control: Go to Current History Item",
        "",
    ),
    (graph::REFRESH, "Source Control: Refresh Graph", ""),
    (graph::LIST, "Source Control: View Graph as List", ""),
    (graph::TREE, "Source Control: View Graph as Tree", ""),
    (graph::VIEW, "Source Control: Open Changes", ""),
    (graph::COPY_ID, "Git: Copy Commit ID", ""),
    (graph::COPY_MESSAGE, "Git: Copy Commit Message", ""),
    (
        "scm.openChanges",
        "Source Control: Open Changes for Active File",
        "",
    ),
    ("git.init", "Git: Initialize Repository", ""),
    ("git.clone", "Git: Clone", ""),
    ("git.cloneRecursive", "Git: Clone (Recursive)", ""),
    ("git.refresh", "Git: Refresh", ""),
    ("git.showOutput", "Git: Show Git Output", ""),
    ("git.openChange", "Git: Open Changes", ""),
    ("git.openAllChanges", "Git: Open All Changes", ""),
    ("git.viewChanges", "Git: Open Changes", ""),
    (
        "git.viewUntrackedChanges",
        "Git: Open Untracked Changes",
        "",
    ),
    ("git.openFile", "Git: Open File", ""),
    ("git.openFile2", "Git: Open File", ""),
    ("git.openHEADFile", "Git: Open File (HEAD)", ""),
    ("git.rename", "Git: Rename", ""),
    ("git.delete", "Git: Delete", ""),
    ("git.ignore", "Git: Add to .gitignore", ""),
    ("git.closeAllDiffEditors", "Git: Close All Diff Editors", ""),
    (
        "git.closeAllUnmodifiedEditors",
        "Git: Close All Unmodified Editors",
        "",
    ),
    ("git.openRepository", "Git: Open Repository", ""),
    ("git.close", "Git: Close Repository", ""),
    (
        "git.closeOtherRepositories",
        "Git: Close Other Repositories",
        "",
    ),
    (
        "git.reopenClosedRepositories",
        "Git: Reopen Closed Repositories…",
        "",
    ),
    (
        "git.openRepositoriesInParentFolders",
        "Git: Open Repositories In Parent Folders",
        "",
    ),
    (
        "git.manageUnsafeRepositories",
        "Git: Manage Unsafe Repositories",
        "",
    ),
    ("git.createWorktree", "Git: Create Worktree…", ""),
    ("git.deleteWorktree", "Git: Delete Worktree…", ""),
    (
        "git.openWorktree",
        "Git: Open Worktree in Current Window",
        "",
    ),
    (
        "git.openWorktreeInNewWindow",
        "Git: Open Worktree in New Window",
        "",
    ),
    ("git.selectRepository", "Git: Select Repository…", ""),
    ("git.checkout", "Git: Checkout to…", ""),
    ("git.checkoutDetached", "Git: Checkout to (Detached)…", ""),
    ("git.branch", "Git: Create Branch…", ""),
    ("git.branchFrom", "Git: Create Branch From…", ""),
    ("git.renameBranch", "Git: Rename Branch…", ""),
    ("git.deleteBranch", "Git: Delete Branch…", ""),
    ("git.deleteRemoteBranch", "Git: Delete Remote Branch…", ""),
    ("git.merge", "Git: Merge…", ""),
    ("git.mergeAbort", "Git: Abort Merge", ""),
    ("git.rebase", "Git: Rebase Branch…", ""),
    ("git.rebaseAbort", "Git: Abort Rebase", ""),
    ("git.cherryPick", "Git: Cherry Pick…", ""),
    ("git.cherryPickAbort", "Git: Abort Cherry Pick", ""),
    ("git.createTag", "Git: Create Tag…", ""),
    ("git.deleteTag", "Git: Delete Tag…", ""),
    ("git.deleteRemoteTag", "Git: Delete Remote Tag…", ""),
    ("git.addRemote", "Git: Add Remote…", ""),
    ("git.removeRemote", "Git: Remove Remote", ""),
    ("git.fetch", "Git: Fetch", ""),
    ("git.fetchPrune", "Git: Fetch (Prune)", ""),
    ("git.fetchAll", "Git: Fetch From All Remotes", ""),
    ("git.pull", "Git: Pull", ""),
    ("git.pullRebase", "Git: Pull (Rebase)", ""),
    ("git.pullFrom", "Git: Pull from…", ""),
    ("git.push", "Git: Push", ""),
    ("git.pushForce", "Git: Push (Force)", ""),
    ("git.pushTo", "Git: Push to…", ""),
    ("git.pushToForce", "Git: Push to… (Force)", ""),
    ("git.pushTags", "Git: Push Tags", ""),
    ("git.pushWithTags", "Git: Push (Follow Tags)", ""),
    (
        "git.pushWithTagsForce",
        "Git: Push (Follow Tags, Force)",
        "",
    ),
    ("git.sync", "Git: Sync", ""),
    ("git.syncRebase", "Git: Sync (Rebase)", ""),
    ("git.publish", "Git: Publish Branch…", ""),
    ("git.fetchRef", "Git: Fetch", ""),
    ("git.pullRef", "Git: Pull", ""),
    ("git.pushRef", "Git: Push", ""),
    (
        "git.compareWithWorkspace",
        "Git: Compare with Workspace",
        "",
    ),
    ("git.timeline.openDiff", "Git: Open Changes", ""),
    ("git.timeline.viewCommit", "Git: Open Commit", ""),
    ("git.graph.checkout", "Git: Checkout", ""),
    ("git.graph.checkoutDetached", "Git: Checkout (Detached)", ""),
    ("git.graph.deleteBranch", "Git: Delete Branch", ""),
    ("git.graph.deleteTag", "Git: Delete Tag", ""),
    ("git.graph.cherryPick", "Git: Cherry Pick", ""),
    ("git.graph.compareRef", "Git: Compare with…", ""),
    (
        "git.graph.compareWithRemote",
        "Git: Compare with Remote",
        "",
    ),
    (
        "git.graph.compareWithMergeBase",
        "Git: Compare with Merge Base",
        "",
    ),
    ("git.stashApplyEditor", "Git: Apply Stash", ""),
    ("git.stashPopEditor", "Git: Pop Stash", ""),
    ("git.stashDropEditor", "Git: Drop Stash", ""),
    (
        "git.migrateWorktreeChanges",
        "Git: Migrate Worktree Changes…",
        "",
    ),
    ("git.deleteWorktree2", "Git: Delete Worktree", ""),
    ("git.acceptMerge", "Git: Complete Merge", ""),
    ("git.revealInExplorer", "Git: Reveal in Explorer View", ""),
    (
        "git.revealFileInOS.windows",
        "Git: Reveal in File Explorer",
        "",
    ),
    ("git.revealFileInOS.mac", "Git: Reveal in Finder", ""),
    (
        "git.revealFileInOS.linux",
        "Git: Open Containing Folder",
        "",
    ),
    (
        "git.timeline.compareWithSelected",
        "Git: Compare with Selected",
        "",
    ),
    (
        "git.timeline.selectForCompare",
        "Git: Select for Compare",
        "",
    ),
    ("git.timeline.copyCommitId", "Git: Copy Commit Hash", ""),
    (
        "git.timeline.copyCommitMessage",
        "Git: Copy Commit Message",
        "",
    ),
    ("git.repositories.createBranch", "Git: Create Branch…", ""),
    ("git.repositories.createTag", "Git: Create Tag…", ""),
    (
        "git.repositories.createWorktree",
        "Git: Create Worktree…",
        "",
    ),
    ("git.repositories.checkout", "Git: Checkout", ""),
    (
        "git.repositories.checkoutDetached",
        "Git: Checkout (Detached)",
        "",
    ),
    ("git.repositories.merge", "Git: Merge", ""),
    ("git.repositories.rebase", "Git: Rebase", ""),
    ("git.repositories.createFrom", "Git: Create from…", ""),
    ("git.repositories.deleteBranch", "Git: Delete", ""),
    ("git.repositories.deleteTag", "Git: Delete", ""),
    ("git.repositories.compareRef", "Git: Compare with…", ""),
    (
        "git.repositories.copyBranchName",
        "Git: Copy Branch Name",
        "",
    ),
    ("git.repositories.copyTagName", "Git: Copy Tag Name", ""),
    (
        "git.repositories.copyCommitHash",
        "Git: Copy Commit Hash",
        "",
    ),
    ("git.repositories.stashView", "Git: View Stash", ""),
    ("git.repositories.stashApply", "Git: Apply Stash", ""),
    ("git.repositories.stashPop", "Git: Pop Stash", ""),
    ("git.repositories.stashDrop", "Git: Drop Stash", ""),
    ("git.repositories.copyStashName", "Git: Copy Stash Name", ""),
    (
        "git.repositories.stashCopyBranchName",
        "Git: Copy Branch Name",
        "",
    ),
    ("git.repositories.openWorktree", "Git: Open", ""),
    (
        "git.repositories.openWorktreeInNewWindow",
        "Git: Open in New Window",
        "",
    ),
    ("git.repositories.deleteWorktree", "Git: Delete", ""),
    (
        "git.repositories.worktreeCopyBranchName",
        "Git: Copy Branch Name",
        "",
    ),
    (
        "git.repositories.worktreeCopyCommitHash",
        "Git: Copy Commit Hash",
        "",
    ),
    (
        "git.repositories.worktreeCopyPath",
        "Git: Copy Worktree Path",
        "",
    ),
    ("git.stash", "Git: Stash", ""),
    ("git.stashStaged", "Git: Stash Staged", ""),
    (
        "git.stashIncludeUntracked",
        "Git: Stash (Include Untracked)",
        "",
    ),
    ("git.stashPop", "Git: Pop Stash…", ""),
    ("git.stashPopLatest", "Git: Pop Latest Stash", ""),
    ("git.stashApply", "Git: Apply Stash…", ""),
    ("git.stashApplyLatest", "Git: Apply Latest Stash", ""),
    ("git.stashDrop", "Git: Drop Stash…", ""),
    ("git.stashDropAll", "Git: Drop All Stashes…", ""),
    ("git.stashView", "Git: View Stash…", ""),
    (
        "git.blame.toggleStatusBarItem",
        "Git: Toggle Git Blame Status Bar Item",
        "",
    ),
    (
        "git.blame.toggleEditorDecoration",
        "Git: Toggle Git Blame Editor Decoration",
        "",
    ),
    ("git.viewCommit", "Git: View Commit for Current Line", ""),
    ("git.open", "Git: Open Changes", ""),
    (source_control::merge::OPEN, "Git: Open Merge Editor", ""),
    (source_control::merge::KEEP, "Merge Editor: Keep File", ""),
    (
        source_control::merge::DELETE,
        "Merge Editor: Accept File Deletion",
        "",
    ),
    (
        source_control::merge::CURRENT_MODE,
        "Merge Editor: Use Current File Mode",
        "",
    ),
    (
        source_control::merge::INCOMING_MODE,
        "Merge Editor: Use Incoming File Mode",
        "",
    ),
    (
        source_control::merge::CURRENT,
        "Merge Conflict: Accept Current Change",
        "",
    ),
    (
        source_control::merge::INCOMING,
        "Merge Conflict: Accept Incoming Change",
        "",
    ),
    (
        source_control::merge::BOTH,
        "Merge Conflict: Accept Both Changes",
        "",
    ),
    (
        source_control::merge::NEXT,
        "Merge Conflict: Next Conflict",
        "",
    ),
    (
        source_control::merge::PREVIOUS,
        "Merge Conflict: Previous Conflict",
        "",
    ),
    (
        source_control::merge::NEXT_OPEN,
        "Merge Editor: Go to Next Unhandled Conflict",
        "",
    ),
    (
        source_control::merge::PREVIOUS_OPEN,
        "Merge Editor: Go to Previous Unhandled Conflict",
        "",
    ),
    (
        source_control::merge::TOGGLE_LEFT,
        "Merge Editor: Toggle Current Conflict from Left",
        "",
    ),
    (
        source_control::merge::TOGGLE_RIGHT,
        "Merge Editor: Toggle Current Conflict from Right",
        "",
    ),
    (
        source_control::merge::ALL_LEFT,
        "Merge Editor: Accept All Incoming Changes from Left",
        "",
    ),
    (
        source_control::merge::ALL_RIGHT,
        "Merge Editor: Accept All Current Changes from Right",
        "",
    ),
    (
        source_control::merge::ALL_COMBINED,
        "Merge Editor: Accept All Combination",
        "",
    ),
    (
        source_control::merge::RESET,
        "Merge Editor: Reset Result",
        "",
    ),
    (
        source_control::merge::COMPARE_LEFT,
        "Merge Editor: Compare Input 1 With Base",
        "",
    ),
    (
        source_control::merge::COMPARE_RIGHT,
        "Merge Editor: Compare Input 2 With Base",
        "",
    ),
    (
        source_control::merge::SWITCH,
        "Merge Editor: Toggle Between Merge Editor Inputs",
        "cmd-shift-t",
    ),
    (
        source_control::merge::MIXED,
        "Merge Editor: Mixed Layout",
        "",
    ),
    (
        source_control::merge::COLUMNS,
        "Merge Editor: Column Layout",
        "",
    ),
    (source_control::merge::BASE, "Merge Editor: Show Base", ""),
    (
        source_control::merge::BASE_TOP,
        "Merge Editor: Show Base Top",
        "",
    ),
    (
        source_control::merge::BASE_CENTER,
        "Merge Editor: Show Base Center",
        "",
    ),
    (
        source_control::merge::ALL_CHANGES,
        "Merge Editor: Show Non-Conflicting Changes",
        "",
    ),
    (
        source_control::merge::OPEN_BASE,
        "Merge Editor: Open Base File",
        "",
    ),
    (
        source_control::merge::OPEN_RESULT,
        "Merge Editor: Open File",
        "",
    ),
    (
        source_control::merge::ASK_AGAIN,
        "Merge Editor: Reset Choice for 'Close with Conflicts'",
        "",
    ),
    (
        source_control::merge::ACCEPT,
        "Merge Editor: Complete Merge…",
        "cmd-enter",
    ),
    (
        source_control::merge::ABORT,
        "Merge Editor: Discard Draft…",
        "",
    ),
    (
        "git.openStaged",
        "Git: Open Staged Changes of This File",
        "",
    ),
    ("git.viewStagedChanges", "Git: Open Staged Changes", ""),
    ("git.stage", "Git: Stage Changes", ""),
    ("git.stageFile", "Git: Stage Changes", ""),
    ("git.stageAll", "Git: Stage All Changes", ""),
    ("git.stageAllTracked", "Git: Stage All Tracked Changes", ""),
    (
        "git.stageAllUntracked",
        "Git: Stage All Untracked Changes",
        "",
    ),
    ("git.stageAllMerge", "Git: Stage All Merge Changes", ""),
    ("git.unstage", "Git: Unstage Changes", ""),
    ("git.unstageFile", "Git: Unstage Changes", ""),
    ("git.unstageAll", "Git: Unstage All Changes", ""),
    ("git.clean", "Git: Discard Changes", ""),
    ("git.cleanAll", "Git: Discard All Changes", ""),
    (
        "git.cleanAllTracked",
        "Git: Discard All Tracked Changes",
        "",
    ),
    (
        "git.cleanAllUntracked",
        "Git: Discard All Untracked Changes",
        "",
    ),
    ("git.commit", "Git: Commit", ""),
    ("git.commitAmend", "Git: Commit (Amend)", ""),
    ("git.commitSigned", "Git: Commit (Signed Off)", ""),
    ("git.commitStaged", "Git: Commit Staged", ""),
    ("git.commitEmpty", "Git: Commit Empty", ""),
    (
        "git.commitStagedSigned",
        "Git: Commit Staged (Signed Off)",
        "",
    ),
    ("git.commitStagedAmend", "Git: Commit Staged (Amend)", ""),
    ("git.commitAll", "Git: Commit All", ""),
    ("git.commitAllSigned", "Git: Commit All (Signed Off)", ""),
    ("git.commitAllAmend", "Git: Commit All (Amend)", ""),
    ("git.commitNoVerify", "Git: Commit (No Verify)", ""),
    (
        "git.commitStagedNoVerify",
        "Git: Commit Staged (No Verify)",
        "",
    ),
    (
        "git.commitEmptyNoVerify",
        "Git: Commit Empty (No Verify)",
        "",
    ),
    (
        "git.commitStagedSignedNoVerify",
        "Git: Commit Staged (Signed Off, No Verify)",
        "",
    ),
    (
        "git.commitAmendNoVerify",
        "Git: Commit (Amend, No Verify)",
        "",
    ),
    (
        "git.commitSignedNoVerify",
        "Git: Commit (Signed Off, No Verify)",
        "",
    ),
    (
        "git.commitStagedAmendNoVerify",
        "Git: Commit Staged (Amend, No Verify)",
        "",
    ),
    ("git.commitAllNoVerify", "Git: Commit All (No Verify)", ""),
    (
        "git.commitAllSignedNoVerify",
        "Git: Commit All (Signed Off, No Verify)",
        "",
    ),
    (
        "git.commitAllAmendNoVerify",
        "Git: Commit All (Amend, No Verify)",
        "",
    ),
    ("git.undoCommit", "Git: Undo Last Commit", ""),
    (
        "git.restoreCommitTemplate",
        "Git: Restore Commit Template",
        "",
    ),
    ("git.commitMessageAccept", "Git: Commit", ""),
    ("git.commitMessageDiscard", "Git: Cancel", ""),
    ("git.diff.stageHunk", "Git: Stage Block", ""),
    ("git.diff.stageSelection", "Git: Stage Selection", ""),
    ("git.stageChange", "Git: Stage Change", ""),
    ("git.unstageChange", "Git: Unstage Change", ""),
    ("git.revertChange", "Git: Revert Change", ""),
    (
        "git.stageSelectedRanges",
        "Git: Stage Selected Ranges",
        "cmd-k cmd-alt-s",
    ),
    (
        "git.unstageSelectedRanges",
        "Git: Unstage Selected Ranges",
        "cmd-k cmd-n",
    ),
    (
        "git.revertSelectedRanges",
        "Git: Revert Selected Ranges",
        "cmd-k cmd-r",
    ),
    (
        "git.selectNextChangedLine",
        "Git: Select Next Changed Line",
        "",
    ),
    (
        "git.selectPreviousChangedLine",
        "Git: Select Previous Changed Line",
        "",
    ),
    ("extensions", "View: Show Extensions", "cmd-shift-x"),
    (accounts::ACCOUNTS, "Accounts", ""),
    (accounts::MANAGE, "Manage", ""),
    (
        "sidebar",
        "View: Toggle Primary Side Bar Visibility",
        "cmd-b",
    ),
    ("secondary", "View: Toggle Secondary Side Bar", "cmd-alt-b"),
    (maximized::MAXIMIZE, "View: Maximize Secondary Side Bar", ""),
    (maximized::RESTORE, "View: Restore Secondary Side Bar", ""),
    (
        maximized::TOGGLE,
        "View: Toggle Maximized Secondary Side Bar",
        "",
    ),
    (
        scroll_lock::TOGGLE,
        "View: Toggle Locked Scrolling Across Editors",
        "",
    ),
    (
        scroll_lock::HOLD,
        "View: Hold Locked Scrolling Across Editors",
        "",
    ),
    (auxiliary::MOVE, "View: Move Editor into New Window", ""),
    (
        auxiliary::COPY,
        "View: Copy Editor into New Window",
        "cmd-k o",
    ),
    (
        auxiliary::MOVE_GROUP,
        "View: Move Editor Group into New Window",
        "",
    ),
    (
        auxiliary::COPY_GROUP,
        "View: Copy Editor Group into New Window",
        "",
    ),
    (
        auxiliary::RESTORE,
        "View: Restore Editors into Main Window",
        "",
    ),
    (auxiliary::EMPTY, "View: New Empty Editor Window", ""),
    (auxiliary::COMPACT, "View: Toggle Window Compact Mode", ""),
    (auxiliary::COMPACT_ON, "View: Turn On Compact Mode", ""),
    (auxiliary::COMPACT_OFF, "View: Turn Off Compact Mode", ""),
    (auxiliary::FOCUS, "View: Focus Detached Editor", ""),
    (auxiliary::RETURN, "View: Return Editor to Main Window", ""),
    (panel_position::TOP, "View: Move Panel To Top", ""),
    (panel_position::LEFT, "View: Move Panel Left", ""),
    (panel_position::RIGHT, "View: Move Panel Right", ""),
    (panel_position::BOTTOM, "View: Move Panel To Bottom", ""),
    (
        panel_position::RESET,
        "View: Reset Panel Position and Size",
        "",
    ),
    (
        "workbench.action.alignPanelLeft",
        "View: Set Panel Alignment to Left",
        "",
    ),
    (
        "workbench.action.alignPanelRight",
        "View: Set Panel Alignment to Right",
        "",
    ),
    (
        "workbench.action.alignPanelCenter",
        "View: Set Panel Alignment to Center",
        "",
    ),
    (
        "workbench.action.alignPanelJustify",
        "View: Set Panel Alignment to Justify",
        "",
    ),
    (arrangement::MAXIMIZE, "View: Toggle Maximized Panel", ""),
    (
        arrangement::TOGGLE_EDITOR,
        "View: Toggle Editor Area Visibility",
        "",
    ),
    (
        arrangement::TOGGLE_SIDE,
        "View: Toggle Primary Side Bar Position",
        "",
    ),
    (
        arrangement::SIDE_LEFT,
        "View: Move Primary Side Bar Left",
        "",
    ),
    (
        arrangement::SIDE_RIGHT,
        "View: Move Primary Side Bar Right",
        "",
    ),
    (
        arrangement::TOGGLE_ACTIVITY,
        "View: Toggle Activity Bar Visibility",
        "",
    ),
    (cards::DEFAULT, "Default", ""),
    (cards::COMPACT, "Compact", ""),
    (
        "workbench.action.activityBarLocation.default",
        "View: Move Activity Bar to Side",
        "",
    ),
    (
        "workbench.action.activityBarLocation.top",
        "View: Move Activity Bar to Top",
        "",
    ),
    (
        "workbench.action.activityBarLocation.bottom",
        "View: Move Activity Bar to Bottom",
        "",
    ),
    (
        "workbench.action.activityBarLocation.hide",
        "View: Hide Activity Bar",
        "",
    ),
    (
        arrangement::TOGGLE_STATUS,
        "View: Toggle Status Bar Visibility",
        "",
    ),
    (arrangement::CUSTOMIZE, "View: Customize Layout…", ""),
    (arrangement::named::SWITCH, "View: Switch Layout...", ""),
    (
        arrangement::named::RESET,
        "View: Switch to Default Layout",
        "",
    ),
    (arrangement::named::NEW, "View: New Layout...", ""),
    (arrangement::named::SAVE, "View: Save Layout", ""),
    (arrangement::named::RENAME, "View: Rename Layout...", ""),
    (arrangement::named::DELETE, "View: Delete Layout...", ""),
    (view_locations::MOVE, "View: Move View", ""),
    (view_locations::FOCUSED, "View: Move Focused View", ""),
    (view_locations::RESET, "View: Reset View Locations", ""),
    (toolbars::RESET, "View: Reset All Menus", ""),
    (
        view_locations::RESET_FOCUSED,
        "View: Reset Focused View Location",
        "",
    ),
    (
        view_locations::PANEL_TO_SECONDARY,
        "View: Move Panel Views To Secondary Side Bar",
        "",
    ),
    (
        view_locations::SECONDARY_TO_PANEL,
        "View: Move Secondary Side Bar Views To Panel",
        "",
    ),
    (view_locations::MOVE_UP, "Move View Up", "cmd-k up"),
    (view_locations::MOVE_DOWN, "Move View Down", "cmd-k down"),
    (view_locations::MOVE_LEFT, "Move View Left", "cmd-k left"),
    (view_locations::MOVE_RIGHT, "Move View Right", "cmd-k right"),
    ("explorer.file", "Explorer: New File…", ""),
    ("explorer.folder", "Explorer: New Folder…", ""),
    ("explorer.cut", "Explorer: Cut", ""),
    ("explorer.copy", "Explorer: Copy", ""),
    ("explorer.paste", "Explorer: Paste…", ""),
    ("explorer.selectAll", "Explorer: Select All", ""),
    ("explorer.rename", "Explorer: Rename…", ""),
    (
        "explorer.trash",
        if cfg!(windows) {
            "Explorer: Move to Recycle Bin"
        } else {
            "Explorer: Move to Trash"
        },
        "",
    ),
    ("explorer.collapse", "Explorer: Collapse Folders", ""),
    ("explorer.download", "Explorer: Download…", ""),
    ("refresh", "File: Refresh Explorer", ""),
    ("explorer.delete", "Explorer: Delete Permanently", ""),
    ("explorer.cancelCut", "Explorer: Cancel Cut", ""),
    (
        "previousCompressedFolder",
        "Explorer: Previous Compact Folder",
        "",
    ),
    ("nextCompressedFolder", "Explorer: Next Compact Folder", ""),
    (
        "firstCompressedFolder",
        "Explorer: First Compact Folder",
        "",
    ),
    ("lastCompressedFolder", "Explorer: Last Compact Folder", ""),
    (
        file_commands::COPY_PATH,
        "File: Copy Path of Active File",
        file_commands::COPY_PATH_KEY,
    ),
    (
        file_commands::COPY_RELATIVE,
        "File: Copy Relative Path of Active File",
        file_commands::COPY_RELATIVE_KEY,
    ),
    (
        file_commands::COPY_ACTIVE,
        "File: Copy Path of Active File",
        "cmd-k p",
    ),
    (
        file_commands::REVEAL,
        file_commands::REVEAL_COMMAND,
        file_commands::REVEAL_KEY,
    ),
    (
        file_commands::REVEAL_ACTIVE,
        file_commands::REVEAL_COMMAND,
        "cmd-k r",
    ),
    (file_commands::SHOW, "File: Reveal in Explorer View", ""),
    (
        file_commands::SHOW_ACTIVE,
        "File: Reveal Active File in Explorer View",
        "",
    ),
    (file_commands::FOCUS, "File: Focus on Files Explorer", ""),
    (file_commands::SELECT, "File: Select for Compare", ""),
    (file_commands::COMPARE, "File: Compare with Selected", ""),
    (file_commands::COMPARE_BOTH, "File: Compare Selected", ""),
    (
        comparing::UNTITLED,
        "File: Compare New Untitled Text Files",
        "",
    ),
    (
        file_commands::COMPARE_WITH,
        "File: Compare Active File With…",
        "",
    ),
    (
        file_commands::SHELL,
        "File: Open in Integrated Terminal",
        "",
    ),
    (
        file_commands::TERMINAL,
        "File: Open in External Terminal",
        "",
    ),
    (
        file_commands::CONSOLE,
        "Terminal: Open New External Terminal",
        file_commands::CONSOLE_KEY,
    ),
    (file_commands::FIND, "Search: Find in Folder…", ""),
    (
        file_commands::NEW_WINDOW,
        "File: Open Active Editor in New Empty Workspace",
        "",
    ),
    (file_commands::OPEN_WITH, "File: Open With…", ""),
    (file_commands::TO_SIDE, "File: Open to the Side", ""),
    (media::carousel::OPEN, "File: Open in Images Preview", ""),
    (file_commands::OPEN_FOCUS, "File: Open and Focus Editor", ""),
    (
        file_commands::OPEN_KEEP,
        "File: Open and Stay in Explorer",
        "",
    ),
    (
        open_editors::FOCUS,
        "File: Focus on Open Editors View",
        "cmd-k e",
    ),
    (
        "workbench.explorer.openEditorsView.toggleVisibility",
        "View: Toggle Open Editors View",
        "",
    ),
    (outline::FOCUS, "View: Focus on Outline View", ""),
    ("outline.toggleVisibility", "View: Toggle Outline View", ""),
    (outline::COLLAPSE, "Outline: Collapse All", ""),
    (outline::EXPAND, "Outline: Expand All", ""),
    (outline::FOLLOW, "Outline: Follow Cursor", ""),
    (outline::FILTER, "Outline: Filter on Type", ""),
    (outline::BY_POSITION, "Outline: Sort By Position", ""),
    (outline::BY_NAME, "Outline: Sort By Name", ""),
    (outline::BY_CATEGORY, "Outline: Sort By Category", ""),
    (tree_find::FIND, "List: Find", ""),
    (tree_find::CLOSE, "List: Close Find", ""),
    (tree_find::MODE, "List: Toggle Find Mode", ""),
    (tree_find::MATCH, "List: Toggle Find Match Type", ""),
    (tree_find::TYPE, "List: Trigger Type Navigation", ""),
    ("list.focusDown", "List: Focus Down", ""),
    ("list.focusUp", "List: Focus Up", ""),
    ("list.focusPageDown", "List: Focus Page Down", ""),
    ("list.focusPageUp", "List: Focus Page Up", ""),
    ("list.focusFirst", "List: Focus First", ""),
    ("list.focusLast", "List: Focus Last", ""),
    ("list.focusAnyDown", "List: Focus Any Down", ""),
    ("list.focusAnyUp", "List: Focus Any Up", ""),
    ("list.focusAnyFirst", "List: Focus Any First", ""),
    ("list.focusAnyLast", "List: Focus Any Last", ""),
    ("list.focusParent", "List: Focus Parent", ""),
    (
        "list.expandSelectionDown",
        "List: Expand Selection Down",
        "",
    ),
    ("list.expandSelectionUp", "List: Expand Selection Up", ""),
    ("list.collapse", "List: Collapse", ""),
    ("list.expand", "List: Expand", ""),
    ("list.toggleExpand", "List: Toggle Expand", ""),
    ("list.collapseAll", "List: Collapse All", ""),
    ("list.collapseAllToFocus", "List: Collapse All To Focus", ""),
    ("list.select", "List: Select", ""),
    (
        "list.selectAndPreserveFocus",
        "List: Select And Preserve Focus",
        "",
    ),
    ("list.selectAll", "List: Select All", ""),
    ("list.toggleSelection", "List: Toggle Selection", ""),
    ("list.clear", "List: Clear", ""),
    ("list.scrollUp", "List: Scroll Up", ""),
    ("list.scrollDown", "List: Scroll Down", ""),
    (list_extras::LEFT, "List: Scroll Left", ""),
    (list_extras::RIGHT, "List: Scroll Right", ""),
    (list_extras::HOVER, "List: Show Hover", ""),
    (list_extras::HOVER_ANY, "Show Hover", ""),
    (problems::columns::RESIZE, "List: Resize Column", ""),
    (
        settings::preferred::DROP_ACTION,
        "Configure Preferred Drop Action...",
        "",
    ),
    (
        settings::preferred::PASTE_ACTION,
        "Configure Preferred Paste Action...",
        "",
    ),
    (tree_pins::COLLAPSE, "List: Collapse Sticky Row", ""),
    (tree_pins::SELECT, "List: Select Sticky Row", ""),
    (tree_pins::EXPAND, "List: Go to Sticky Row", ""),
    (tree_pins::TOGGLE, "View: Toggle Tree Sticky Scroll", ""),
    ("files.openTimeline", "Timeline: Show Active File", ""),
    (
        "timeline.showWorkspaceTimeline",
        "Timeline: Show Workspace",
        "",
    ),
    ("timeline.refresh", "Timeline: Refresh", ""),
    ("timeline.focus", "View: Focus on Timeline", ""),
    (
        "timeline.toggleVisibility",
        "View: Toggle Timeline View",
        "",
    ),
    (
        "timeline.toggleFollowActiveEditor",
        "Timeline: Toggle Pin",
        "",
    ),
    (timeline::COMPARE, "Timeline: Compare Selected", ""),
    (problems::VIEW, "View: Show Problems", "cmd-shift-m"),
    (
        problems::FOCUS,
        "View: Focus Problems (Errors, Warnings, Infos)",
        "",
    ),
    (problems::FILTER, "Problems: Focus Filter", ""),
    (problems::RESET, "Problems: Clear All Filters", ""),
    (problems::ERRORS, "Problems: Toggle Errors", ""),
    (problems::WARNINGS, "Problems: Toggle Warnings", ""),
    (problems::INFO, "Problems: Toggle Infos", ""),
    (problems::ACTIVE, "Problems: Toggle Active File Only", ""),
    (problems::EXCLUDED, "Problems: Toggle Excluded Files", ""),
    (problems::TREE, "Problems: View as Tree", ""),
    (problems::TABLE, "Problems: View as Table", ""),
    (
        problems::ALL_LINES,
        "Problems: Show message in multiple lines",
        "",
    ),
    (view::tab_strip::KEEP, "View: Enable Preview Editors", ""),
    (
        problems::ONE_LINE,
        "Problems: Show message in single line",
        "",
    ),
    (problems::COLLAPSE, "Problems: Collapse All", ""),
    (problems::EXPAND, "Problems: Expand All", ""),
    (
        problems::NEXT,
        "Go to Next Problem in Files (Error, Warning, Info)",
        "f8",
    ),
    (
        problems::PREVIOUS,
        "Go to Previous Problem in Files (Error, Warning, Info)",
        "shift-f8",
    ),
    (
        problems::NEXT_HERE,
        "Go to Next Problem (Error, Warning, Info)",
        "alt-f8",
    ),
    (
        problems::PREVIOUS_HERE,
        "Go to Previous Problem (Error, Warning, Info)",
        "shift-alt-f8",
    ),
    (problems::FIX, "Problems: Quick Fix Selected Problem…", ""),
    (
        problems::TOGGLE,
        "View: Toggle Problems (Errors, Warnings, Infos)",
        "",
    ),
    (
        problems::FROM_FILTER,
        "Problems: Focus Problems From Filter",
        "",
    ),
    (problems::CLEAR, "Problems: Clear Filter Text", ""),
    (problems::OPEN, "Problems: Open Problem", ""),
    (problems::SIDE, "Problems: Open Problem to the Side", ""),
    (problems::COPY, "Problems: Copy", ""),
    (problems::COPY_MESSAGE, "Problems: Copy Message", ""),
    (
        problems::COPY_RELATED,
        "Problems: Copy Message of Related Information",
        "",
    ),
    (refactor::APPLY, "Refactor Preview: Apply Refactoring", ""),
    (
        refactor::DISCARD,
        "Refactor Preview: Discard Refactoring",
        "",
    ),
    (refactor::TOGGLE, "Refactor Preview: Toggle Change", ""),
    (
        refactor::BY_FILE,
        "Refactor Preview: Group Changes By File",
        "",
    ),
    (
        refactor::BY_TYPE,
        "Refactor Preview: Group Changes By Type",
        "",
    ),
    (refactor::GROUPING, "Refactor Preview: Toggle Grouping", ""),
    (refactor::FOCUS, "View: Focus on Refactor Preview View", ""),
    ("workbench.panel.comments", "View: Show Comments", ""),
    (
        "workbench.action.addComment",
        "Comments: Add Comment on Current Selection",
        "",
    ),
    (
        "workbench.action.focusCommentOnCurrentLine",
        "Comments: Focus Comment on Current Line",
        "",
    ),
    (
        "editor.action.nextCommentThreadAction",
        "Comments: Go to Next Comment Thread",
        "",
    ),
    (
        comment_threads::NEXT_COMMENTED,
        "Comments: Go to Next Commented Range",
        "",
    ),
    (
        comment_threads::PREVIOUS_COMMENTED,
        "Comments: Go to Previous Commented Range",
        "",
    ),
    (
        comment_threads::NEXT_RANGE,
        "Comments: Go to Next Commenting Range",
        "",
    ),
    (
        comment_threads::PREVIOUS_RANGE,
        "Comments: Go to Previous Commenting Range",
        "",
    ),
    (
        "editor.action.previousCommentThreadAction",
        "Comments: Go to Previous Comment Thread",
        "",
    ),
    (
        comment_threads::TOGGLE,
        "Comments: Toggle Editor Commenting",
        "",
    ),
    (
        comment_threads::COLLAPSE_ALL,
        "Comments: Collapse All Comments",
        "",
    ),
    (
        comment_threads::COLLAPSE_VISIBLE,
        "Comments: Collapse Visible Comments",
        if cfg!(target_os = "windows") {
            "alt-backspace"
        } else {
            "cmd-escape"
        },
    ),
    (
        comment_threads::EXPAND_ALL,
        "Comments: Expand All Comments",
        "",
    ),
    (
        comment_threads::EXPAND_UNRESOLVED,
        "Comments: Expand Unresolved Comments",
        "",
    ),
    (
        comment_threads::FILTER,
        "Comments: Focus Comments Filter",
        "",
    ),
    (comment_threads::UNRESOLVED, "Comments: Show Unresolved", ""),
    (comment_threads::RESOLVED, "Comments: Show Resolved", ""),
    (
        comment_threads::BY_PLACE,
        "Comments: Sort by Position in File",
        "",
    ),
    (
        comment_threads::BY_TIME,
        "Comments: Sort by Updated Time",
        "",
    ),
    (
        comment_threads::COLLAPSE,
        "Comments: Collapse All Files",
        "",
    ),
    (comment_threads::EXPAND, "Comments: Expand All Files", ""),
    (comment_threads::REPLY, "Comments: Reply", ""),
    (
        "output",
        "View: Toggle Output",
        if cfg!(target_os = "linux") {
            "ctrl-k ctrl-h"
        } else {
            "cmd-shift-u"
        },
    ),
    (
        "workbench.action.showOutputChannels",
        "Output: Show Output Channels…",
        "",
    ),
    (
        "workbench.output.action.clearOutput",
        "Output: Clear Output",
        "",
    ),
    ("output.level", "Output: Set Log Level…", ""),
    ("output.lock", "Output: Toggle Auto Scrolling", ""),
    (output::FOCUS, "Output: Focus on Output View", ""),
    (output::EDITOR, "Output: Open Output in Editor", ""),
    (output::WINDOW, "Output: Open Output in New Window", ""),
    (output::SAVE, "Output: Save Output As…", ""),
    (output::ADD, "Output: Add Compound Log…", ""),
    (output::REMOVE, "Output: Remove Output…", ""),
    (output::THIS_DEFAULT, "Output: Set Log Level As Default", ""),
    (output::CLEAR, "Output: Clear Filter Text", ""),
    (output::SWITCH, "Output: Switch Output", ""),
    (output::TOGGLES[0], "Output: Toggle Trace", ""),
    (output::TOGGLES[1], "Output: Toggle Debug", ""),
    (output::TOGGLES[2], "Output: Toggle Info", ""),
    (output::TOGGLES[3], "Output: Toggle Warnings", ""),
    (output::TOGGLES[4], "Output: Toggle Errors", ""),
    (output::SHOW, "Developer: Show Logs…", ""),
    (output::OPEN, "Developer: Open Log…", ""),
    (output::EXPORT, "Developer: Export Logs…", ""),
    (output::IMPORT, "Developer: Import Log…", ""),
    (output::LEVEL, "Developer: Set Log Level…", ""),
    (output::DEFAULT, "Developer: Set Default Log Level", ""),
    (output::FOLDER, "Developer: Open Logs Folder", ""),
    (
        output::EXTENSIONS,
        "Developer: Open Extension Logs Folder",
        "",
    ),
    (
        output::SESSION,
        "Developer: Open Window Log File (Session)…",
        "",
    ),
    (tasks::MANAGE, "Tasks: Manage Automatic Tasks", ""),
    (tasks::CONFIGURE, "Tasks: Configure Task", ""),
    (
        tasks::DEFAULT_BUILD,
        "Tasks: Configure Default Build Task",
        "",
    ),
    (
        tasks::DEFAULT_TEST,
        "Tasks: Configure Default Test Task",
        "",
    ),
    ("runTask", "Tasks: Run Task", ""),
    ("rerunTask", "Tasks: Rerun Last Task", ""),
    ("restartTask", "Tasks: Restart Running Task", ""),
    ("buildTask", "Tasks: Run Build Task", "cmd-shift-b"),
    ("testTask", "Tasks: Run Test Task", ""),
    ("cleanTask", "Tasks: Run Clean Task", ""),
    ("rebuildTask", "Tasks: Run Rebuild Task", ""),
    (tasks::RERUN, "Tasks: Rerun Task of Active Terminal", ""),
    (tasks::LOG, "Tasks: Show Task Log", ""),
    (tasks::USER, "Tasks: Open User Tasks", ""),
    (tasks::WORKSPACE, "Tasks: Open Workspace Tasks", ""),
    ("stopTask", "Tasks: Terminate Task", ""),
    ("showTasks", "Tasks: Show Task Output", ""),
    ("switchTask", "Tasks: Select Task Output", ""),
    ("runningTasks", "Tasks: Show Running Tasks", ""),
    ("stopTasks", "Tasks: Terminate All Tasks", ""),
    ("restartTasks", "Tasks: Restart All Running Tasks", ""),
    (
        "terminalNew",
        "Terminal: Create New Terminal",
        "ctrl-shift-\u{60}",
    ),
    (
        "terminalProfile",
        "Terminal: Create New Terminal (With Profile)",
        "",
    ),
    (
        terminals::editor::NEW,
        "Terminal: Create New Terminal in Editor Area",
        "",
    ),
    (
        terminals::editor::SIDE,
        "Terminal: Create New Terminal in Editor Area to the Side",
        "",
    ),
    (
        terminals::editor::TO_EDITOR,
        "Terminal: Move Terminal into Editor Area",
        "",
    ),
    (
        terminals::editor::TO_PANEL,
        "Terminal: Move Terminal into Panel",
        "",
    ),
    (
        terminals::editor::KILL,
        "Terminal: Kill the Active Terminal Editor",
        "",
    ),
    (
        auxiliary::NEW_TERMINAL,
        "Terminal: New Terminal Window",
        "ctrl-alt-shift-\u{60}",
    ),
    (
        auxiliary::MOVE_TERMINAL,
        "Terminal: Move Terminal into New Window",
        "",
    ),
    (
        terminals::profiles::SELECT,
        "Terminal: Select Default Profile",
        "",
    ),
    (
        "workbench.action.terminal.split",
        "Terminal: Split Terminal",
        "",
    ),
    (
        "workbench.action.terminal.unsplit",
        "Terminal: Unsplit Terminal",
        "",
    ),
    (
        "workbench.action.terminal.focusNextPane",
        "Terminal: Focus Next Terminal in Terminal Group",
        "",
    ),
    (
        "workbench.action.terminal.focusPreviousPane",
        "Terminal: Focus Previous Terminal in Terminal Group",
        "",
    ),
    (
        "workbench.action.terminal.kill",
        "Terminal: Kill the Active Terminal",
        "",
    ),
    (
        "workbench.action.terminal.triggerSuggest",
        "Terminal: Trigger Suggest",
        "",
    ),
    (
        "workbench.action.terminal.selectPrevSuggestion",
        "Terminal: Select the Previous Suggestion",
        "",
    ),
    (
        "workbench.action.terminal.selectPrevPageSuggestion",
        "Terminal: Select the Previous Page Suggestion",
        "",
    ),
    (
        "workbench.action.terminal.selectNextSuggestion",
        "Terminal: Select the Next Suggestion",
        "",
    ),
    (
        "workbench.action.terminal.selectNextPageSuggestion",
        "Terminal: Select the Next Page Suggestion",
        "",
    ),
    (
        "workbench.action.terminal.acceptSelectedSuggestion",
        "Terminal: Insert",
        "",
    ),
    (
        "workbench.action.terminal.acceptSelectedSuggestionEnter",
        "Terminal: Accept Selected Suggestion (Enter)",
        "",
    ),
    (
        "workbench.action.terminal.hideSuggestWidget",
        "Terminal: Hide Suggest Widget",
        "",
    ),
    (
        "workbench.action.terminal.hideSuggestWidgetAndNavigateHistory",
        "Terminal: Hide Suggest Widget and Navigate History",
        "",
    ),
    (
        "workbench.action.terminal.suggestToggleDetails",
        "Terminal: Suggest Toggle Details",
        "",
    ),
    (
        "workbench.action.terminal.suggestToggleDetailsFocus",
        "Terminal: Suggest Toggle Suggestion Focus",
        "",
    ),
    (
        terminals::suggest::EXPLAIN,
        "Terminal: Suggest Toggle Explain Modes",
        "",
    ),
    (
        "workbench.action.terminal.focusHover",
        "Terminal: Focus Hover",
        "",
    ),
    (
        "workbench.action.terminal.pastePwsh",
        "Terminal: Paste into PowerShell",
        "",
    ),
    (
        "workbench.action.terminal.writeDataToTerminal",
        "Developer: Write Data to Terminal",
        "",
    ),
    (
        "workbench.action.terminal.resetSuggestWidgetSize",
        "Terminal: Reset Suggest Widget Size",
        "",
    ),
    (
        "workbench.action.terminal.changeSelectionModeNever",
        "Terminal: Selection Mode: None",
        "",
    ),
    (
        "workbench.action.terminal.changeSelectionModePartial",
        "Terminal: Selection Mode: Partial (Tab)",
        "",
    ),
    (
        "workbench.action.terminal.changeSelectionModeAlways",
        "Terminal: Selection Mode: Always (Tab or Enter)",
        "",
    ),
    (
        "workbench.action.terminal.doNotShowSuggestOnType",
        "Terminal: Don't Show IntelliSense unless Triggered Explicitly",
        "",
    ),
    (
        "workbench.action.terminal.showSuggestOnType",
        "Terminal: Show IntelliSense while Typing",
        "",
    ),
    (
        "workbench.action.terminal.suggestLearnMore",
        "Terminal: Learn More",
        "",
    ),
    (
        "workbench.action.terminal.configureSuggestSettings",
        "Terminal: Configure",
        "",
    ),
    (
        "workbench.action.terminal.showQuickFixes",
        "Terminal: Show Terminal Quick Fixes",
        "",
    ),
    (
        "workbench.action.terminal.focusFind",
        "Terminal: Focus Find",
        "",
    ),
    (
        "workbench.action.terminal.findNext",
        "Terminal: Find Next",
        "",
    ),
    (
        "workbench.action.terminal.findPrevious",
        "Terminal: Find Previous",
        "",
    ),
    (
        "workbench.action.terminal.hideFind",
        "Terminal: Hide Find",
        "",
    ),
    (
        "workbench.action.terminal.toggleStickyScroll",
        "Terminal: Toggle Sticky Scroll",
        "",
    ),
    (
        "workbench.action.terminal.openDetectedLink",
        "Terminal: Open Detected Link...",
        "",
    ),
    (
        "workbench.action.terminal.openUrlLink",
        "Terminal: Open Last URL Link",
        "",
    ),
    (
        "workbench.action.terminal.openFileLink",
        "Terminal: Open Last Local File Link",
        "",
    ),
    (
        "workbench.action.terminal.toggleFindCaseSensitive",
        "Terminal: Toggle Find Case Sensitive",
        "",
    ),
    (
        "workbench.action.terminal.toggleFindWholeWord",
        "Terminal: Toggle Find Whole Word",
        "",
    ),
    (
        "workbench.action.terminal.toggleFindRegex",
        "Terminal: Toggle Find Regular Expression",
        "",
    ),
    (
        "workbench.action.terminal.focus",
        "Terminal: Focus Terminal",
        "",
    ),
    (
        "workbench.action.terminal.focusNext",
        "Terminal: Focus Next Terminal Group",
        "",
    ),
    (
        "workbench.action.terminal.focusPrevious",
        "Terminal: Focus Previous Terminal Group",
        "",
    ),
    (
        "workbench.action.terminal.focusAtIndex1",
        "Terminal: Focus Terminal 1",
        "",
    ),
    (
        "workbench.action.terminal.focusAtIndex2",
        "Terminal: Focus Terminal 2",
        "",
    ),
    (
        "workbench.action.terminal.focusAtIndex3",
        "Terminal: Focus Terminal 3",
        "",
    ),
    (
        "workbench.action.terminal.focusAtIndex4",
        "Terminal: Focus Terminal 4",
        "",
    ),
    (
        "workbench.action.terminal.focusAtIndex5",
        "Terminal: Focus Terminal 5",
        "",
    ),
    (
        "workbench.action.terminal.focusAtIndex6",
        "Terminal: Focus Terminal 6",
        "",
    ),
    (
        "workbench.action.terminal.focusAtIndex7",
        "Terminal: Focus Terminal 7",
        "",
    ),
    (
        "workbench.action.terminal.focusAtIndex8",
        "Terminal: Focus Terminal 8",
        "",
    ),
    (
        "workbench.action.terminal.focusAtIndex9",
        "Terminal: Focus Terminal 9",
        "",
    ),
    (
        "workbench.action.terminal.resizePaneLeft",
        "Terminal: Resize Terminal Left",
        "",
    ),
    (
        "workbench.action.terminal.resizePaneRight",
        "Terminal: Resize Terminal Right",
        "",
    ),
    (
        "workbench.action.terminal.resizePaneUp",
        "Terminal: Resize Terminal Up",
        "",
    ),
    (
        "workbench.action.terminal.resizePaneDown",
        "Terminal: Resize Terminal Down",
        "",
    ),
    (
        "workbench.action.terminal.killAll",
        "Terminal: Kill All Terminals",
        "",
    ),
    (
        "workbench.action.terminal.relaunch",
        "Terminal: Relaunch Active Terminal",
        "",
    ),
    (
        "workbench.action.terminal.showEnvironmentContributions",
        "Terminal: Show Environment Contributions",
        "",
    ),
    (
        "workbench.action.terminal.newWithCwd",
        "Terminal: Create New Terminal Starting in a Custom Working Directory",
        "",
    ),
    (
        terminals::profiles::local::NEW,
        "Terminal: Create New Integrated Terminal (Local)",
        "",
    ),
    (
        "workbench.action.terminal.newInActiveWorkspace",
        "Terminal: Create New Terminal (In Active Workspace)",
        "",
    ),
    (
        "workbench.action.terminal.splitInActiveWorkspace",
        "Terminal: Split Terminal (In Active Workspace)",
        "",
    ),
    (
        "workbench.action.terminal.join",
        "Terminal: Join Terminals...",
        "",
    ),
    (
        "workbench.action.terminal.rename",
        "Terminal: Rename...",
        "",
    ),
    (
        "workbench.action.terminal.changeIcon",
        "Terminal: Change Icon...",
        "",
    ),
    (
        "workbench.action.terminal.changeColor",
        "Terminal: Change Color...",
        "",
    ),
    (
        "workbench.action.terminal.focusTabs",
        "Terminal: Focus Terminal Tabs View",
        "",
    ),
    (
        "workbench.action.terminal.renameWithArg",
        "Terminal: Rename the Currently Active Terminal",
        "",
    ),
    (
        "workbench.action.terminal.openSettings",
        "Terminal: Configure Terminal Settings",
        "",
    ),
    (
        "workbench.action.terminal.sendSequence",
        "Terminal: Send Sequence",
        "",
    ),
    (
        "workbench.action.terminal.setDimensions",
        "Terminal: Set Fixed Dimensions",
        "",
    ),
    (
        "workbench.action.terminal.sizeToContentWidth",
        "Terminal: Toggle Size to Content Width",
        "",
    ),
    (
        "workbench.action.terminal.copySelectionAsHtml",
        "Terminal: Copy Selection as HTML",
        "",
    ),
    (
        "workbench.action.terminal.sendSignal",
        "Terminal: Send Signal",
        "",
    ),
    (
        "workbench.action.terminal.detachSession",
        "Terminal: Detach Session",
        "",
    ),
    (
        "workbench.action.terminal.attachToSession",
        "Terminal: Attach to Session",
        "",
    ),
    (
        "workbench.action.terminal.recordSession",
        "Developer: Record Terminal Session",
        "",
    ),
    (
        "workbench.action.terminal.switchTerminal",
        "Terminal: Switch Terminal",
        "",
    ),
    (
        "workbench.action.terminal.splitActiveTab",
        "Terminal: Split Terminal",
        "",
    ),
    (
        "workbench.action.terminal.killActiveTab",
        "Terminal: Kill Terminal",
        "",
    ),
    (
        "workbench.action.terminal.joinActiveTab",
        "Terminal: Join Terminals",
        "",
    ),
    (
        "workbench.action.terminal.renameActiveTab",
        "Terminal: Rename...",
        "",
    ),
    (
        "workbench.action.terminal.changeIconActiveTab",
        "Terminal: Change Icon...",
        "",
    ),
    (
        "workbench.action.terminal.changeColorActiveTab",
        "Terminal: Change Color...",
        "",
    ),
    (
        "workbench.action.terminal.sizeToContentWidthActiveTab",
        "Terminal: Toggle Size to Content Width",
        "",
    ),
    (
        "workbench.action.terminal.runSelectedText",
        "Terminal: Run Selected Text In Active Terminal",
        "",
    ),
    (
        "workbench.action.terminal.runActiveFile",
        "Terminal: Run Active File In Active Terminal",
        "",
    ),
    (
        "workbench.action.terminal.runRecentCommand",
        "Terminal: Run Recent Command...",
        "",
    ),
    (
        "workbench.action.terminal.goToRecentDirectory",
        "Terminal: Go to Recent Directory...",
        "",
    ),
    (
        "workbench.action.terminal.clearPreviousSessionHistory",
        "Terminal: Clear Previous Session History",
        "",
    ),
    (
        "workbench.action.terminal.copyLastCommand",
        "Terminal: Copy Last Command",
        "",
    ),
    (
        "workbench.action.terminal.copyLastCommandOutput",
        "Terminal: Copy Last Command Output",
        "",
    ),
    (
        "workbench.action.terminal.copyLastCommandAndLastCommandOutput",
        "Terminal: Copy Last Command and Output",
        "",
    ),
    (
        "workbench.action.terminal.copySelection",
        "Terminal: Copy Selection",
        "",
    ),
    (
        "workbench.action.terminal.copyAndClearSelection",
        "Terminal: Copy and Clear Selection",
        "",
    ),
    (
        "workbench.action.terminal.paste",
        "Terminal: Paste into Active Terminal",
        "",
    ),
    (
        "workbench.action.terminal.pasteSelection",
        "Terminal: Paste Selection into Active Terminal",
        "",
    ),
    (
        "workbench.action.terminal.searchWorkspace",
        "Terminal: Search Workspace",
        "",
    ),
    (
        "workbench.action.terminal.selectAll",
        "Terminal: Select All",
        "",
    ),
    (
        "workbench.action.terminal.clearSelection",
        "Terminal: Clear Selection",
        "",
    ),
    ("workbench.action.terminal.clear", "Terminal: Clear", ""),
    (
        "workbench.action.terminal.scrollUp",
        "Terminal: Scroll Up (Line)",
        "",
    ),
    (
        "workbench.action.terminal.scrollDown",
        "Terminal: Scroll Down (Line)",
        "",
    ),
    (
        "workbench.action.terminal.scrollUpPage",
        "Terminal: Scroll Up (Page)",
        "",
    ),
    (
        "workbench.action.terminal.scrollDownPage",
        "Terminal: Scroll Down (Page)",
        "",
    ),
    (
        "workbench.action.terminal.scrollToTop",
        "Terminal: Scroll to Top",
        "",
    ),
    (
        "workbench.action.terminal.scrollToBottom",
        "Terminal: Scroll to Bottom",
        "",
    ),
    (
        "workbench.action.terminal.scrollToPreviousCommand",
        "Terminal: Scroll to Previous Command",
        "",
    ),
    (
        "workbench.action.terminal.scrollToNextCommand",
        "Terminal: Scroll to Next Command",
        "",
    ),
    (
        "workbench.action.terminal.selectToPreviousCommand",
        "Terminal: Select to Previous Command",
        "",
    ),
    (
        "workbench.action.terminal.selectToNextCommand",
        "Terminal: Select to Next Command",
        "",
    ),
    (
        "workbench.action.terminal.selectToPreviousLine",
        "Terminal: Select to Previous Line",
        "",
    ),
    (
        "workbench.action.terminal.selectToNextLine",
        "Terminal: Select to Next Line",
        "",
    ),
    (
        "workbench.action.terminal.deleteWordLeft",
        "Terminal: Delete Word Left",
        "",
    ),
    (
        "workbench.action.terminal.deleteWordRight",
        "Terminal: Delete Word Right",
        "",
    ),
    (
        "workbench.action.terminal.deleteToLineStart",
        "Terminal: Delete To Line Start",
        "",
    ),
    (
        "workbench.action.terminal.moveToLineStart",
        "Terminal: Move To Line Start",
        "",
    ),
    (
        "workbench.action.terminal.moveToLineEnd",
        "Terminal: Move To Line End",
        "",
    ),
    (terminals::ZOOM_IN, "Terminal: Increase Font Size", ""),
    (terminals::ZOOM_OUT, "Terminal: Decrease Font Size", ""),
    (terminals::ZOOM_RESET, "Terminal: Reset Font Size", ""),
    ("terminal", "View: Toggle Terminal", "ctrl-\u{60}"),
    ("panel", "View: Toggle Panel", "cmd-j"),
    (
        "workbench.action.editorLayoutSingle",
        "View: Single Column Editor Layout",
        "",
    ),
    (
        "workbench.action.editorLayoutTwoColumns",
        "View: Two Columns Editor Layout",
        "",
    ),
    (
        "workbench.action.editorLayoutThreeColumns",
        "View: Three Columns Editor Layout",
        "",
    ),
    (
        "workbench.action.editorLayoutTwoRows",
        "View: Two Rows Editor Layout",
        "",
    ),
    (
        "workbench.action.editorLayoutThreeRows",
        "View: Three Rows Editor Layout",
        "",
    ),
    (
        "workbench.action.editorLayoutTwoByTwoGrid",
        "View: Grid Editor Layout (2x2)",
        "",
    ),
    (
        "workbench.action.editorLayoutTwoRowsRight",
        "View: Two Rows Right Editor Layout",
        "",
    ),
    (
        "workbench.action.editorLayoutTwoColumnsBottom",
        "View: Two Columns Bottom Editor Layout",
        "",
    ),
    (
        group_sizing::MAXIMIZE,
        "View: Toggle Maximize Editor Group",
        "cmd-k cmd-m",
    ),
    (
        group_sizing::MAXIMIZE_HIDE,
        "View: Maximize Editor Group and Hide Side Bars",
        "",
    ),
    (group_sizing::EXPAND, "View: Expand Editor Group", ""),
    (
        group_sizing::EXPAND_HIDE,
        "View: Expand Editor Group and Hide Side Bars",
        "",
    ),
    (group_sizing::TOGGLE, "View: Toggle Editor Group Sizes", ""),
    (
        group_sizing::EVEN,
        "View: Reset Editor Group Sizes",
        "cmd-k =",
    ),
    (group_sizing::BIGGER, "View: Increase Current View Size", ""),
    (
        group_sizing::SMALLER,
        "View: Decrease Current View Size",
        "",
    ),
    (group_sizing::WIDER, "View: Increase Editor Width", ""),
    (group_sizing::NARROWER, "View: Decrease Editor Width", ""),
    (group_sizing::TALLER, "View: Increase Editor Height", ""),
    (group_sizing::SHORTER, "View: Decrease Editor Height", ""),
    (centered::TOGGLE, "View: Toggle Centered Layout", ""),
    (zen::TOGGLE, "View: Toggle Zen Mode", "cmd-k z"),
    (zen::EXIT, "View: Exit Zen Mode", ""),
    (
        "workbench.action.hideEditorTabs",
        "View: Hide Editor Tabs",
        "",
    ),
    (
        "workbench.action.showEditorTab",
        "View: Show Single Editor Tab",
        "",
    ),
    (
        "workbench.action.showMultipleEditorTabs",
        "View: Show Multiple Editor Tabs",
        "",
    ),
    (
        "workbench.action.toggleSeparatePinnedEditorTabs",
        "View: Separate Pinned Editor Tabs",
        "",
    ),
    (
        "workbench.action.editorActionsTitleBar",
        "View: Move Editor Actions to Title Bar",
        "",
    ),
    (
        "workbench.action.editorActionsDefault",
        "View: Move Editor Actions to Tab Bar",
        "",
    ),
    (
        "workbench.action.hideEditorActions",
        "View: Hide Editor Actions",
        "",
    ),
    (
        "workbench.action.showEditorActions",
        "View: Show Editor Actions",
        "",
    ),
    (zen::HIDE, "View: Hide Editor Tabs in Zen Mode", ""),
    (zen::SINGLE, "View: Show Single Editor Tab in Zen Mode", ""),
    (
        zen::MULTIPLE,
        "View: Show Multiple Editor Tabs in Zen Mode",
        "",
    ),
    ("wrap", "View: Toggle Word Wrap", "alt-z"),
    (minimap::TOGGLE, "View: Toggle Minimap", "cmd-k shift-m"),
    (crumbs::TOGGLE, "View: Toggle Breadcrumbs", ""),
    (crumbs::PICK, "Focus and Select Breadcrumbs", "cmd-shift-."),
    (crumbs::TURN_ON, "Enable Breadcrumbs", ""),
    (crumbs::FOCUS, "Focus Breadcrumbs", "cmd-shift-;"),
    (crumbs::COPY, "View: Copy Breadcrumbs Path", ""),
    ("breadcrumbs.toggleToOn", "Breadcrumbs: Turn On", ""),
    ("breadcrumbs.focusNext", "Breadcrumbs: Focus Next", ""),
    (
        "breadcrumbs.focusPrevious",
        "Breadcrumbs: Focus Previous",
        "",
    ),
    (
        "breadcrumbs.focusNextWithPicker",
        "Breadcrumbs: Open Next List",
        "",
    ),
    (
        "breadcrumbs.focusPreviousWithPicker",
        "Breadcrumbs: Open Previous List",
        "",
    ),
    ("breadcrumbs.selectFocused", "Breadcrumbs: Open List", ""),
    ("breadcrumbs.revealFocused", "Breadcrumbs: Go to Part", ""),
    (
        "breadcrumbs.revealFocusedFromTreeAside",
        "Breadcrumbs: Open Row to the Side",
        "",
    ),
    (
        "breadcrumbs.selectEditor",
        "Breadcrumbs: Back to Editor",
        "",
    ),
    (
        control_letters::TOGGLE,
        "View: Toggle Control Characters",
        "",
    ),
    (sticky::TOGGLE, "View: Toggle Editor Sticky Scroll", ""),
    (sticky::FOCUS, "View: Focus Editor Sticky Scroll", ""),
    (
        "editor.action.toggleRenderWhitespace",
        "View: Toggle Render Whitespace",
        "",
    ),
    (
        "editor.action.unicodeHighlight.disableHighlightingOfAmbiguousCharacters",
        "Disable highlighting of ambiguous characters",
        "",
    ),
    (
        "editor.action.unicodeHighlight.disableHighlightingOfInvisibleCharacters",
        "Disable highlighting of invisible characters",
        "",
    ),
    (
        "editor.action.unicodeHighlight.disableHighlightingOfNonBasicAsciiCharacters",
        "Disable highlighting of non basic ASCII characters",
        "",
    ),
    (
        "editor.action.unicodeHighlight.disableHighlightingInComments",
        "Disable highlighting of characters in comments",
        "",
    ),
    (
        "editor.action.unicodeHighlight.disableHighlightingInStrings",
        "Disable highlighting of characters in strings",
        "",
    ),
    (
        "editor.action.unicodeHighlight.showExcludeOptions",
        "Show Exclude Options",
        "",
    ),
    (
        "editor.action.renderWhitespace.none",
        "View: Set Render Whitespace to None",
        "",
    ),
    (
        "editor.action.renderWhitespace.boundary",
        "View: Set Render Whitespace to Boundary",
        "",
    ),
    (
        "editor.action.renderWhitespace.selection",
        "View: Set Render Whitespace to Selection",
        "",
    ),
    (
        "editor.action.renderWhitespace.trailing",
        "View: Set Render Whitespace to Trailing",
        "",
    ),
    (
        "editor.action.renderWhitespace.all",
        "View: Set Render Whitespace to All",
        "",
    ),
    (selecting::COLUMNS, "Toggle Column Selection Mode", ""),
    (selecting::MODIFIER, "Toggle Multi-Cursor Modifier", ""),
    ("editor.action.fontZoomIn", "Increase Editor Font Size", ""),
    ("editor.action.fontZoomOut", "Decrease Editor Font Size", ""),
    ("editor.action.fontZoomReset", "Reset Editor Font Size", ""),
    (typing::OVERTYPE, "View: Toggle Overtype/Insert Mode", ""),
    (finder::FIND, "Find", ""),
    (finder::REPLACE, "Replace", ""),
    (finder::WITH_ARGS, "Find with Arguments", ""),
    (finder::WITH_SELECTION, "Find with Selection", ""),
    (finder::NEXT, "Find Next", ""),
    (finder::PREVIOUS, "Find Previous", ""),
    (finder::GO_TO, "Go to Match…", ""),
    (finder::NEXT_SELECTION, "Find Next Selection", ""),
    (finder::PREVIOUS_SELECTION, "Find Previous Selection", ""),
    (finder::CLOSE, "Close Find Widget", ""),
    (webviews::FIND, "Show Find", ""),
    (webviews::CLOSE, "Stop Find", ""),
    (webviews::NEXT, "Find Next in the Page", ""),
    (webviews::PREVIOUS, "Find Previous in the Page", ""),
    (finder::CASE, "Toggle Find Case Sensitive", ""),
    (finder::WORD, "Toggle Find Whole Word", ""),
    (finder::REGEX, "Toggle Find Regex", ""),
    (finder::SCOPE, "Toggle Find in Selection", ""),
    (finder::KEEP_CASE, "Toggle Preserve Case", ""),
    (finder::REPLACE_ONE, "Replace Match", ""),
    (finder::REPLACE_ALL, "Replace All Matches", ""),
    (finder::SELECT_ALL, "Select All Matches", ""),
    (
        signals::TOGGLE_READER,
        "Toggle Screen Reader Accessibility Mode",
        if cfg!(target_os = "linux") {
            "shift-alt-f4"
        } else {
            "shift-alt-f1"
        },
    ),
    (
        accessible_view::VIEW,
        "Open Accessible View",
        if cfg!(target_os = "linux") {
            "shift-alt-f2"
        } else {
            "alt-f2"
        },
    ),
    (
        accessible_view::HELP,
        "Open Accessibility Help",
        if cfg!(target_os = "linux") {
            "shift-alt-f1"
        } else {
            "alt-f1"
        },
    ),
    (
        "editor.action.accessibleViewNext",
        "Show Next in Accessible View",
        "",
    ),
    (
        "editor.action.accessibleViewPrevious",
        "Show Previous in Accessible View",
        "",
    ),
    (
        "editor.action.accessibleViewNextCodeBlock",
        "Accessible View: Next Code Block",
        "",
    ),
    (
        "editor.action.accessibleViewPreviousCodeBlock",
        "Accessible View: Previous Code Block",
        "",
    ),
    (
        "editor.action.accessibilityHelpOpenHelpLink",
        "Accessibility Help Open Help Link",
        "",
    ),
    (
        "editor.action.accessibleViewGoToSymbol",
        "Go to Symbol in Accessible View",
        "",
    ),
    (
        "editor.action.accessibleViewDisableHint",
        "Disable Accessible View Hint",
        "",
    ),
    (
        "editor.action.accessibleViewAcceptInlineCompletion",
        "Accept Inline Completion",
        "",
    ),
    (
        "editor.action.increaseHoverVerbosityLevelFromAccessibleView",
        "Increase Hover Verbosity Level From Accessible View",
        "",
    ),
    (
        "editor.action.decreaseHoverVerbosityLevelFromAccessibleView",
        "Decrease Hover Verbosity Level From Accessible View",
        "",
    ),
    (
        "editor.action.accessibilityHelpConfigureKeybindings",
        "Accessibility Help Configure Unassigned Keybindings",
        "",
    ),
    (
        "editor.action.accessibilityHelpConfigureAssignedKeybindings",
        "Accessibility Help Configure Assigned Keybindings",
        "",
    ),
    (
        accessible_view::TERMINAL,
        "Terminal: Focus Accessible Terminal View",
        "",
    ),
    (
        "workbench.action.terminal.accessibleBufferGoToNextCommand",
        "Terminal: Accessible Buffer Go to Next Command",
        "",
    ),
    (
        "workbench.action.terminal.accessibleBufferGoToPreviousCommand",
        "Terminal: Accessible Buffer Go to Previous Command",
        "",
    ),
    (
        "workbench.action.terminal.scrollToBottomAccessibleView",
        "Terminal: Scroll to Accessible View Bottom",
        "",
    ),
    (
        "workbench.action.terminal.scrollToTopAccessibleView",
        "Terminal: Scroll to Accessible View Top",
        "",
    ),
    (reading::CURSOR, "Announce Cursor Position", ""),
    (signals::SOUNDS, "Help: List Signal Sounds", ""),
    (signals::TEXTS, "Help: List Signal Announcements", ""),
    (
        tab_focus::TOGGLE,
        "Toggle Tab Key Moves Focus",
        if cfg!(target_os = "macos") {
            "ctrl-shift-m"
        } else {
            "ctrl-m"
        },
    ),
    (
        "back",
        "Go Back",
        if cfg!(target_os = "macos") {
            "ctrl--"
        } else if cfg!(windows) {
            "alt-left"
        } else {
            "ctrl-alt--"
        },
    ),
    (
        "forward",
        "Go Forward",
        if cfg!(windows) {
            "alt-right"
        } else {
            "ctrl-shift--"
        },
    ),
    (navigation::PREVIOUS, "Go Previous", ""),
    (
        navigation::LAST_EDIT,
        "Go to Last Edit Location",
        "cmd-k cmd-q",
    ),
    (
        "workbench.action.navigateBackInEditLocations",
        "Go Back in Edit Locations",
        "",
    ),
    (
        "workbench.action.navigateForwardInEditLocations",
        "Go Forward in Edit Locations",
        "",
    ),
    (
        "workbench.action.navigatePreviousInEditLocations",
        "Go Previous in Edit Locations",
        "",
    ),
    (
        "workbench.action.navigateBackInNavigationLocations",
        "Go Back in Navigation Locations",
        "",
    ),
    (
        "workbench.action.navigateForwardInNavigationLocations",
        "Go Forward in Navigation Locations",
        "",
    ),
    (
        "workbench.action.navigatePreviousInNavigationLocations",
        "Go Previous in Navigation Locations",
        "",
    ),
    (
        "workbench.action.navigateToLastNavigationLocation",
        "Go to Last Navigation Location",
        "",
    ),
    (
        "workbench.action.splitEditorLeft",
        "View: Split Editor Left",
        "",
    ),
    (
        "workbench.action.splitEditorRight",
        "View: Split Editor Right",
        "",
    ),
    (
        "workbench.action.splitEditorUp",
        "View: Split Editor Up",
        "cmd-k cmd-\\",
    ),
    (
        "workbench.action.splitEditorOrthogonal",
        "View: Split Editor Orthogonal",
        "",
    ),
    ("split", "View: Split Editor", "cmd-\\"),
    ("split.down", "View: Split Editor Down", ""),
    (
        halves::SPLIT,
        "View: Split Editor in Group",
        "cmd-k cmd-shift-\\",
    ),
    (
        halves::JOIN,
        "View: Join Editor in Group",
        "cmd-k cmd-shift-\\",
    ),
    (halves::TOGGLE, "View: Toggle Split Editor in Group", ""),
    (
        halves::LAYOUT,
        "View: Toggle Layout of Split Editor in Group",
        "",
    ),
    (halves::FIRST, "View: Focus First Side in Active Editor", ""),
    (
        halves::SECOND,
        "View: Focus Second Side in Active Editor",
        "",
    ),
    (halves::OTHER, "View: Focus Other Side in Active Editor", ""),
    (
        "group.toggleLayout",
        "View: Toggle Editor Group Layout",
        if cfg!(target_os = "macos") {
            "cmd-alt-0"
        } else {
            "alt-shift-0"
        },
    ),
    (
        "workbench.action.focusLeftGroup",
        "View: Focus Editor Group Left",
        "cmd-k cmd-left",
    ),
    (
        "workbench.action.focusLeftGroupWithoutWrap",
        "View: Focus Editor Group Left Without Wrap",
        "",
    ),
    (
        "workbench.action.moveActiveEditorGroupLeft",
        "View: Move Editor Group Left",
        "cmd-k left",
    ),
    (
        "workbench.action.focusRightGroup",
        "View: Focus Editor Group Right",
        "cmd-k cmd-right",
    ),
    (
        "workbench.action.focusRightGroupWithoutWrap",
        "View: Focus Editor Group Right Without Wrap",
        "",
    ),
    (
        "workbench.action.moveActiveEditorGroupRight",
        "View: Move Editor Group Right",
        "cmd-k right",
    ),
    (
        "workbench.action.focusAboveGroup",
        "View: Focus Editor Group Above",
        "cmd-k cmd-up",
    ),
    (
        "workbench.action.focusAboveGroupWithoutWrap",
        "View: Focus Editor Group Above Without Wrap",
        "",
    ),
    (
        "workbench.action.moveActiveEditorGroupUp",
        "View: Move Editor Group Up",
        "cmd-k up",
    ),
    (
        "workbench.action.focusBelowGroup",
        "View: Focus Editor Group Below",
        "cmd-k cmd-down",
    ),
    (
        "workbench.action.focusBelowGroupWithoutWrap",
        "View: Focus Editor Group Below Without Wrap",
        "",
    ),
    (
        "workbench.action.moveActiveEditorGroupDown",
        "View: Move Editor Group Down",
        "cmd-k down",
    ),
    ("group.first", "View: Focus First Editor Group", "cmd-1"),
    ("group.second", "View: Focus Second Editor Group", "cmd-2"),
    ("group.third", "View: Focus Third Editor Group", "cmd-3"),
    ("group.fourth", "View: Focus Fourth Editor Group", "cmd-4"),
    ("group.fifth", "View: Focus Fifth Editor Group", "cmd-5"),
    ("group.sixth", "View: Focus Sixth Editor Group", "cmd-6"),
    ("group.seventh", "View: Focus Seventh Editor Group", "cmd-7"),
    ("group.eighth", "View: Focus Eighth Editor Group", "cmd-8"),
    ("group.ninth", "View: Focus Ninth Editor Group", ""),
    ("group.last", "View: Focus Last Editor Group", ""),
    ("group.next", "View: Focus Next Editor Group", ""),
    ("group.previous", "View: Focus Previous Editor Group", ""),
    (
        "workbench.action.moveEditorLeftInGroup",
        "View: Move Editor Left",
        if cfg!(target_os = "macos") {
            "cmd-k cmd-shift-left"
        } else {
            "ctrl-shift-pageup"
        },
    ),
    (
        "workbench.action.moveEditorRightInGroup",
        "View: Move Editor Right",
        if cfg!(target_os = "macos") {
            "cmd-k cmd-shift-right"
        } else {
            "ctrl-shift-pagedown"
        },
    ),
    (
        "workbench.action.moveEditorToStart",
        "View: Move Editor to Start",
        "",
    ),
    (
        "workbench.action.moveEditorToEnd",
        "View: Move Editor to End",
        "",
    ),
    (
        "workbench.action.moveEditorToPreviousGroup",
        "View: Move Editor into Previous Group",
        if cfg!(target_os = "macos") {
            "cmd-ctrl-left"
        } else {
            "ctrl-alt-left"
        },
    ),
    (
        "workbench.action.moveEditorToNextGroup",
        "View: Move Editor into Next Group",
        if cfg!(target_os = "macos") {
            "cmd-ctrl-right"
        } else {
            "ctrl-alt-right"
        },
    ),
    (
        "workbench.action.moveEditorToFirstGroup",
        "View: Move Editor into First Group",
        if cfg!(target_os = "macos") {
            "cmd-ctrl-1"
        } else {
            "shift-alt-1"
        },
    ),
    (
        "workbench.action.moveEditorToLastGroup",
        "View: Move Editor into Last Group",
        if cfg!(target_os = "macos") {
            "cmd-ctrl-9"
        } else {
            "shift-alt-9"
        },
    ),
    (
        "workbench.action.moveEditorToLeftGroup",
        "View: Move Editor into Group Left",
        "",
    ),
    (
        "workbench.action.moveEditorToRightGroup",
        "View: Move Editor into Group Right",
        "",
    ),
    (
        "workbench.action.moveEditorToAboveGroup",
        "View: Move Editor into Group Above",
        "",
    ),
    (
        "workbench.action.moveEditorToBelowGroup",
        "View: Move Editor into Group Below",
        "",
    ),
    (
        "workbench.action.duplicateActiveEditorGroupLeft",
        "View: Duplicate Editor Group Left",
        "",
    ),
    (
        "workbench.action.duplicateActiveEditorGroupRight",
        "View: Duplicate Editor Group Right",
        "",
    ),
    (
        "workbench.action.duplicateActiveEditorGroupUp",
        "View: Duplicate Editor Group Up",
        "",
    ),
    (
        "workbench.action.duplicateActiveEditorGroupDown",
        "View: Duplicate Editor Group Down",
        "",
    ),
    (
        "workbench.action.newGroupLeft",
        "View: New Editor Group Left",
        "",
    ),
    (
        "workbench.action.newGroupRight",
        "View: New Editor Group Right",
        "",
    ),
    (
        "workbench.action.newGroupAbove",
        "View: New Editor Group Above",
        "",
    ),
    (
        "workbench.action.newGroupBelow",
        "View: New Editor Group Below",
        "",
    ),
    ("group.pin", "View: Pin Editor", ""),
    ("group.keep", "View: Keep Open", "cmd-k enter"),
    ("group.unpin", "View: Unpin Editor", ""),
    (
        "group.closeSaved",
        "View: Close Saved Editors in Group",
        "cmd-k u",
    ),
    (
        closing::OTHERS,
        "View: Close Other Editors in Group",
        if cfg!(target_os = "macos") {
            "cmd-alt-t"
        } else {
            ""
        },
    ),
    (
        closing::LEFT,
        "View: Close Editors to the Left in Group",
        "",
    ),
    (
        closing::RIGHT,
        "View: Close Editors to the Right in Group",
        "",
    ),
    (
        closing::GROUP,
        "View: Close All Editors in Group",
        "cmd-k w",
    ),
    (closing::WHOLE_GROUP, "View: Close Editor Group", ""),
    (
        closing::OTHER_GROUPS,
        "View: Close Editors in Other Groups",
        "",
    ),
    (closing::EVERYWHERE, "View: Close Editor in All Groups", ""),
    (closing::ALL, "View: Close All Editors", "cmd-k cmd-w"),
    (
        closing::ALL_GROUPS,
        "View: Close All Editor Groups",
        "cmd-k cmd-shift-w",
    ),
    (closing::PINNED, "View: Close Pinned Editor", ""),
    (modal::CLOSE, "View: Close Modal Editor", ""),
    (modal::TO_MAIN, "View: Open Modal Editor in Main Window", ""),
    (
        modal::TO_WINDOW,
        "View: Open Modal Editor in New Window",
        "",
    ),
    (modal::MAXIMIZE, "View: Maximize Modal Editor", ""),
    (
        modal::NEXT,
        "View: Navigate to Next Item in Modal Editor",
        "",
    ),
    (
        modal::PREVIOUS,
        "View: Navigate to Previous Item in Modal Editor",
        "",
    ),
    ("group.move", "View: Move Editor into Other Group", ""),
    ("group.join", "View: Join All Editor Groups", ""),
    (
        "workbench.action.splitEditorToLeftGroup",
        "View: Split Editor into Left Group",
        "",
    ),
    (
        "workbench.action.splitEditorToRightGroup",
        "View: Split Editor into Right Group",
        "",
    ),
    (
        "workbench.action.splitEditorToAboveGroup",
        "View: Split Editor into Group Above",
        "",
    ),
    (
        "workbench.action.splitEditorToBelowGroup",
        "View: Split Editor into Group Below",
        "",
    ),
    (
        "workbench.action.splitEditorToPreviousGroup",
        "View: Split Editor into Previous Group",
        "",
    ),
    (
        "workbench.action.splitEditorToNextGroup",
        "View: Split Editor into Next Group",
        "",
    ),
    (
        "workbench.action.splitEditorToFirstGroup",
        "View: Split Editor into First Group",
        "",
    ),
    (
        "workbench.action.splitEditorToLastGroup",
        "View: Split Editor into Last Group",
        "",
    ),
    (
        group_merge::JOIN,
        "View: Join Editor Group with Next Group",
        "",
    ),
    (
        group_merge::REMOVE,
        "View: Remove Editor Group and Keep Its Editors",
        "",
    ),
    (group_merge::FOCUS, "View: Focus Active Editor Group", ""),
    (group_merge::TOGGLE, "View: Toggle Editor Group Lock", ""),
    (group_merge::LOCK, "View: Lock Editor Group", ""),
    (group_merge::UNLOCK, "View: Unlock Editor Group", ""),
    (
        "next",
        "View: Open Next Editor",
        if cfg!(target_os = "macos") {
            "cmd-alt-right"
        } else {
            "ctrl-pagedown"
        },
    ),
    (
        "previous",
        "View: Open Previous Editor",
        if cfg!(target_os = "macos") {
            "cmd-alt-left"
        } else {
            "ctrl-pageup"
        },
    ),
    (
        editor_walk::NEXT,
        "View: Open Next Editor in Group",
        if cfg!(target_os = "macos") {
            "cmd-k cmd-alt-right"
        } else {
            "ctrl-k ctrl-pagedown"
        },
    ),
    (
        editor_walk::PREVIOUS,
        "View: Open Previous Editor in Group",
        if cfg!(target_os = "macos") {
            "cmd-k cmd-alt-left"
        } else {
            "ctrl-k ctrl-pageup"
        },
    ),
    (editor_walk::FIRST, "View: Open First Editor in Group", ""),
    (
        editor_walk::LAST,
        "View: Open Last Editor in Group",
        if cfg!(target_os = "macos") {
            "ctrl-0"
        } else {
            "alt-0"
        },
    ),
    (
        editor_walk::NEWER,
        "View: Open Next Recently Used Editor",
        "",
    ),
    (
        editor_walk::OLDER,
        "View: Open Previous Recently Used Editor",
        "",
    ),
    (
        editor_walk::NEWER_IN_GROUP,
        "View: Open Next Recently Used Editor in Group",
        "",
    ),
    (
        editor_walk::OLDER_IN_GROUP,
        "View: Open Previous Recently Used Editor in Group",
        "",
    ),
    (
        "workbench.action.openEditorAtIndex1",
        "View: Open Editor at Position 1",
        if cfg!(target_os = "macos") {
            "ctrl-1"
        } else {
            "alt-1"
        },
    ),
    (
        "workbench.action.openEditorAtIndex2",
        "View: Open Editor at Position 2",
        if cfg!(target_os = "macos") {
            "ctrl-2"
        } else {
            "alt-2"
        },
    ),
    (
        "workbench.action.openEditorAtIndex3",
        "View: Open Editor at Position 3",
        if cfg!(target_os = "macos") {
            "ctrl-3"
        } else {
            "alt-3"
        },
    ),
    (
        "workbench.action.openEditorAtIndex4",
        "View: Open Editor at Position 4",
        if cfg!(target_os = "macos") {
            "ctrl-4"
        } else {
            "alt-4"
        },
    ),
    (
        "workbench.action.openEditorAtIndex5",
        "View: Open Editor at Position 5",
        if cfg!(target_os = "macos") {
            "ctrl-5"
        } else {
            "alt-5"
        },
    ),
    (
        "workbench.action.openEditorAtIndex6",
        "View: Open Editor at Position 6",
        if cfg!(target_os = "macos") {
            "ctrl-6"
        } else {
            "alt-6"
        },
    ),
    (
        "workbench.action.openEditorAtIndex7",
        "View: Open Editor at Position 7",
        if cfg!(target_os = "macos") {
            "ctrl-7"
        } else {
            "alt-7"
        },
    ),
    (
        "workbench.action.openEditorAtIndex8",
        "View: Open Editor at Position 8",
        if cfg!(target_os = "macos") {
            "ctrl-8"
        } else {
            "alt-8"
        },
    ),
    (
        "workbench.action.openEditorAtIndex9",
        "View: Open Editor at Position 9",
        if cfg!(target_os = "macos") {
            "ctrl-9"
        } else {
            "alt-9"
        },
    ),
    (
        editor_switch::SHOW,
        "File: Show All Editors by Appearance",
        if cfg!(target_os = "macos") {
            "cmd-alt-tab"
        } else {
            "cmd-k cmd-p"
        },
    ),
    (
        editor_switch::SHOW_MRU,
        "View: Show All Editors by Most Recently Used",
        "",
    ),
    (
        editor_switch::SHOW_GROUP,
        "View: Show Editors in Active Group by Most Recently Used",
        "",
    ),
    (
        editor_switch::PREVIOUS,
        "View: Quick Open Previous Recently Used Editor",
        "",
    ),
    (
        editor_switch::LAST,
        "View: Quick Open Least Recently Used Editor",
        "",
    ),
    (
        editor_switch::PREVIOUS_GROUP,
        "View: Quick Open Previous Recently Used Editor in Group",
        "ctrl-tab",
    ),
    (
        editor_switch::LAST_GROUP,
        "View: Quick Open Least Recently Used Editor in Group",
        "ctrl-shift-tab",
    ),
    ("load", "Extensions: Load Extension Directory…", ""),
    ("install", "Extensions: Install from VSIX…", ""),
    (
        installs::PROFILES,
        "Extensions: Switch Extension Profile…",
        "",
    ),
    (
        installs::UPDATE_ALL,
        "Extensions: Update All Extensions",
        "",
    ),
    (
        installs::sides::THERE,
        "Remote: Install Local Extensions...",
        "",
    ),
    (
        installs::sides::HERE,
        "Remote: Install Remote Extensions Locally...",
        "",
    ),
    ("vsix", "Extensions: Load from VSIX…", ""),
    (
        gallery::updates::CHECK,
        "Extensions: Check for Extension Updates",
        "",
    ),
    (
        gallery::commands::FOCUS,
        "Extensions: Focus on Extensions View",
        "",
    ),
    (
        gallery::commands::CLEAR,
        "Extensions: Clear Extensions Search Results",
        "",
    ),
    (gallery::commands::REFRESH, "Extensions: Refresh", ""),
    (
        gallery::commands::INSTALL,
        "Extensions: Install Extensions",
        "",
    ),
    (gallery::commands::KEYMAPS, "Preferences: Keymaps", ""),
    (
        gallery::commands::LANGUAGES,
        "Preferences: Language Extensions",
        "",
    ),
    (
        "workbench.views.extensions.installed.focus",
        "Extensions: Focus on Installed View",
        "",
    ),
    (
        "workbench.views.extensions.remote.installed.focus",
        "Extensions: Focus on Remote - Installed View",
        "",
    ),
    (
        "workbench.views.extensions.popular.focus",
        "Extensions: Focus on Popular View",
        "",
    ),
    (
        "extensions.recommendedList.focus",
        "Extensions: Focus on Recommended View",
        "",
    ),
    (
        "workbench.views.extensions.enabled.focus",
        "Extensions: Focus on Enabled View",
        "",
    ),
    (
        "workbench.views.extensions.disabled.focus",
        "Extensions: Focus on Disabled View",
        "",
    ),
    (
        "workbench.views.extensions.searchInstalled.focus",
        "Extensions: Focus on Search Installed View",
        "",
    ),
    (
        "workbench.views.extensions.searchOutdated.focus",
        "Extensions: Focus on Available Updates View",
        "",
    ),
    (
        "workbench.views.extensions.searchRecentlyUpdated.focus",
        "Extensions: Focus on Recently Updated View",
        "",
    ),
    (
        "workbench.views.extensions.searchEnabled.focus",
        "Extensions: Focus on Search Enabled View",
        "",
    ),
    (
        "workbench.views.extensions.searchDisabled.focus",
        "Extensions: Focus on Search Disabled View",
        "",
    ),
    (
        "workbench.views.extensions.searchBuiltin.focus",
        "Extensions: Focus on Built-in View",
        "",
    ),
    (
        "workbench.views.extensions.marketplace.focus",
        "Extensions: Focus on Open VSX View",
        "",
    ),
    (
        "workbench.views.extensions.workspaceRecommendations.focus",
        "Extensions: Focus on Workspace Recommendations View",
        "",
    ),
    (
        "workbench.views.extensions.otherRecommendations.focus",
        "Extensions: Focus on Other Recommendations View",
        "",
    ),
    (
        "workbench.views.extensions.builtinFeatureExtensions.focus",
        "Extensions: Focus on Built-in Features View",
        "",
    ),
    (
        "workbench.views.extensions.builtinThemeExtensions.focus",
        "Extensions: Focus on Built-in Themes View",
        "",
    ),
    (
        "workbench.views.extensions.builtinProgrammingLanguageExtensions.focus",
        "Extensions: Focus on Built-in Programming Languages View",
        "",
    ),
    (
        "workbench.views.extensions.searchWorkspaceUnsupported.focus",
        "Extensions: Focus on Workspace Unsupported View",
        "",
    ),
    (
        "workbench.views.extensions.untrustedUnsupportedExtensions.focus",
        "Extensions: Focus on Disabled in Restricted Mode View",
        "",
    ),
    (
        "workbench.views.extensions.untrustedPartiallySupportedExtensions.focus",
        "Extensions: Focus on Limited in Restricted Mode View",
        "",
    ),
    (
        "workbench.views.extensions.virtualUnsupportedExtensions.focus",
        "Extensions: Focus on Disabled in Virtual Workspaces View",
        "",
    ),
    (
        "workbench.views.extensions.virtualPartiallySupportedExtensions.focus",
        "Extensions: Focus on Limited in Virtual Workspaces View",
        "",
    ),
    (
        "workbench.views.extensions.deprecatedExtensions.focus",
        "Extensions: Focus on Deprecated View",
        "",
    ),
    (
        "workbench.views.extensions.restartRequired.focus",
        "Extensions: Focus on Restart Required View",
        "",
    ),
    (
        "workbench.views.extensions.installed.toggleVisibility",
        "Extensions: Toggle Installed View",
        "",
    ),
    (
        "workbench.views.extensions.popular.toggleVisibility",
        "Extensions: Toggle Popular View",
        "",
    ),
    (
        "extensions.recommendedList.toggleVisibility",
        "Extensions: Toggle Recommended View",
        "",
    ),
    (
        "workbench.views.extensions.enabled.toggleVisibility",
        "Extensions: Toggle Enabled View",
        "",
    ),
    (
        "workbench.views.extensions.disabled.toggleVisibility",
        "Extensions: Toggle Disabled View",
        "",
    ),
    (
        gallery::manage::ENABLE_ALL,
        "Extensions: Enable All Extensions",
        "",
    ),
    (
        gallery::manage::ENABLE_HERE,
        "Extensions: Enable All Extensions for this Workspace",
        "",
    ),
    (
        gallery::manage::DISABLE_ALL,
        "Extensions: Disable All Installed Extensions",
        "",
    ),
    (
        gallery::manage::DISABLE_HERE,
        "Extensions: Disable All Installed Extensions for this Workspace",
        "",
    ),
    (
        gallery::manage::VERSION,
        "Extensions: Install Specific Version of Extension…",
        "",
    ),
    (
        gallery::releases::ANOTHER,
        "Extensions: Install Another Version…",
        "",
    ),
    (
        gallery::releases::TO_PREVIEW,
        "Extensions: Switch to Pre-Release Version",
        "",
    ),
    (
        gallery::releases::TO_RELEASE,
        "Extensions: Switch to Release Version",
        "",
    ),
    (
        gallery::releases::SWITCH,
        "Extensions: Toggle Pre-Release Version",
        "",
    ),
    (
        gallery::releases::DOWNLOAD,
        "Extensions: Download VSIX…",
        "",
    ),
    (
        gallery::releases::DOWNLOAD_PREVIEW,
        "Extensions: Download Pre-Release VSIX…",
        "",
    ),
    (
        gallery::releases::DOWNLOAD_OTHER,
        "Extensions: Download Specific Version VSIX…",
        "",
    ),
    (
        gallery::needs::INSTALL,
        "Extensions: Install Missing Dependencies",
        "",
    ),
    (
        gallery::trust::PUBLISHERS,
        "Extensions: Manage Trusted Extension Publishers",
        "",
    ),
    (
        gallery::trust::LINKS,
        "Extensions: Manage Authorized Extension URIs…",
        "",
    ),
    (gallery::page::COLORS, "Extensions: Set Color Theme", ""),
    (gallery::page::ICONS, "Extensions: Set File Icon Theme", ""),
    (
        gallery::page::PRODUCT_ICONS,
        "Extensions: Set Product Icon Theme",
        "",
    ),
    (
        gallery::page::LANGUAGE,
        "Extensions: Set Display Language",
        "",
    ),
    (
        gallery::page::NO_LANGUAGE,
        "Extensions: Clear Display Language",
        "",
    ),
    (
        gallery::page::SETTINGS,
        "Extensions: Extension Settings",
        "",
    ),
    (
        gallery::page::KEYS,
        "Extensions: Extension Keyboard Shortcuts",
        "",
    ),
    (
        gallery::page::PREVIEW,
        "Extensions: Show Pre-Release Version",
        "",
    ),
    (
        gallery::page::RELEASE,
        "Extensions: Show Release Version",
        "",
    ),
    (gallery::auto::TOGGLE, "Extensions: Auto Update", ""),
    (
        gallery::auto::TOGGLE_PUBLISHER,
        "Extensions: Auto Update All (From Publisher)",
        "",
    ),
    (
        gallery::auto::ENABLE,
        "Extensions: Enable Auto Update for Extensions",
        "",
    ),
    (
        gallery::auto::DISABLE,
        "Extensions: Disable Auto Update for Extensions",
        "",
    ),
    (
        gallery::manage::FOLDER,
        "Developer: Open Extensions Folder",
        "",
    ),
    (
        gallery::manage::RESTART,
        "Developer: Restart Extension Host",
        "",
    ),
    (
        gallery::recommend::ADD,
        "Extensions: Add Extension to Workspace Recommendations",
        "",
    ),
    (
        gallery::recommend::ADD_FOLDER,
        "Extensions: Add Extension to Workspace Folder Recommendations",
        "",
    ),
    (
        gallery::recommend::UNWANTED,
        "Extensions: Add Extension to Workspace Ignored Recommendations",
        "",
    ),
    (
        gallery::recommend::UNWANTED_FOLDER,
        "Extensions: Add Extension to Workspace Folder Ignored Recommendations",
        "",
    ),
    (
        gallery::recommend::CONFIGURE,
        "Extensions: Configure Recommended Extensions (Workspace)",
        "",
    ),
    (
        gallery::recommend::CONFIGURE_FOLDER,
        "Extensions: Configure Recommended Extensions (Workspace Folder)",
        "",
    ),
    (
        gallery::recommend::INSTALL,
        "Extensions: Install Workspace Recommended Extensions",
        "",
    ),
    (
        gallery::commands::POPULAR,
        "Extensions: Show Popular Extensions",
        "",
    ),
    (
        gallery::commands::RECOMMENDED,
        "Extensions: Show Recommended Extensions",
        "",
    ),
    (
        gallery::commands::PUBLISHED,
        "Extensions: Show Recently Published Extensions",
        "",
    ),
    (
        gallery::commands::INSTALLED,
        "Extensions: Show Installed Extensions",
        "",
    ),
    (
        gallery::commands::UPDATES,
        "Extensions: Show Extension Updates",
        "",
    ),
    (
        gallery::commands::BUILTIN,
        "Extensions: Show Built-in Extensions",
        "",
    ),
    (
        gallery::commands::ENABLED,
        "Extensions: Show Enabled Extensions",
        "",
    ),
    (
        gallery::commands::DISABLED,
        "Extensions: Show Disabled Extensions",
        "",
    ),
    (
        gallery::commands::UNSUPPORTED,
        "Extensions: Show Extensions Unsupported By Workspace",
        "",
    ),
    (
        gallery::commands::SORT[0],
        "Extensions: Sort by Install Count",
        "",
    ),
    (gallery::commands::SORT[1], "Extensions: Sort by Rating", ""),
    (gallery::commands::SORT[2], "Extensions: Sort by Name", ""),
    (
        gallery::commands::SORT[3],
        "Extensions: Sort by Published Date",
        "",
    ),
    (
        gallery::commands::SORT[4],
        "Extensions: Sort by Updated Date",
        "",
    ),
    (
        developer::running::OPEN,
        "Developer: Show Running Extensions",
        "",
    ),
    (
        developer::running::START,
        "Developer: Start Extension Host Profile",
        "",
    ),
    (
        developer::running::STOP,
        "Developer: Stop Extension Host Profile",
        "",
    ),
    (
        clipboard::colored::COPY,
        "Copy with Syntax Highlighting",
        "",
    ),
    (clipboard::selected::PASTE, "Paste Selection Clipboard", ""),
    (
        developer::running::END,
        "Stop Extension Host Profile and Show Extensions",
        "",
    ),
    (
        developer::running::SAVE,
        "Developer: Save Extension Host Profile",
        "",
    ),
    (
        developer::running::SHOW,
        "Developer: Open Extension Host Profile",
        "",
    ),
    (
        developer::running::DEBUG,
        "Developer: Debug Extension Host",
        "",
    ),
    (
        developer::running::LATENCY,
        "Developer: Measure Extension Host Latency",
        "",
    ),
    (
        developer::processes::OPEN,
        "Developer: Open Process Explorer",
        "",
    ),
    (walkthroughs::OPEN, "Help: Welcome", ""),
    (walkthroughs::LIST, "Welcome: Open Walkthrough…", ""),
    (walkthroughs::BACK, "Welcome: Go Back", "escape"),
    (playground::OPEN, "Help: Interactive Editor Playground", ""),
    (playground::UP, "Editor Playground: Scroll Up", "up"),
    (playground::DOWN, "Editor Playground: Scroll Down", "down"),
    (
        playground::PAGE_UP,
        "Editor Playground: Scroll Page Up",
        "pageup",
    ),
    (
        playground::PAGE_DOWN,
        "Editor Playground: Scroll Page Down",
        "pagedown",
    ),
    (
        walkthroughs::ACCESS,
        "Help: Get Started with Accessibility Features",
        "",
    ),
    (
        walkthroughs::RESET,
        "Developer: Reset Welcome Page Walkthrough Progress",
        "",
    ),
    (developer::report::OPEN, "Help: Report Issue…", ""),
    (
        developer::report::SLOW,
        "Help: Report Performance Issue…",
        "",
    ),
    (
        developer::report::TAKE,
        "Issue Reporter: Take Screenshot",
        "cmd-shift-s",
    ),
    (developer::hunt::START, "Help: Start Extension Bisect", ""),
    (developer::hunt::NEXT, "Help: Continue Extension Bisect", ""),
    (developer::hunt::STOP, "Help: Stop Extension Bisect", ""),
    (developer::hunt::TROUBLE, "Help: Troubleshoot Issue…", ""),
    (
        developer::hunt::TROUBLE_STOP,
        "Help: Stop Troubleshoot Issue",
        "",
    ),
    (developer::STARTUP, "Developer: Startup Performance", ""),
    (
        developer::TOKENS,
        "Developer: Inspect Editor Tokens and Scopes",
        "",
    ),
    (
        developer::GRAMMARS,
        "Developer: Start TextMate Syntax Grammar Logging",
        "",
    ),
    (developer::KEYS, "Developer: Inspect Context Keys", ""),
    (
        menus::shortcuts::inspect::TEXT,
        "Developer: Inspect Key Mappings",
        "",
    ),
    (
        menus::shortcuts::inspect::JSON,
        "Developer: Inspect Key Mappings (JSON)",
        "",
    ),
    (
        developer::KEY_LOG,
        "Developer: Toggle Keyboard Shortcuts Troubleshooting",
        "",
    ),
    (
        developer::SCREENCAST,
        "Developer: Toggle Screencast Mode",
        "",
    ),
    (
        developer::STORAGE,
        "Developer: Log Storage Database Contents",
        "",
    ),
    (developer::COPIES, "Developer: Log Working Copies", ""),
    (managed::DIAGNOSTICS, "Developer: Policy Diagnostics", ""),
    ("complete", "Trigger Suggest", "ctrl-space"),
    ("inline.trigger", "Trigger Inline Suggestion", ""),
    ("signature", "Trigger Parameter Hints", "cmd-shift-space"),
    (
        "editor.action.resetSuggestSize",
        "Reset Suggest Widget Size",
        "",
    ),
    ("acceptSelectedSuggestion", "Suggestions: Accept", ""),
    ("acceptSelectedSuggestionOnEnter", "Suggestions: Accept", ""),
    (
        "acceptAlternativeSelectedSuggestion",
        "Suggestions: Accept in the Other Mode",
        "",
    ),
    ("hideSuggestWidget", "Suggestions: Close", ""),
    ("selectNextSuggestion", "Suggestions: Select Next", ""),
    (
        "selectNextPageSuggestion",
        "Suggestions: Select Next Page",
        "",
    ),
    ("selectLastSuggestion", "Suggestions: Select Last", ""),
    ("selectPrevSuggestion", "Suggestions: Select Previous", ""),
    (
        "selectPrevPageSuggestion",
        "Suggestions: Select Previous Page",
        "",
    ),
    ("selectFirstSuggestion", "Suggestions: Select First", ""),
    ("focusSuggestion", "Suggestions: Focus", ""),
    (
        "focusAndAcceptSuggestion",
        "Suggestions: Focus and Accept",
        "",
    ),
    ("toggleSuggestionDetails", "Suggestions: Toggle Details", ""),
    ("toggleExplainMode", "Suggestions: Toggle Explanation", ""),
    (
        "toggleSuggestionFocus",
        "Suggestions: Toggle Focus of Details",
        "",
    ),
    ("suggestWidgetCopy", "Suggestions: Copy from Details", ""),
    ("insertBestCompletion", "Suggestions: Insert Best", ""),
    (
        "insertNextSuggestion",
        "Suggestions: Insert Next Instead",
        "",
    ),
    (
        "insertPrevSuggestion",
        "Suggestions: Insert Previous Instead",
        "",
    ),
    ("insertSnippet", "Snippets: Expand Name", ""),
    ("jumpToNextSnippetPlaceholder", "Snippets: Next Field", ""),
    (
        "jumpToPrevSnippetPlaceholder",
        "Snippets: Previous Field",
        "",
    ),
    ("leaveSnippet", "Snippets: Leave Fields", ""),
    ("acceptSnippet", "Snippets: Finish Fields", ""),
    (
        "editor.action.insertSnippet",
        "Snippets: Insert Snippet",
        "",
    ),
    (
        "toggleExtensionPaste",
        "Toggle Automatic Extension Paste",
        "",
    ),
    ("pasteAs", "Paste As...", ""),
    ("pasteAsText", "Paste as Text", ""),
    ("languageMode", "Change Language Mode", "cmd-k m"),
    (
        "editor.fold",
        "Fold",
        if cfg!(target_os = "macos") {
            "cmd-alt-["
        } else {
            "cmd-shift-["
        },
    ),
    (
        "editor.unfold",
        "Unfold",
        if cfg!(target_os = "macos") {
            "cmd-alt-]"
        } else {
            "cmd-shift-]"
        },
    ),
    ("editor.toggleFold", "Toggle Fold", "cmd-k cmd-l"),
    ("editor.foldRecursively", "Fold Recursively", "cmd-k cmd-["),
    (
        "editor.unfoldRecursively",
        "Unfold Recursively",
        "cmd-k cmd-]",
    ),
    (
        "editor.toggleFoldRecursively",
        "Toggle Fold Recursively",
        "cmd-k cmd-shift-l",
    ),
    ("editor.foldAll", "Fold All", "cmd-k cmd-0"),
    ("editor.unfoldAll", "Unfold All", "cmd-k cmd-j"),
    (
        "editor.foldAllExcept",
        "Fold All Except Selected",
        "cmd-k cmd--",
    ),
    (
        "editor.unfoldAllExcept",
        "Unfold All Except Selected",
        "cmd-k cmd-=",
    ),
    (
        "editor.foldAllBlockComments",
        "Fold All Block Comments",
        "cmd-k cmd-/",
    ),
    (
        "editor.foldAllMarkerRegions",
        "Fold All Regions",
        "cmd-k cmd-8",
    ),
    (
        "editor.unfoldAllMarkerRegions",
        "Unfold All Regions",
        "cmd-k cmd-9",
    ),
    ("editor.toggleImportFold", "Toggle Import Fold", ""),
    (
        "editor.createFoldingRangeFromSelection",
        "Create Folding Range from Selection",
        "cmd-k cmd-,",
    ),
    (
        "editor.removeManualFoldingRanges",
        "Remove Manual Folding Ranges",
        "cmd-k cmd-.",
    ),
    ("editor.gotoParentFold", "Go to Parent Fold", ""),
    (
        "editor.gotoPreviousFold",
        "Go to Previous Folding Range",
        "",
    ),
    ("editor.gotoNextFold", "Go to Next Folding Range", ""),
    ("editor.foldLevel1", "Fold Level 1", "cmd-k cmd-1"),
    ("editor.foldLevel2", "Fold Level 2", "cmd-k cmd-2"),
    ("editor.foldLevel3", "Fold Level 3", "cmd-k cmd-3"),
    ("editor.foldLevel4", "Fold Level 4", "cmd-k cmd-4"),
    ("editor.foldLevel5", "Fold Level 5", "cmd-k cmd-5"),
    ("editor.foldLevel6", "Fold Level 6", "cmd-k cmd-6"),
    ("editor.foldLevel7", "Fold Level 7", "cmd-k cmd-7"),
    ("hover", "Show or Focus Hover", "cmd-k cmd-i"),
    (
        "editor.action.showDefinitionPreviewHover",
        "Show Definition Preview Hover",
        "",
    ),
    ("editor.action.hideHover", "Hide Hover", ""),
    (colors::SHOW, "Show or Focus Standalone Color Picker", ""),
    (colors::HIDE, "Hide the Color Picker", ""),
    (
        colors::INSERT,
        "Insert Color with Standalone Color Picker",
        "",
    ),
    (menu_key::SHOW, "Show Editor Context Menu", "shift-f10"),
    (details::find::SHOW, "Find in Extension Page", ""),
    (details::find::NEXT, "Find Next in Extension Page", ""),
    (
        details::find::PREVIOUS,
        "Find Previous in Extension Page",
        "",
    ),
    (details::find::CLOSE, "Close Find in Extension Page", ""),
    (page_reload::RELOAD, "Developer: Reload Webviews", ""),
    (locale::CHOOSE, "Configure Display Language", ""),
    (locale::CLEAR, "Clear Display Language Preference", ""),
    (sites::TOOLS, "Developer: Open Webview Developer Tools", ""),
    (sites::MANAGE, "Manage Trusted Domains", ""),
    (sites::LOG, "Developer: Show Window Log", ""),
    ("editor.action.scrollUpHover", "Scroll Up Hover", ""),
    ("editor.action.scrollDownHover", "Scroll Down Hover", ""),
    ("editor.action.scrollLeftHover", "Scroll Left Hover", ""),
    ("editor.action.scrollRightHover", "Scroll Right Hover", ""),
    ("editor.action.pageUpHover", "Page Up Hover", ""),
    ("editor.action.pageDownHover", "Page Down Hover", ""),
    ("editor.action.goToTopHover", "Go To Top Hover", ""),
    ("editor.action.goToBottomHover", "Go To Bottom Hover", ""),
    (
        "editor.action.increaseHoverVerbosityLevel",
        "Increase Hover Verbosity Level",
        "",
    ),
    (
        "editor.action.decreaseHoverVerbosityLevel",
        "Decrease Hover Verbosity Level",
        "",
    ),
    (
        "editor.showCallHierarchy",
        "Peek Call Hierarchy",
        "alt-shift-h",
    ),
    ("editor.showTypeHierarchy", "Peek Type Hierarchy", ""),
    ("editor.showIncomingCalls", "Show Incoming Calls", ""),
    ("editor.showOutgoingCalls", "Show Outgoing Calls", ""),
    ("editor.showSupertypes", "Show Supertypes", ""),
    ("editor.showSubtypes", "Show Subtypes", ""),
    ("editor.refocusCallHierarchy", "Refocus Call Hierarchy", ""),
    ("editor.refocusTypeHierarchy", "Refocus Type Hierarchy", ""),
    ("editor.closeCallHierarchy", "Close Call Hierarchy", ""),
    ("editor.closeTypeHierarchy", "Close Type Hierarchy", ""),
    ("hierarchy.back", "Hierarchy: Go Back", ""),
    (
        linked_editing::START,
        "Start Linked Editing",
        "cmd-shift-f2",
    ),
    (linked_editing::CANCEL, "Stop Linked Editing", ""),
    (lenses::LIST, "Show CodeLens Commands for Current Line", ""),
    (line_hints::START, "Read Line with Inlay Hints", ""),
    (line_hints::STOP, "Stop Inlay Hints Reading", ""),
    // Only the status bar and shortcuts have it.
    (signals::ASK_READER, "Ask About the Screen Reader", ""),
    (
        detection::DETECT,
        "Detect Language from Content",
        detection::KEY,
    ),
    (syntax::AGAIN, "Developer: Force Retokenize", ""),
    (paste_choices::PASTE, "Change Paste Type", ""),
    (paste_choices::DROP, "Change Drop Type", ""),
    (paste_choices::HIDE_PASTE, "Hide Paste Options", ""),
    (paste_choices::HIDE_DROP, "Hide Drop Options", ""),
    (empty_hint::HIDE, "Hide Empty Editor Hint", ""),
    (inline::COMMIT, "Accept Inline Suggestion", ""),
    (inline::WORD, "Accept Next Word of Inline Suggestion", ""),
    (
        inline::commands::LINE,
        "Accept Next Line of Inline Suggestion",
        "",
    ),
    (inline::NEXT, "Show Next Inline Suggestion", ""),
    (inline::PREVIOUS, "Show Previous Inline Suggestion", ""),
    (inline::HIDE, "Hide Inline Suggestion", ""),
    (inline::commands::JUMP, "Jump to Next Inline Edit", ""),
    (
        inline::commands::OTHER,
        "Accept Inline Suggestion Alternative Action",
        "",
    ),
    (signatures::CLOSE, "Close Parameter Hints", ""),
    (signatures::NEXT, "Show Next Parameter Hint", ""),
    (signatures::PREVIOUS, "Show Previous Parameter Hint", ""),
    inline::snooze::COMMANDS[0],
    inline::snooze::COMMANDS[1],
    inline::snooze::COMMANDS[2],
    inline::snooze::COMMANDS[3],
    ("editor.action.openLink", "Open Link", ""),
    ("definition", "Go to Definition", "f12"),
    (
        "editor.action.revealDefinitionAside",
        "Open Definition to the Side",
        "cmd-k f12",
    ),
    (
        "editor.action.peekDefinition",
        "Peek Definition",
        if cfg!(target_os = "linux") {
            "ctrl-shift-f10"
        } else {
            "alt-f12"
        },
    ),
    ("declaration", "Go to Declaration", ""),
    ("editor.action.peekDeclaration", "Peek Declaration", ""),
    ("typeDefinition", "Go to Type Definition", ""),
    (
        "editor.action.peekTypeDefinition",
        "Peek Type Definition",
        "",
    ),
    ("implementation", "Go to Implementations", "cmd-f12"),
    (
        "editor.action.peekImplementation",
        "Peek Implementations",
        "cmd-shift-f12",
    ),
    ("references", "Go to References", "shift-f12"),
    (
        "editor.action.referenceSearch.trigger",
        "Peek References",
        "",
    ),
    (goto::NEXT, "Go to Next Symbol from Result", ""),
    (goto::CANCEL, "Cancel Going to Symbols from Result", ""),
    (
        "togglePeekWidgetFocus",
        "Switch Between Preview and List of the Peek View",
        "cmd-k f2",
    ),
    ("goToNextReference", "Go to Next Reference", ""),
    ("goToPreviousReference", "Go to Previous Reference", ""),
    ("closeReferenceSearch", "Close Peek View", ""),
    ("revealReference", "Go to Selected Reference", ""),
    (
        "openReferenceToSide",
        "Open Selected Reference to the Side",
        "",
    ),
    ("openReference", "Open Selected Reference", ""),
    ("renameSymbol", "Rename Symbol", "f2"),
    ("codeAction", "Quick Fix…", code_actions::FIX_KEY),
    (code_actions::REFACTOR, "Refactor…", "ctrl-shift-r"),
    (code_actions::SOURCE, "Source Action…", ""),
    (code_actions::IMPORTS, "Organize Imports", "alt-shift-o"),
    (code_actions::AUTO, "Auto Fix…", code_actions::AUTO_KEY),
    (code_actions::ALL, "Fix All", ""),
    ("acceptSelectedCodeAction", "Accept selected action", ""),
    ("previewSelectedCodeAction", "Preview selected action", ""),
    ("hideCodeActionWidget", "Hide action widget", ""),
    (
        "clearFilterCodeActionWidget",
        "Clear action widget filter",
        "",
    ),
    ("selectNextCodeAction", "Select next action", ""),
    ("selectPrevCodeAction", "Select previous action", ""),
    ("collapseSectionCodeAction", "Collapse section", ""),
    ("expandSectionCodeAction", "Expand section", ""),
    ("toggleSectionCodeAction", "Toggle section", ""),
    (
        "format",
        "Format Document",
        if cfg!(target_os = "linux") {
            "cmd-shift-i"
        } else {
            "alt-shift-f"
        },
    ),
    (formatters::DOCUMENT_WITH, "Format Document With...", ""),
    (formatters::SELECTION_WITH, "Format Selection With...", ""),
    ("formatSelection", "Format Selection", "cmd-k cmd-f"),
    ("formatChanges", "Format Modified Lines", ""),
    ("newNotebook", "Notebook: New Notebook…", ""),
    ("openNotebook", "Notebook: Open Notebook…", ""),
    ("asNotebook", "Notebook: Reopen Active File as Notebook", ""),
    ("selectAllCells", "Notebook: Select All Cells", ""),
    ("notebook.selectKernel", "Notebook: Select Kernel…", ""),
    (
        "notebook.interruptExecution",
        "Notebook: Interrupt Execution",
        "",
    ),
    ("notebook.openVariablesView", "Notebook: Show Variables", ""),
    (
        "workbench.notebook.variables.focus",
        "Run and Debug: Focus on Notebook Variables View",
        "",
    ),
    (
        "notebook.clearAllInlineValues",
        "Notebook: Clear All Inline Values",
        "",
    ),
    (
        "interactive.execute",
        "Interactive Window: Execute Code",
        "",
    ),
    (
        "interactive.input.clear",
        "Interactive Window: Clear the interactive window input editor contents",
        "",
    ),
    (
        "interactive.input.focus",
        "Interactive Window: Focus Input Editor",
        "",
    ),
    (
        "interactive.history.previous",
        "Interactive Window: Previous value in history",
        "",
    ),
    (
        "interactive.history.next",
        "Interactive Window: Next value in history",
        "",
    ),
    (
        "interactive.history.focus",
        "Interactive Window: Focus History",
        "",
    ),
    (
        "interactive.scrollToTop",
        "Interactive Window: Scroll to Top",
        "",
    ),
    (
        "interactive.scrollToBottom",
        "Interactive Window: Scroll to Bottom",
        "",
    ),
    ("repl.execute", "REPL: Execute REPL input", ""),
    (
        "repl.focusLastItemExecuted",
        "REPL: Focus Most Recent REPL Execution",
        "alt-end alt-end",
    ),
    (
        "repl.input.focus",
        "REPL: Focus Input Editor",
        "alt-home alt-home",
    ),
    ("runCell", "Notebook: Run or Stop Selected Cells", ""),
    ("notebook.cell.edit", "Notebook: Edit Cell", ""),
    ("notebook.cell.quitEdit", "Notebook: Stop Editing Cell", ""),
    (
        "notebook.quitEditAllCells",
        "Notebook: Stop Editing All Cells",
        "",
    ),
    ("notebook.cell.execute", "Notebook: Execute Cell", ""),
    (
        "notebook.cell.executeAndFocusContainer",
        "Notebook: Execute Cell and Focus Container",
        "",
    ),
    (
        "notebook.cell.executeAndSelectBelow",
        "Notebook: Execute Notebook Cell and Select Below",
        "",
    ),
    (
        "notebook.cell.executeAndInsertBelow",
        "Notebook: Execute Notebook Cell and Insert Below",
        "",
    ),
    (
        "notebook.cell.executeCellsAbove",
        "Notebook: Execute Above Cells",
        "",
    ),
    (
        "notebook.cell.executeCellAndBelow",
        "Notebook: Execute Cell and Below",
        "",
    ),
    (
        "notebook.section.runCells",
        "Notebook: Run Cells In Section",
        "",
    ),
    ("notebook.section.runSingleCell", "Run Cell", ""),
    ("notebook.section.foldSection", "Fold Section", ""),
    ("notebook.section.expandSection", "Expand Section", ""),
    (
        "notebook.outline.toggleShowMarkdownHeadersOnly",
        "Markdown Headers Only",
        "",
    ),
    ("notebook.outline.toggleCodeCells", "Code Cells", ""),
    (
        "notebook.outline.toggleCodeCellSymbols",
        "Code Cell Symbols",
        "",
    ),
    (
        "notebook.action.toggleNotebookStickyScroll",
        "View: Toggle Notebook Sticky Scroll",
        "",
    ),
    ("notebook.execute", "Notebook: Run All", ""),
    (
        "notebook.renderAllMarkdownCells",
        "Notebook: Render All Markdown Cells",
        "",
    ),
    (
        "notebook.cell.cancelExecution",
        "Notebook: Stop Cell Execution",
        "",
    ),
    ("notebook.cancelExecution", "Notebook: Stop Execution", ""),
    (
        "notebook.revealRunningCell",
        "Notebook: Go to Running Cell",
        "",
    ),
    (
        "notebook.revealLastFailedCell",
        "Notebook: Go to Most Recently Failed Cell",
        "",
    ),
    ("notebook.format", "Notebook: Format Notebook", ""),
    ("notebook.formatCell", "Format Cell", ""),
    (
        "notebook.commentSelectedCells",
        "Notebook: Comment Selected Cells",
        "",
    ),
    (
        "notebook.selectIndentation",
        "Notebook: Select Indentation",
        "",
    ),
    ("notebook.action.indentUsingTabs", "Indent Using Tabs", ""),
    (
        "notebook.action.indentUsingSpaces",
        "Indent Using Spaces",
        "",
    ),
    (
        "notebook.action.changeTabDisplaySize",
        "Change Tab Display Size",
        "",
    ),
    (
        "notebook.action.convertIndentationToTabs",
        "Convert Indentation to Tabs",
        "",
    ),
    (
        "notebook.action.convertIndentationToSpaces",
        "Convert Indentation to Spaces",
        "",
    ),
    ("notebook.find", "Notebook: Find in Notebook", ""),
    ("notebook.hideFind", "Notebook: Hide Find in Notebook", ""),
    ("notebook.findNext.fromWidget", "Notebook: Find Next", ""),
    (
        "notebook.findPrevious.fromWidget",
        "Notebook: Find Previous",
        "",
    ),
    (
        "notebook.cell.insertCodeCellAbove",
        "Notebook: Insert Code Cell Above",
        "",
    ),
    (
        "notebook.cell.insertCodeCellBelow",
        "Notebook: Insert Code Cell Below",
        "",
    ),
    (
        "notebook.cell.insertCodeCellAboveAndFocusContainer",
        "Notebook: Insert Code Cell Above and Focus Container",
        "",
    ),
    (
        "notebook.cell.insertCodeCellBelowAndFocusContainer",
        "Notebook: Insert Code Cell Below and Focus Container",
        "",
    ),
    (
        "notebook.cell.insertCodeCellAtTop",
        "Notebook: Add Code Cell At Top",
        "",
    ),
    (
        "notebook.cell.insertMarkdownCellAbove",
        "Notebook: Insert Markdown Cell Above",
        "",
    ),
    (
        "notebook.cell.insertMarkdownCellBelow",
        "Notebook: Insert Markdown Cell Below",
        "",
    ),
    (
        "notebook.cell.insertMarkdownCellAtTop",
        "Notebook: Add Markdown Cell At Top",
        "",
    ),
    ("notebook.cell.delete", "Notebook: Delete Cell", ""),
    ("notebook.cell.copy", "Notebook: Copy Cell", ""),
    ("notebook.cell.cut", "Notebook: Cut Cell", ""),
    ("notebook.cell.paste", "Notebook: Paste Cell", ""),
    ("notebook.cell.pasteAbove", "Notebook: Paste Cell Above", ""),
    ("notebook.cell.copyUp", "Notebook: Copy Cell Up", ""),
    ("notebook.cell.copyDown", "Notebook: Copy Cell Down", ""),
    ("notebook.cell.moveUp", "Notebook: Move Cell Up", ""),
    ("notebook.cell.moveDown", "Notebook: Move Cell Down", ""),
    ("notebook.cell.split", "Notebook: Split Cell", ""),
    (
        "notebook.cell.joinAbove",
        "Notebook: Join With Previous Cell",
        "",
    ),
    (
        "notebook.cell.joinBelow",
        "Notebook: Join With Next Cell",
        "",
    ),
    (
        "notebook.cell.joinSelected",
        "Notebook: Join Selected Cells",
        "",
    ),
    (
        "notebook.cell.changeToCode",
        "Notebook: Change Cell to Code",
        "",
    ),
    (
        "notebook.cell.changeToMarkdown",
        "Notebook: Change Cell to Markdown",
        "",
    ),
    (
        "notebook.cell.changeLanguage",
        "Notebook: Change Cell Language",
        "",
    ),
    (
        detection::DETECT_CELL,
        "Notebook: Accept Detected Language for Cell",
        "",
    ),
    (
        "notebook.cell.clearOutputs",
        "Notebook: Clear Cell Outputs",
        "",
    ),
    (
        "notebook.clearAllCellsOutputs",
        "Notebook: Clear All Outputs",
        "",
    ),
    (
        "notebook.cell.collapseCellInput",
        "Notebook: Collapse Cell Input",
        "",
    ),
    (
        "notebook.cell.expandCellInput",
        "Notebook: Expand Cell Input",
        "",
    ),
    (
        "notebook.cell.collapseCellOutput",
        "Notebook: Collapse Cell Output",
        "",
    ),
    (
        "notebook.cell.expandCellOutput",
        "Notebook: Expand Cell Output",
        "",
    ),
    (
        "notebook.cell.collapseAllCellInputs",
        "Notebook: Collapse All Cell Inputs",
        "",
    ),
    (
        "notebook.cell.expandAllCellInputs",
        "Notebook: Expand All Cell Inputs",
        "",
    ),
    (
        "notebook.cell.collapseAllCellOutputs",
        "Notebook: Collapse All Cell Outputs",
        "",
    ),
    (
        "notebook.cell.expandAllCellOutputs",
        "Notebook: Expand All Cell Outputs",
        "",
    ),
    ("insertSnippet", "Snippets: Expand Name", ""),
    (snippet_files::INSERT, "Snippets: Insert Snippet", ""),
    (
        snippet_files::SURROUND,
        "Snippets: Surround with Snippet…",
        "",
    ),
    (snippet_files::FILL, "Snippets: Fill File with Snippet", ""),
    (snippet_files::OPEN, "Snippets: Configure Snippets", ""),
    (
        "notebook.cell.toggleOutputs",
        "Notebook: Toggle Outputs",
        "",
    ),
    (
        "notebook.cell.toggleOutputScrolling",
        "Notebook: Toggle Scroll Cell Output",
        "",
    ),
    (
        "notebook.cell.toggleLineNumbers",
        "Notebook: Show Cell Line Numbers",
        "",
    ),
    (
        "notebook.toggleLineNumbers",
        "Notebook: Toggle Notebook Line Numbers",
        "",
    ),
    (
        "notebook.toggleCellToolbarPosition",
        "Notebook: Toggle Cell Toolbar Position",
        "",
    ),
    (
        "workbench.notebook.layout.select",
        "Notebook: Select between Notebook Layouts",
        "",
    ),
    (
        "workbench.notebook.layout.configure",
        "Notebook: Customize Notebook Layout",
        "",
    ),
    (
        "workbench.notebook.layout.configure.editorTitle",
        "Notebook: Customize Notebook Layout",
        "",
    ),
    (
        "workbench.notebook.layout.webview.reset",
        "Notebook: Reset Notebook Webview",
        "",
    ),
    ("notebook.setProfile", "Set Profile", ""),
    (
        "notebook.toggleLineNumbersFromEditorTitle",
        "Notebook: Toggle Notebook Line Numbers",
        "",
    ),
    (
        "notebook.toggleCellToolbarPositionFromEditorTitle",
        "Notebook: Toggle Cell Toolbar Position",
        "",
    ),
    (
        "breadcrumbs.toggleFromEditorTitle",
        "Notebook: Toggle Breadcrumbs",
        "",
    ),
    (
        "notebook.focusNextEditor",
        "Notebook: Focus Next Cell Editor",
        "",
    ),
    (
        "notebook.focusPreviousEditor",
        "Notebook: Focus Previous Cell Editor",
        "",
    ),
    ("notebook.focusTop", "Notebook: Focus First Cell", ""),
    ("notebook.focusBottom", "Notebook: Focus Last Cell", ""),
    (
        "notebook.cell.cursorPageUp",
        "Notebook: Cell Cursor Page Up",
        "",
    ),
    (
        "notebook.cell.cursorPageUpSelect",
        "Notebook: Cell Cursor Page Up Select",
        "",
    ),
    (
        "notebook.cell.cursorPageDown",
        "Notebook: Cell Cursor Page Down",
        "",
    ),
    (
        "notebook.cell.cursorPageDownSelect",
        "Notebook: Cell Cursor Page Down Select",
        "",
    ),
    (
        "notebook.cell.focusInOutput",
        "Notebook: Focus In Active Cell Output",
        "",
    ),
    (
        "notebook.cell.focusOutOutput",
        "Notebook: Focus Out Active Cell Output",
        "",
    ),
    ("notebook.diff.switchToText", "Open Text Diff Editor", ""),
    ("notebook.diff.openFile", "Open File", ""),
    ("notebook.diff.action.next", "Show Next Change", "alt-f3"),
    (
        "notebook.diff.action.previous",
        "Show Previous Change",
        "shift-alt-f3",
    ),
    ("notebook.diff.showOutputs", "Show Outputs Differences", ""),
    (
        "notebook.diff.showMetadata",
        "Show Metadata Differences",
        "",
    ),
    ("notebook.diff.inline.toggle", "Toggle Inline View", ""),
    (
        "notebook.diff.cell.toggleCollapseUnchangedRegions",
        "Toggle Collapse Unchanged Regions",
        "",
    ),
    (
        "notebook.toggle.diff.cell.ignoreTrimWhitespace",
        "Show Leading/Trailing Whitespace Differences",
        "",
    ),
    (
        "notebook.diff.cell.switchOutputRenderingStyleToText",
        "Switch Output Rendering",
        "",
    ),
    (
        "notebook.diffEditor.showUnchangedCells",
        "Show Unchanged Cells",
        "",
    ),
    (
        "notebook.diffEditor.hideUnchangedCells",
        "Hide Unchanged Cells",
        "",
    ),
    ("notebook.diffEditor.2.goToCell", "Go To Cell", ""),
    ("notebook.diffEditor.2.cell.revertInput", "Revert Input", ""),
    (
        "notebook.diffEditor.2.cell.revertOutputs",
        "Revert Outputs",
        "",
    ),
    (
        "notebook.diffEditor.2.cell.revertMetadata",
        "Revert Metadata",
        "",
    ),
    ("notebook.diff.cell.revertInput", "Revert Input", ""),
    ("notebook.diff.cell.revertOutputs", "Revert Outputs", ""),
    ("notebook.diff.cell.revertMetadata", "Revert Metadata", ""),
    (
        "notebook.diff.revertMetadata",
        "Revert Notebook Metadata",
        "",
    ),
    (
        "notebook.clearNotebookKernelsMRUCache",
        "Developer: Clear Notebook Kernels MRU Cache",
        "",
    ),
    (
        "notebook.centerActiveCell",
        "Notebook: Center Active Cell",
        "",
    ),
    ("notebook.cellOutput.copy", "Notebook: Copy Cell Output", ""),
    (
        "notebook.cellOutput.openInTextEditor",
        "Notebook: Open Cell Output in Text Editor",
        "",
    ),
    ("notebook.cellOutput.saveImage", "Notebook: Save Image", ""),
    (
        "notebook.cellOutput.openInOutputPreview",
        "Notebook: Open in Output Preview",
        "",
    ),
    (
        "notebook.cellOuput.showEmptyOutputs",
        "Notebook: Show Empty Outputs",
        "",
    ),
    ("notebook.cell.output.selectAll", "Notebook: Select All", ""),
    (
        "notebook.addFindMatchToSelection",
        "Notebook: Add Selection to Next Find Match",
        "",
    ),
    (
        "notebook.selectAllFindMatches",
        "Notebook: Select All Occurrences of Find Match",
        "",
    ),
    (
        "noteMultiCursor.exit",
        "Notebook: Exit Multi Cursor Mode",
        "",
    ),
    ("noteMultiCursor.deleteLeft", "Notebook: Delete Left", ""),
    ("noteMultiCursor.deleteRight", "Notebook: Delete Right", ""),
    (
        "notebook.cell.openFailureActions",
        "Notebook: Show Cell Failure Actions",
        "",
    ),
    (
        "notebook.output.pickMimetype",
        "Notebook: Change Presentation",
        "",
    ),
    (
        "notebook.saveMimeTypeOrder",
        "Notebook: Save Mimetype Display Order",
        "",
    ),
    ("notebook.fold", "Notebook: Fold Cell", ""),
    ("notebook.unfold", "Notebook: Unfold Cell", ""),
    ("workbench.view.testing", "View: Show Testing", ""),
    ("workbench.panel.testResults", "View: Show Test Results", ""),
    (
        "workbench.panel.testResults.view.focus",
        "Test Results: Focus on Test Results View",
        "",
    ),
    ("testing.runAll", "Test: Run All Tests", "cmd-; a"),
    ("testing.debugAll", "Test: Debug All Tests", "cmd-; cmd-a"),
    (
        "testing.coverageAll",
        "Test: Run All Tests with Coverage",
        "cmd-; cmd-shift-a",
    ),
    (
        "testing.coverageLastRun",
        "Test: Rerun Last Run with Coverage",
        "cmd-; cmd-shift-l",
    ),
    (coverage::OPEN, "Test: Open Coverage", ""),
    (
        coverage::VIEW,
        "Test Coverage: Focus on Test Coverage View",
        "",
    ),
    (
        coverage::INLINE,
        "Test: Toggle Inline Coverage",
        "cmd-; cmd-shift-i",
    ),
    (coverage::TOOLBAR, "Test: Toggle Test Coverage Toolbar", ""),
    (coverage::EXPLORER, "Test: Toggle Coverage in Explorer", ""),
    (coverage::SORT, "Test Coverage: Change Sort Order", ""),
    (
        coverage::COLLAPSE,
        "Test Coverage: Collapse All Coverage",
        "",
    ),
    (coverage::FILTER, "Test: Filter Coverage by Test", ""),
    (
        coverage::FILTER_EDITOR,
        "Test: Filter Coverage by Test in Active Editor",
        "",
    ),
    (coverage::CLEAR_FILTER, "Test: Clear Coverage Filter", ""),
    (coverage::CLOSE, "Test: Close Test Coverage", ""),
    (coverage::NEXT, "Test: Go to Next Uncovered Line", "alt-f9"),
    (
        coverage::PREVIOUS,
        "Test: Go to Previous Uncovered Line",
        "shift-alt-f9",
    ),
    ("testing.refreshTests", "Test: Refresh Tests", "cmd-; cmd-r"),
    (test_view::CANCEL_REFRESH, "Test: Cancel Test Refresh", ""),
    (test_view::FOCUS, "Testing: Focus on Test Explorer View", ""),
    ("testing.runSelected", "Test: Run Tests", ""),
    ("testing.debugSelected", "Test: Debug Tests", ""),
    (
        "testing.coverageSelected",
        "Test: Run Tests with Coverage",
        "",
    ),
    ("testing.runUsing", "Execute Using Profile...", ""),
    (
        "testing.toggleContinuousRunForTest",
        "Turn on Continuous Run",
        "",
    ),
    (
        "testing.continuousRunUsingForTest",
        "Start Continuous Run Using...",
        "",
    ),
    ("testing.hideTest", "Hide Test", ""),
    ("testing.unhideTest", "Unhide Test", ""),
    (test_view::UNHIDE_ALL, "Unhide All Tests", ""),
    ("testing.collapseAll", "Collapse All Tests", ""),
    ("testing.sortByDuration", "Sort by Duration", ""),
    ("testing.sortByLocation", "Sort by Location", ""),
    ("testing.sortByStatus", "Sort by Status", ""),
    ("testing.viewAsList", "View as List", ""),
    ("testing.viewAsTree", "View as Tree", ""),
    (
        "testing.searchForTestExtension",
        "Search for Test Extension",
        "",
    ),
    ("testing.runAtCursor", "Test: Run Test at Cursor", "cmd-; c"),
    (
        "testing.debugAtCursor",
        "Test: Debug Test at Cursor",
        "cmd-; cmd-c",
    ),
    (
        "testing.coverageAtCursor",
        "Test: Run Test at Cursor with Coverage",
        "cmd-; cmd-shift-c",
    ),
    (
        "testing.runCurrentFile",
        "Test: Run Tests in Current File",
        "cmd-; f",
    ),
    (
        "testing.debugCurrentFile",
        "Test: Debug Tests in Current File",
        "cmd-; cmd-f",
    ),
    (
        "testing.coverageCurrentFile",
        "Test: Run Tests with Coverage in Current File",
        "cmd-; cmd-shift-f",
    ),
    ("testing.goToRelatedCode", "Test: Go to Related Code", ""),
    ("testing.goToRelatedTest", "Test: Go to Related Test", ""),
    ("testing.peekRelatedCode", "Test: Peek Related Code", ""),
    ("testing.peekRelatedTest", "Test: Peek Related Test", ""),
    ("testing.run.uri", "Test: Run Tests", ""),
    ("testing.debug.uri", "Test: Debug Tests", ""),
    ("testing.coverage.uri", "Test: Run Tests with Coverage", ""),
    (test_tree::GO_TO, "Test: Go to Test", ""),
    (test_filter::FOCUS, "Test: Filter Tests", ""),
    ("testing.showHistory", "Test: Show Run History", ""),
    (
        "testing.showMostRecentOutput",
        "Test: Show Output",
        "cmd-; cmd-o",
    ),
    ("testing.openOutputPeek", "Test: Peek Output", "cmd-; cmd-m"),
    (
        "testing.goToNextMessage",
        "Test: Go to Next Test Failure",
        "alt-f8",
    ),
    (
        "testing.goToPreviousMessage",
        "Test: Go to Previous Test Failure",
        "shift-alt-f8",
    ),
    (
        "testing.toggleTestingPeekHistory",
        "Test: Toggle Test History in Peek",
        "alt-h",
    ),
    (
        "testing.toggleInlineTestOutput",
        "Test: Toggle Inline Test Output",
        "cmd-; cmd-i",
    ),
    (
        "testing.collapsePeekStack",
        "Test: Collapse Stack Frames",
        "",
    ),
    ("testing.openMessageInEditor", "Test: Open in Editor", ""),
    ("editor.closeTestPeek", "Test: Close Peek", ""),
    (
        "testing.toggleResultsViewLayout",
        "Test: Toggle Tree Position",
        "",
    ),
    ("testing.callStack.run", "Test: Rerun Test", ""),
    ("testing.callStack.debug", "Test: Debug Test", ""),
    ("testing.reRunLastRun", "Test: Rerun Last Run", "cmd-; l"),
    (
        "testing.reRunFailedFromLastRun",
        "Test: Rerun Failed Tests from Last Run",
        "cmd-; e",
    ),
    (
        "testing.debugLastRun",
        "Test: Debug Last Run",
        "cmd-; cmd-l",
    ),
    (
        "testing.debugFailedFromLastRun",
        "Test: Debug Failed Tests from Last Run",
        "cmd-; cmd-e",
    ),
    ("testing.clearTestResults", "Test: Clear All Results", ""),
    ("testing.cancelRun", "Test: Cancel Test Run", "cmd-; cmd-x"),
    (
        "testing.startContinuousRun",
        "Test: Start Continuous Run",
        "",
    ),
    ("testing.stopContinuousRun", "Test: Stop Continuous Run", ""),
    ("debug.view", "View: Run and Debug", "cmd-shift-d"),
    ("debug.start", "Debug: Start Debugging / Continue", "f5"),
    ("debug.run", "Debug: Run Without Debugging", "ctrl-f5"),
    (
        "debug.selectAndStart",
        "Debug: Select and Start Debugging…",
        "",
    ),
    ("debug.selectSession", "Debug: Select Debug Session…", ""),
    ("debug.stopGroup", "Debug: Stop Launch Group", ""),
    ("debug.stop", "Debug: Stop", "shift-f5"),
    ("debug.restart", "Debug: Restart", "cmd-shift-f5"),
    ("debug.disconnect", "Debug: Disconnect", ""),
    (
        "debug.disconnectAndSuspend",
        "Debug: Disconnect and Suspend",
        "",
    ),
    ("debug.terminateThread", "Debug: Terminate Thread", ""),
    ("debug.configure", "Debug: Open 'launch.json'", ""),
    ("debug.addConfiguration", "Debug: Add Configuration…", ""),
    (
        "debug.chooseLaunch",
        "Debug: Debug Launch Configurations",
        "",
    ),
    (
        "debug.installAdditionalDebuggers",
        "Debug: Install Additional Debuggers…",
        "",
    ),
    ("debug.stopAll", "Debug: Stop All Sessions", ""),
    ("debug.nextSession", "Debug: Focus Next Session", ""),
    ("debug.nextThread", "Debug: Focus Next Paused Thread", ""),
    ("debug.loadedSources", "Debug: Open Loaded Script…", ""),
    ("debug.pause", "Debug: Pause", "f6"),
    ("debug.toggle", "Debug: Toggle Breakpoint", "f9"),
    ("debug.functionAdd", "Debug: Add Function Breakpoint…", ""),
    ("debug.condition", "Debug: Add Conditional Breakpoint…", ""),
    ("debug.hitCondition", "Debug: Add or Edit Hit Count…", ""),
    ("debug.logMessage", "Debug: Add Logpoint…", ""),
    (
        "editor.debug.action.triggerByBreakpoint",
        "Debug: Add Triggered Breakpoint…",
        "",
    ),
    (
        "editor.debug.action.editBreakpoint",
        "Debug: Edit Breakpoint",
        "",
    ),
    (
        "editor.debug.action.toggleInlineBreakpoint",
        "Debug: Inline Breakpoint",
        "shift-f9",
    ),
    (
        "editor.debug.action.goToNextBreakpoint",
        "Debug: Go to Next Breakpoint",
        "",
    ),
    (
        "editor.debug.action.goToPreviousBreakpoint",
        "Debug: Go to Previous Breakpoint",
        "",
    ),
    (
        "workbench.debug.viewlet.action.toggleBreakpointsActivatedAction",
        "Debug: Toggle Activate Breakpoints",
        "",
    ),
    (
        "workbench.debug.viewlet.action.enableAllBreakpoints",
        "Debug: Enable All Breakpoints",
        "",
    ),
    (
        "workbench.debug.viewlet.action.disableAllBreakpoints",
        "Debug: Disable All Breakpoints",
        "",
    ),
    (
        "workbench.debug.viewlet.action.removeAllBreakpoints",
        "Debug: Remove All Breakpoints",
        "",
    ),
    (
        "workbench.debug.viewlet.action.addDataBreakpointOnAddress",
        "Debug: Add Data Breakpoint at Address…",
        "",
    ),
    (
        "workbench.debug.viewlet.action.editDataBreakpointOnAddress",
        "Breakpoints: Edit Address…",
        "",
    ),
    ("debug.breakWhenValueIsRead", "Break on Value Read", ""),
    ("debug.breakWhenValueChanges", "Break on Value Change", ""),
    (
        "debug.breakWhenValueIsAccessed",
        "Break on Value Access",
        "",
    ),
    (
        "debug.action.openDisassemblyView",
        "Open Disassembly View",
        "",
    ),
    (
        "debug.action.toggleDisassemblyViewSourceCode",
        "Toggle Source Code in Disassembly View",
        "",
    ),
    ("editor.debug.action.copyAddress", "Copy Address", ""),
    (
        "workbench.debug.viewlet.action.viewMemory",
        "View Binary Data",
        "",
    ),
    (
        "debug.toggleExceptionBreakpoints",
        "Debug: Toggle Exception Breakpoints",
        "",
    ),
    (
        "workbench.debug.viewlet.action.toggleBreakpointsPresentation",
        "Debug: Toggle Breakpoints View Presentation",
        "",
    ),
    (
        "editor.debug.action.closeExceptionWidget",
        "Close Exception Widget",
        "",
    ),
    (debug::edit::ACCEPT, "Accept Breakpoint", ""),
    (debug::edit::CLOSE, "Close Breakpoint Widget", ""),
    ("debug.editBreakpointMode", "Breakpoints: Edit Mode…", ""),
    (
        "workbench.debug.viewlet.action.reapplyBreakpointsAction",
        "Debug: Reapply All Breakpoints",
        "",
    ),
    (
        "debug.enableOrDisableBreakpoint",
        "Debug: Enable or Disable Breakpoint",
        "",
    ),
    (
        "debug.toggleBreakpoint",
        "Breakpoints: Toggle Breakpoint",
        "",
    ),
    (
        "debug.removeBreakpoint",
        "Breakpoints: Remove Breakpoint",
        "",
    ),
    (
        "debug.openBreakpointToSide",
        "Breakpoints: Open to the Side",
        "",
    ),
    ("debug.editBreakpoint", "Breakpoints: Edit Condition…", ""),
    (
        "debug.editFunctionBreakpoint",
        "Breakpoints: Edit Function Condition…",
        "",
    ),
    (
        "debug.editFunctionBreakpointHitCount",
        "Breakpoints: Edit Hit Count…",
        "",
    ),
    ("debug.next", "Debug: Step Over", "f10"),
    ("debug.stepIn", "Debug: Step Into", "f11"),
    ("debug.stepOut", "Debug: Step Out", "shift-f11"),
    ("debug.stepBack", "Debug: Step Back", ""),
    ("debug.reverseContinue", "Debug: Reverse Continue", ""),
    (
        "debug.stepIntoTarget",
        "Debug: Step Into Target…",
        "cmd-f11",
    ),
    ("debug.runToCursor", "Debug: Run to Cursor", ""),
    ("debug.jumpToCursor", "Debug: Jump to Cursor", ""),
    ("debug.restartFrame", "Debug: Restart Frame", ""),
    (
        "debug.callStackTop",
        "Debug: Navigate to Top of Call Stack",
        "",
    ),
    (
        "debug.callStackBottom",
        "Debug: Navigate to Bottom of Call Stack",
        "",
    ),
    ("debug.callStackUp", "Debug: Navigate Up Call Stack", ""),
    ("debug.callStackDown", "Debug: Navigate Down Call Stack", ""),
    (
        "debug.console",
        "Debug Console: Focus on Debug Console View",
        "",
    ),
    (
        "debug.toggleConsole",
        "View: Toggle Debug Console",
        "cmd-shift-y",
    ),
    ("debug.selectConsole", "Debug: Select Debug Console", ""),
    ("debug.nextConsole", "Debug: Focus Next Debug Console", ""),
    (
        "debug.prevConsole",
        "Debug: Focus Previous Debug Console",
        "",
    ),
    ("debug.clearConsole", "Debug Console: Clear Console", ""),
    ("debug.copyConsole", "Debug Console: Copy All", ""),
    ("debug.replCopy", "Debug Console: Copy", ""),
    ("debug.replPaste", "Debug Console: Paste", ""),
    ("debug.collapseRepl", "Debug Console: Collapse All", ""),
    ("repl.action.acceptInput", "Debug Console: Accept Input", ""),
    (repl::FILTER, "Debug Console: Focus Filter", ""),
    (repl::FIND, "Debug Console: Focus Find", ""),
    (
        "debug.toggleReplIgnoreFocus",
        "View: Toggle Debug Console",
        "",
    ),
    ("debug.watchAdd", "Debug: Add Watch Expression…", ""),
    (
        "debug.watchClear",
        "Debug: Remove All Watch Expressions",
        "",
    ),
    ("debug.watchRefresh", "Debug: Refresh Watch Expressions", ""),
    (
        "editor.debug.action.selectionToWatch",
        "Debug: Add to Watch",
        "",
    ),
    (
        "editor.debug.action.selectionToRepl",
        "Debug: Evaluate in Debug Console",
        "",
    ),
    (
        "workbench.debug.action.focusVariablesView",
        "Run and Debug: Focus on Variables View",
        "",
    ),
    (
        "workbench.debug.action.focusWatchView",
        "Run and Debug: Focus on Watch View",
        "",
    ),
    (
        "workbench.debug.action.focusCallStackView",
        "Run and Debug: Focus on Call Stack View",
        "",
    ),
    (
        "workbench.debug.action.focusBreakpointsView",
        "Run and Debug: Focus on Breakpoints View",
        "",
    ),
    (
        "workbench.debug.loadedScriptsView.focus",
        "Run and Debug: Focus on Loaded Scripts View",
        "",
    ),
    ("loadedScripts.collapse", "Loaded Scripts: Collapse All", ""),
    ("callStack.collapse", "Call Stack: Collapse All", ""),
    (
        "workbench.debug.viewlet.action.copyValue",
        "Variables: Copy Value",
        "",
    ),
    (
        "debug.copyEvaluatePath",
        "Variables: Copy as Expression",
        "",
    ),
    ("debug.addToWatchExpressions", "Variables: Add to Watch", ""),
    ("debug.setVariable", "Variables: Set Value…", ""),
    ("variables.collapse", "Variables: Collapse All", ""),
    ("debug.setWatchExpression", "Watch: Set Value…", ""),
    ("debug.renameWatchExpression", "Watch: Edit Expression…", ""),
    (
        "debug.removeWatchExpression",
        "Watch: Remove Expression",
        "",
    ),
    ("debug.copyWatchExpression", "Watch: Copy Expression", ""),
    (
        "workbench.debug.viewlet.action.copyAllWatchExpressions",
        "Watch: Copy All",
        "",
    ),
    ("watch.collapse", "Watch: Collapse All", ""),
    ("debug.copyStackTrace", "Call Stack: Copy Call Stack", ""),
    ("debug.showHover", "Debug: Show Hover", ""),
    ("debug.evaluate", "Debug: Evaluate Expression…", ""),
    (
        frame::FULL_SCREEN,
        "View: Toggle Full Screen",
        if cfg!(target_os = "macos") {
            "ctrl-cmd-f"
        } else {
            "f11"
        },
    ),
    (frame::MENU_BAR, "View: Toggle Menu Bar", ""),
    (frame::bar::SHOW, "Show Custom Title Bar", ""),
    (frame::bar::HIDE, "Hide Custom Title Bar", ""),
    (
        frame::bar::HIDE_FULL,
        "Hide Custom Title Bar In Full Screen",
        "",
    ),
    (frame::bar::TOGGLE, "Custom Title Bar", ""),
    (frame::bar::MENU_HIDE, "Hide Custom Title Bar", ""),
    (
        frame::bar::MENU_HIDE_FULL,
        "Hide Custom Title Bar In Full Screen",
        "",
    ),
    ("toggle.window.commandCenter", "Command Center", ""),
    (
        "toggle.workbench.navigationControl.enabled",
        "Navigation Controls",
        "",
    ),
    ("toggle.workbench.experimental.share.enabled", "Share", ""),
    (
        "toggle.workbench.layoutControl.enabled",
        "Layout Controls",
        "",
    ),
    (
        "toggle.workbench.notifications.showInTitleBar",
        "Notifications",
        "",
    ),
    (
        "toggle.workbench.browser.showInTitleBar",
        "Integrated Browser",
        "",
    ),
    (frame::ZOOM_IN, "View: Zoom In", "cmd-="),
    (frame::ZOOM_OUT, "View: Zoom Out", "cmd--"),
    (frame::ZOOM_RESET, "View: Reset Zoom", ""),
    (
        frame::on_top::TOGGLE,
        "View: Toggle Window Always on Top",
        "",
    ),
    (frame::on_top::ON, "View: Turn On Always on Top", ""),
    (frame::on_top::OFF, "View: Turn Off Always on Top", ""),
    (frame::tabs::NEW, "New Window Tab", ""),
    (frame::tabs::PREVIOUS, "Show Previous Window Tab", ""),
    (frame::tabs::NEXT, "Show Next Window Tab", ""),
    (frame::tabs::MOVE, "Move Window Tab to New Window", ""),
    (frame::tabs::MERGE, "Merge All Windows", ""),
    (frame::tabs::BAR, "Toggle Window Tabs Bar", ""),
    (frame::ABOUT, "Help: About", ""),
    (help::GUIDE, "Help: Documentation", ""),
    (
        help::KEYS,
        "Help: Keyboard Shortcuts Reference",
        "cmd-k cmd-r",
    ),
    (help::VIDEOS, "Help: Video Tutorials", ""),
    (help::TIPS, "Help: Tips and Tricks", ""),
    (help::REQUESTS, "Help: Search Feature Requests", ""),
    (help::LICENSE, "Help: View License", ""),
    (windows::NEW, "File: New Window", "cmd-shift-n"),
    (windows::CLOSE_FOLDER, "File: Close Folder", "cmd-k f"),
    (windows::CLOSE_REMOTE, "Remote: Close Remote Connection", ""),
    (distant::menu::SHOW, "Remote: Show Remote Menu", "cmd-alt-o"),
    (distant::menu::RETRY, "Remote: Retry Connection", ""),
    (windows::CLOSE, "File: Close Window", "cmd-shift-w"),
    (windows::CLOSE_OTHERS, "File: Close Other Windows", ""),
    (
        shell_command::INSTALL,
        "Shell Command: Install 'code-gpui' command in PATH",
        "",
    ),
    (
        shell_command::UNINSTALL,
        "Shell Command: Uninstall 'code-gpui' command from PATH",
        "",
    ),
    (
        file_commands::REVEAL_DATA,
        "Developer: Reveal User Data Folder",
        "",
    ),
    (windows::RELOAD, "Developer: Reload Window", ""),
    (
        windows::RELOAD_PLAIN,
        "Developer: Reload with Extensions Disabled",
        "",
    ),
    (windows::SWITCH, "View: Switch Window...", ""),
    (windows::QUICK_SWITCH, "View: Quick Switch Window...", ""),
    (window_focus::FOCUS, "View: Focus Window", ""),
    (window_focus::MAIN, "View: Switch to Main Window", ""),
    (
        window_focus::BLUR,
        "Remove keyboard focus from focused element",
        "",
    ),
    (windows::TOGGLE_QUESTION, "File: Confirm Before Close", ""),
    (windows::QUIT, "File: Exit", ""),
    (updates::CHECK, "Code GPUI: Check for Updates...", ""),
    (updates::DOWNLOAD, "Code GPUI: Download Update", ""),
    (updates::INSTALL, "Code GPUI: Install Update", ""),
    (updates::RESTART, "Code GPUI: Restart to Update", ""),
    (updates::NOTES, "Code GPUI: Show Release Notes", ""),
    (updates::INFO, "Developer: Show Update Info", ""),
    (updates::PAGE, "Download Code GPUI", ""),
    (updates::CHECK_NOW, "Check for Updates...", ""),
    (updates::DOWNLOAD_NOW, "Download Update", ""),
    (updates::INSTALL_NOW, "Install Update...", ""),
    (updates::RESTART_NOW, "Restart to Update", ""),
    (updates::NEW_NOTES, "Show Update Release Notes", ""),
    (updates::INDICATOR, "Update", ""),
];

#[derive(PartialEq, Clone, Copy, Debug)]
enum Sidebar {
    Empty,
    Explorer,
    Hierarchy,
    Search,
    Git,
    Debug,
    Extensions,
    Testing,
    /// Views of extensions. `view_locations` knows which.
    Views,
}
#[derive(PartialEq, Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
enum Bottom {
    Problems,
    Comments,
    Output,
    Tasks,
    Debug,
    Terminal,
    TestResults,
    /// Views of extensions. `view_locations` knows which.
    Views,
    RefactorPreview,
    Ports,
}

#[derive(Clone, Copy)]
enum Resize {
    /// Between a test result and the tree beside it.
    Results,
    /// Between two views of a container. `view_locations` has the rest.
    Pane,
    /// A side of the device that shows a page.
    Device(browsers::Drag),
    Minimap(minimap::Drag),
    Center(centered::Drag),
    /// Between the halves of a tab.
    Halves(u64),
    /// Between the sides of a comparison.
    Sides(diff::sash::Drag),
    /// Between the editors of a merge.
    Merge(source_control::merge::sizes::Drag),
    /// Between the changes of several files and their list.
    Contents(diff::many::contents::Drag),
    DebugToolbar {
        offset_x: f32,
        offset_y: f32,
    },
    Terminal {
        left: terminals::Id,
        right: terminals::Id,
        start: f32,
        origin: f32,
    },
    TerminalList {
        start: f32,
        origin: f32,
    },
    /// The inner edge of a side bar, and how wide that was before.
    Side(view_locations::Side, f32),
    Divider {
        gap: usize,
        /// The one in the same line that moves with it.
        twin: Option<usize>,
        stacked: bool,
        offset: f32,
        length: f32,
    },
    Panel(panel_position::Drag),
    Peek(peek::Drag),
    Section(explorer::sections::Drag),
    /// Between two shelves of the Extensions view.
    Extensions,
    Graph(graph::Drag),
}

struct WebPane {
    _focus_subscription: Option<gpui::Subscription>,
    view_id: Option<String>,
    serializer: Option<String>,
    restoring: bool,
    view_type: Option<String>,
    id: String,
    title: String,
    description: Option<String>,
    badge: Option<host::ViewBadge>,
    icon: file_icons::PanelIcon,
    panel: Panel,
    access: crate::webview::Access,
    html: String,
    searchable: bool,
    find: Option<webviews::Find>,
}
enum Tab {
    Terminal(terminals::editor::Page),
    Browser(Box<browsers::Page>),
    Search(Box<search_editor::Editor>),
    Doc(Box<Document>),
    Linked(Box<linked::View>),
    Virtual(Box<virtual_editor::ProviderTab>),
    Diff(Box<diff::DiffEditor>, u64),
    /// The changes of several files.
    Changes(Box<diff::many::Page>),
    Extension(Box<details::ExtensionPage>),
    Settings(Box<settings::Page>),
    Shortcuts(Box<menus::shortcuts::Page>),
    Profiles(Box<profiles::page::Page>),
    Tool(Box<developer::tool::Tool>),
    Web(Box<WebPane>),
    Custom(Box<custom::CustomEditor>),
    Notebook(Box<notebook::Notebook>),
    /// Another editor of a notebook, which follows the one in use.
    Twin(Box<notebook::Notebook>),
    /// A file that can't be shown as text.
    Unopened(Box<unopened::Page>),
    Image(Box<media::Page>),
    /// Two pictures side by side.
    Images(Box<media::pair::Pair>),
    /// The pictures of a folder.
    Carousel(Box<media::browse::Page>),
}
impl Tab {
    fn editor(&self) -> Option<&Entity<EditorState>> {
        match self {
            Self::Linked(view) => Some(&view.editor),
            Self::Virtual(doc) => Some(&doc.editor),
            _ => self.own_text().map(|doc| &doc.editor),
        }
    }
    fn doc(&self) -> Option<&Document> {
        match self {
            Self::Doc(doc) => Some(doc),
            Self::Custom(editor) => editor.document.as_deref(),
            Self::Diff(..)
            | Self::Changes(_)
            | Self::Linked(_)
            | Self::Virtual(_)
            | Self::Terminal(_)
            | Self::Browser(_)
            | Self::Search(_)
            | Self::Web(_)
            | Self::Notebook(_)
            | Self::Twin(_)
            | Self::Extension(_)
            | Self::Shortcuts(_)
            | Self::Tool(_)
            | Self::Unopened(_)
            | Self::Profiles(_)
            | Self::Image(_)
            | Self::Images(_)
            | Self::Carousel(_)
            | Self::Settings(_) => None,
        }
    }
    fn title(&self) -> &str {
        match self {
            Self::Doc(doc) => &doc.title,
            Self::Linked(view) => &view.title,
            Self::Diff(editor, _) => &editor.title,
            Self::Changes(page) => page.title(),
            Self::Virtual(doc) => &doc.title,
            Self::Extension(page) => &page.title,
            Self::Settings(_) => say("Settings"),
            Self::Shortcuts(_) => say("Keyboard Shortcuts"),
            Self::Profiles(_) => say("Profiles"),
            Self::Tool(page) => page.title(),
            Self::Search(page) => &page.title,
            Self::Web(view) => &view.title,
            Self::Terminal(page) => &page.title,
            Self::Browser(page) => page.label(),
            Self::Notebook(book) | Self::Twin(book) => &book.title,
            Self::Custom(editor) => &editor.pane.title,
            Self::Unopened(page) => &page.title,
            Self::Image(page) => &page.title,
            Self::Images(pair) => &pair.title,
            Self::Carousel(_) => media::carousel::TITLE,
        }
    }
    fn dirty(&self) -> bool {
        matches!(self, Self::Virtual(doc) if doc.dirty())
            || matches!(self, Self::Linked(view) if view.dirty)
            || matches!(self, Self::Search(page) if page.dirty)
            || self.doc().is_some_and(Document::dirty)
            || matches!(self, Self::Custom(page) if page.document.is_none() && page.dirty)
            || self.book().is_some_and(|book| book.dirty)
    }
}

struct StatusItem {
    entry: host::StatusEntry,
    glyphs: BTreeMap<char, Vec<u8>>,
}

pub struct Workbench {
    activity: activity::Activity,
    selection_input: selection_input::Input,
    word_locales: word_locales::State,
    cursor_goals: BTreeMap<String, cursor_motion::Memory>,
    column_selections: BTreeMap<String, cursor_motion::column_select::Memory>,
    focus: FocusHandle,
    auxiliary: auxiliary::State,
    parts: parts::Parts,
    managed: managed::State,
    metered: metered::State,
    arrangement: arrangement::Arrangement,
    workspace: Workspace,
    folder_changes: projects::FolderChanges,
    tabs: Vec<Tab>,
    cli_wait: Option<wait::Wait>,
    /// Programs of the other computer that wait for some of the editors.
    waits_there: Vec<wait::Wait>,
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    routes: routing::State,
    app_links: app_links::Links,
    last_tabs: Option<Value>,
    viewports: BTreeMap<String, view::viewport::Measurement>,
    more: more_editors::MoreEditors,
    saves: saving::Saves,
    held: held::Texts,
    settings: settings::Settings,
    profiles: profiles::Current,
    session: Option<std::sync::Arc<session::Store>>,
    saved_as: Option<windows::SavedAs>,
    pending_webviews: Vec<session::WebviewDraft>,
    progress: BTreeMap<u64, host::Progress>,
    views: Vec<WebPane>,
    trees: Vec<(host::Tree, UniformListScrollHandle)>,
    tree_keys: tree_keys::TreeKeys,
    lists: list_extras::Lists,
    version: u64,
    groups: groups::Groups,
    active: usize,
    untitled: usize,
    walk: Option<editor_walk::Walk>,
    names: tab_names::Names,
    // When the mouse wheel last opened another tab.
    tab_wheel: Option<std::time::Instant>,
    drop_target: Option<view::drop_area::Target>,
    /// A tab that is dragged and not above this window right now.
    tab_outside: Option<view::tab_drag::TabDrag>,
    drag_outside: Option<view::group_drag::Outside>,
    /// What opens if a drag stays there.
    rest: view::rest::Rest,
    /// What the host knows about the editors of other groups.
    group_titles: Option<Value>,
    /// Whether comparisons wrap. Files have a choice of their own.
    wrap: bool,
    editor_zoom: i8,
    /// The names of files that extensions read as notebooks.
    notebook_files: serde_json::Map<String, Value>,
    closed_editors: reopen::History,
    kept_undo: kept_undo::Closed,
    view_states: view_states::Views,
    comparing: comparing::State,
    linked_undo: undo_all::Linked,
    unopened: unopened::State,
    awaited: custom::awaited::Awaited,
    drafts: notebook::Drafts,
    media: media::State,
    modal: modal::Modal,
    halves: Vec<halves::Half>,
    guides: walkthroughs::Guides,
    updates: updates::Shown,
    editor_types: Vec<host::EditorType>,
    navigation: navigation::Navigation,
    limit: editor_limit::Limit,
    guesses: encoding::guess::Guesses,
    tab_focus: tab_focus::TabFocus,
    searches: page_searches::Searches,
    runs: run_commands::Runs,
    scroll_lock: scroll_lock::ScrollLock,
    detection: detection::Detection,
    sashes: view::sash::Sashes,
    splits: diff::sash::Splits,
    grips: view::grips::Grips,
    signals: signals::Signals,
    accessible: accessible_view::State,
    reading: reading::State,
    finders: finder::Finders,
    goto: goto::Goto,
    peek: Option<peek::Peek>,
    peek_layout: peek::Layout,
    frame: frame::Frame,
    menu_bar: view::menu_bar::MenuBar,
    sidebar: Sidebar,
    sidebar_visible: bool,
    sidebar_width: f32,
    centered: centered::Mode,
    zen: zen::State,
    accounts: accounts::State,
    expanded: bool,
    bottom: Bottom,
    bottom_visible: bool,
    bottom_height: f32,
    panel_placement: panel_position::Placement,
    secondary: secondary::Secondary,
    view_locations: view_locations::Locations,
    page_files: webviews::Files,
    empty_views: empty_view::Contents,
    /// The texts above the rows of trees, by their views.
    tree_messages: BTreeMap<String, view::tree_message::Message>,
    tips: view::rich_tip::RichTips,
    resizing: Option<Resize>,
    tasks: tasks::Tasks,
    terminals: terminals::Terminals,
    git: source_control::Repository,
    git_folders: source_control::GitFolders,
    git_fetching: source_control::syncing::Fetching,
    repositories: source_control::repositories::Repositories,
    graph: graph::Graph,
    working_sets: session::WorkingSets,
    scm: source_control::Providers,
    git_commit: source_control::CommitBox,
    git_api: source_control::api::Api,
    git_helpers: source_control::helper::Helpers,
    git_limits: source_control::limits::Limits,
    git_working: source_control::working::Working,
    git_update: Option<PathBuf>,
    changes: source_control::changes::Changes,
    git_diff: Option<Task<()>>,
    git_merges: BTreeMap<u64, source_control::merge::MergeEditor>,
    waiting_merges: BTreeMap<u64, source_control::merge::kept::Waiting>,
    debug: debug::Debugger,
    repl: repl::Repl,
    comments: comment_threads::State,
    testing: host::testing::Snapshot,
    coverage: coverage::Coverage,
    git_task: Option<Task<()>>,
    explorer: explorer::Explorer,
    tree_scroll: UniformListScrollHandle,
    gallery: gallery::Gallery,
    search: search::Search,
    found: search::list::List,
    query: Entity<InputState>,
    completion: completions::Completions,
    hovers: hovers::Hovers,
    colors: colors::Colors,
    code_actions: code_actions::CodeActions,
    action_list: action_list::ActionList,
    inline: inline::Inline,
    signatures: signatures::Signatures,
    smart_select: smart_select::SmartSelect,
    layers: layers::Layers,
    folding: folding::Folding,
    sticky: sticky::Sticky,
    large_files: large_files::LargeFiles,
    lenses: lenses::Lenses,
    line_hints: line_hints::LineHints,
    insets: insets::Insets,
    links: document_links::DocumentLinks,
    highlights: highlights::Highlights,
    linked_editing: linked_editing::LinkedEditing,
    picker: Option<Picker>,
    symbol_session: u64,
    hierarchy: Option<hierarchy::View>,
    choices: Vec<Choice>,
    selected: usize,
    quick: quick_access::Quick,
    quick_files: std::sync::Arc<Vec<quick_access::files::Known>>,
    choice_scroll: UniformListScrollHandle,
    language: language::Language,
    extension_paste: paste::ExtensionPaste,
    host: Option<Host>,
    host_task: Option<Task<()>>,
    extension_paths: Vec<PathBuf>,
    installed: Vec<PathBuf>,
    disable_extensions: bool,
    trust: trust::State,
    distant: distant::State,
    browsers: browsers::State,
    gutters: scm_gutter::Gutters,
    quick_diff: Option<quick_diff::QuickDiff>,
    rights: diff::right::Rights,
    decorations: decorations::Decorations,
    file_decorations: file_decorations::Files,
    git_marks: source_control::marks::Marks,
    ignored_names: source_control::marks::Ignored,
    #[cfg(feature = "smoke")]
    encoding_bounds: Option<gpui::Bounds<gpui::Pixels>>,
    #[cfg(feature = "smoke")]
    eol_bounds: Option<gpui::Bounds<gpui::Pixels>>,
    blame: blame::LineBlame,
    sections: explorer::sections::Sections,
    open_editors: open_editors::OpenEditors,
    outline: outline::Outline,
    crumbs: crumbs::Crumbs,
    timeline: timeline::Timeline,
    variables: notebook::Variables,
    local_history: local_history::Memory,
    contributions: menus::Contributions,
    color_themes: color_themes::State,
    formatters: host::Formatters,
    developer: developer::Developer,
    contributed_themes: Vec<theme::ColorTheme>,
    themes: Vec<theme::ColorTheme>,
    icon_preview: Option<(file_icons::Kind, Option<String>)>,
    file_icons: file_icons::FileIcons,
    product_icons: file_icons::ProductIcons,
    extensions: Vec<host::Extension>,
    extension_runtime: BTreeMap<String, host::ExtensionRuntime>,
    builtin_commands: Vec<host::Contribution>,
    preferences: Vec<host::Preference>,
    /// The extensions that changed defaults, in the places of the settings.
    default_sources: Value,
    comment_syntax: BTreeMap<String, host::CommentSyntax>,
    bracket_pairs: BTreeMap<String, Vec<[String; 2]>>,
    brackets: brackets::Store,
    control_letters: control_letters::Store,
    empty_hint: empty_hint::Store,
    line_ends: line_ends::Store,
    lookalikes: lookalikes::Store,
    language_rules: auto_indent::Languages,
    // The editor and caret of a line break whose change is still to come.
    line_break: Option<(gpui::EntityId, usize)>,
    typing: typing::Typing,
    cursor_blink: view::cursor_layer::Blink,
    cursor_trips: view::cursor_layer::Trips,
    pointer: view::pointer::Pointer,
    echoes: view::selection_layer::Echoes,
    /// What a trackpad moved that is not yet a step of zoom.
    wheel_rest: std::rc::Rc<std::cell::Cell<f32>>,
    motion: scrolling::Motion,
    // Set while the workbench itself sends a key to an editor.
    sends_key: std::rc::Rc<std::cell::Cell<bool>>,
    /// The next copy has colors, whatever the settings say.
    colors_copy: std::cell::Cell<bool>,
    /// What Linux programs get from the middle mouse button.
    selection_watch: clipboard::selected::Watch,
    /// Cells of a notebook that can be pasted.
    copied_cells: notebook::Copied,
    problems: Vec<host::Problem>,
    /// Unused and outdated code. The editor shows it, but no list does.
    quiet_problems: Vec<host::Problem>,
    problem_view: problems::Panel,
    refactor: refactor::Refactor,
    ports: ports::Ports,
    results: test_results::Results,
    test_filter: test_filter::Filter,
    test_tree: test_tree::Tree,
    test_marks: test_marks::Marks,
    test_notes: test_notes::Notes,
    status: Vec<StatusItem>,
    language_status: view::language_status::LanguageStatus,
    output: VecDeque<String>,
    /// What had the keyboard when the window was drawn.
    focused: Option<FocusHandle>,
    /// Whether another window is in front.
    behind: bool,
    channels: output::Channels,
    notices: notices::Notices,
    /// The newest message, for workflows.
    #[cfg(feature = "smoke")]
    toast: Option<(String, String)>,
}

impl Workbench {
    #[cfg(feature = "smoke")]
    pub fn new(launch: Launch, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_with_wait(launch, None, window, cx)
    }

    #[cfg(feature = "smoke")]
    pub fn new_with_wait(
        launch: Launch,
        reply: Option<crate::cli::wait::Reply>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_profile(launch, Default::default(), reply, window, cx)
    }

    pub fn with_profile(
        launch: Launch,
        ask: profiles::Ask,
        reply: Option<crate::cli::wait::Reply>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let profiles = profiles::Current::start(&launch.project, ask, cx);
        let keys = profiles.file(profiles::Part::Keys);
        let developer = developer::Developer::new();
        bound::settle(window, cx);
        toolbars::init(cx);
        diff::many::contents::init(cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let query = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_here(&query, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.query_changed(window, cx);
            }
        })
        .detach();
        let weak = cx.weak_entity();
        sites::settle(weak.clone(), window, cx);
        let id = cx.entity_id().as_u64();
        cx.on_release(move |app, cx| {
            app.auxiliary.release(cx);
            document::languages::forget(id);
            cx.defer(profiles::tidy);
        })
        .detach();
        cx.observe_self(|app, cx| app.settle_windows(cx)).detach();
        window.on_window_should_close(cx, move |window, cx| {
            let Some(view) = weak.upgrade() else {
                return true;
            };
            view.update(cx, |this, cx| this.should_close(window, cx))
        });
        cx.observe_global::<theme::Active>(|this, cx| {
            this.refresh_decorations(cx);
            if this.layers.tokens.enabled {
                this.refresh_layer(|l| &mut l.tokens, true, cx);
            }
            this.repaint_gutters(cx);
            this.sync_debug_markers(cx);
            this.coverage.paint(cx);
            this.refresh_highlights(true, cx);
            this.send_color_theme(cx);
            cx.notify();
        })
        .detach();
        cx.observe_global::<recent::List>(|this, cx| {
            if matches!(this.picker, Some(Picker::Recent)) {
                this.filter(cx);
            } else if this.tabs.is_empty() {
                cx.notify();
            }
        })
        .detach();
        let mut this = Self {
            activity: Default::default(),
            selection_input: Default::default(),
            word_locales: Default::default(),
            cursor_goals: Default::default(),
            column_selections: Default::default(),
            focus,
            auxiliary: Default::default(),
            parts: parts::Parts::new(cx),
            managed: Default::default(),
            metered: Default::default(),
            arrangement: arrangement::Arrangement::load(),
            workspace: Workspace::from_project(launch.project),
            folder_changes: Default::default(),
            tabs: vec![],
            cli_wait: None,
            waits_there: vec![],
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            routes: Default::default(),
            app_links: app_links::Links::new(),
            last_tabs: None,
            viewports: Default::default(),
            more: Default::default(),
            saves: Default::default(),
            held: Default::default(),
            settings: Default::default(),
            profiles,
            session: None,
            pending_webviews: vec![],
            progress: Default::default(),
            views: vec![],
            trees: vec![],
            tree_keys: Default::default(),
            lists: Default::default(),
            version: 0,
            groups: Default::default(),
            active: 0,
            untitled: 0,
            walk: None,
            names: Default::default(),
            tab_wheel: None,
            drop_target: None,
            tab_outside: None,
            drag_outside: None,
            rest: Default::default(),
            group_titles: None,
            scroll_lock: Default::default(),
            detection: Default::default(),
            sashes: Default::default(),
            splits: Default::default(),
            grips: Default::default(),
            wrap: false,
            editor_zoom: 0,
            closed_editors: Default::default(),
            kept_undo: Default::default(),
            view_states: Default::default(),
            comparing: Default::default(),
            linked_undo: Default::default(),
            unopened: Default::default(),
            awaited: Default::default(),
            drafts: Default::default(),
            notebook_files: Default::default(),
            media: Default::default(),
            modal: modal::Modal::new(cx),
            halves: vec![],
            guides: Default::default(),
            updates: Default::default(),
            editor_types: vec![],
            navigation: Default::default(),
            limit: Default::default(),
            guesses: Default::default(),
            tab_focus: Default::default(),
            searches: Default::default(),
            runs: Default::default(),
            signals: Default::default(),
            accessible: Default::default(),
            reading: Default::default(),
            finders: finder::Finders::new(cx),
            goto: Default::default(),
            peek: None,
            peek_layout: peek::Layout::load(),
            frame: frame::Frame::new(cx),
            saved_as: None,
            menu_bar: view::menu_bar::MenuBar::new(cx),
            sidebar: Sidebar::Explorer,
            sidebar_visible: true,
            sidebar_width: 252.,
            centered: Default::default(),
            zen: Default::default(),
            accounts: Default::default(),
            expanded: true,
            bottom: Bottom::Terminal,
            bottom_visible: false,
            bottom_height: panel_position::DEFAULT_HEIGHT,
            panel_placement: Default::default(),
            secondary: Default::default(),
            view_locations: view_locations::Locations::load(),
            page_files: Default::default(),
            empty_views: Default::default(),
            tree_messages: Default::default(),
            tips: Default::default(),
            resizing: None,
            tasks: Default::default(),
            terminals: terminals::Terminals::new(cx),
            git: Default::default(),
            git_folders: Default::default(),
            git_fetching: Default::default(),
            repositories: source_control::repositories::Repositories::new(cx),
            graph: graph::Graph::new(cx),
            working_sets: Default::default(),
            scm: Default::default(),
            git_commit: source_control::CommitBox::new(window, cx),
            git_api: Default::default(),
            git_helpers: Default::default(),
            git_limits: Default::default(),
            git_working: Default::default(),
            git_update: None,
            changes: source_control::changes::Changes::new(cx),
            git_diff: None,
            git_merges: BTreeMap::new(),
            waiting_merges: BTreeMap::new(),
            debug: debug::Debugger::new(cx),
            repl: repl::Repl::new(window, cx),
            comments: comment_threads::State::new(window, cx),
            testing: Default::default(),
            coverage: coverage::Coverage::new(cx),
            git_task: None,
            explorer: explorer::Explorer::new(window, cx),
            tree_scroll: Default::default(),
            gallery: gallery::Gallery::new(window, cx),
            search: search::Search::new(window, cx),
            found: search::list::List::new(cx),
            query,
            completion: completions::Completions::load(),
            hovers: hovers::Hovers::new(cx),
            colors: Default::default(),
            code_actions: Default::default(),
            action_list: Default::default(),
            inline: Default::default(),
            signatures: Default::default(),
            smart_select: Default::default(),
            layers: Default::default(),
            folding: Default::default(),
            sticky: Default::default(),
            large_files: Default::default(),
            lenses: Default::default(),
            line_hints: Default::default(),
            insets: Default::default(),
            links: Default::default(),
            highlights: Default::default(),
            linked_editing: Default::default(),
            picker: None,
            symbol_session: 0,
            hierarchy: None,
            choices: vec![],
            selected: 0,
            quick: quick_access::Quick::load(),
            quick_files: Default::default(),
            choice_scroll: Default::default(),
            language: Default::default(),
            extension_paste: Default::default(),
            host: None,
            host_task: None,
            extension_paths: launch.extensions,
            installed: vec![],
            disable_extensions: launch.disable_extensions,
            trust: trust::State::new(&launch.files),
            distant: Default::default(),
            browsers: Default::default(),
            gutters: Default::default(),
            quick_diff: None,
            rights: Default::default(),
            decorations: Default::default(),
            file_decorations: Default::default(),
            git_marks: Default::default(),
            ignored_names: Default::default(),
            #[cfg(feature = "smoke")]
            encoding_bounds: None,
            #[cfg(feature = "smoke")]
            eol_bounds: None,
            blame: Default::default(),
            sections: explorer::sections::Sections::load(),
            open_editors: open_editors::OpenEditors::new(cx),
            outline: outline::Outline::new(window, cx),
            crumbs: crumbs::Crumbs::new(cx),
            timeline: timeline::Timeline::new(cx),
            variables: notebook::Variables::new(cx),
            local_history: local_history::Memory::new(window, cx),
            contributions: menus::Contributions::new(keys, window, cx),
            color_themes: Default::default(),
            formatters: Default::default(),
            developer,
            contributed_themes: Vec::new(),
            themes: theme::builtins(),
            icon_preview: None,
            file_icons: Default::default(),
            product_icons: Default::default(),
            extensions: vec![],
            extension_runtime: BTreeMap::new(),
            builtin_commands: vec![],
            preferences: vec![],
            default_sources: Value::Null,
            comment_syntax: Default::default(),
            bracket_pairs: Default::default(),
            brackets: Default::default(),
            control_letters: Default::default(),
            empty_hint: Default::default(),
            line_ends: Default::default(),
            lookalikes: Default::default(),
            language_rules: Default::default(),
            typing: Default::default(),
            cursor_blink: Default::default(),
            cursor_trips: Default::default(),
            pointer: Default::default(),
            echoes: Default::default(),
            wheel_rest: Default::default(),
            motion: Default::default(),
            line_break: None,
            sends_key: Default::default(),
            colors_copy: Default::default(),
            selection_watch: Default::default(),
            copied_cells: Default::default(),
            problems: vec![],
            quiet_problems: vec![],
            problem_view: problems::Panel::new(window, cx),
            refactor: refactor::Refactor::new(cx),
            ports: ports::Ports::new(window, cx),
            results: test_results::Results::new(cx),
            test_filter: test_filter::Filter::new(window, cx),
            test_tree: test_tree::Tree::new(cx),
            test_marks: Default::default(),
            test_notes: Default::default(),
            status: Default::default(),
            language_status: view::language_status::LanguageStatus::load(),
            output: Default::default(),
            focused: None,
            behind: false,
            channels: output::Channels::new(window, cx),
            notices: notices::Notices::new(cx),
            #[cfg(feature = "smoke")]
            toast: None,
        };
        this.watch_window(window, cx);
        this.connect(window, cx);
        Self::watch_for_restart(window, cx);
        this.watch_placement(window, cx);
        this.watch_appearance(window, cx);
        this.init_trust(window, cx);
        this.warn_about_rights(cx);
        this.warn_about_folders(cx);
        this.watch_settings(window, cx);
        this.watch_profiles(window, cx);
        this.watch_files(window, cx);
        this.watch_explorer(cx);
        this.watch_there(window, cx);
        this.watch_git(cx);
        this.refresh_git(cx);
        if !this.disable_extensions {
            this.load_extensions(cx);
        }
        this.watch_extension_set(window, cx);
        this.start_language(cx);
        this.refresh_recommendations(cx);
        this.watch_extension_updates(window, cx);
        this.watch_connection(cx);
        this.watch_updates(window, cx);
        Self::observe_zen(window, cx);
        Self::watch_named_layouts(window, cx);
        // What tests leave behind must not come back.
        if crate::cli::session().develop.tests.is_none() {
            this.start_session(window, cx);
        }
        recent::Quiet::begin(&this.workspace.project, cx);
        if let Some(entry) = recent::Entry::project(&this.workspace.project)
            && !projects::untitled::is_untitled(&this.workspace.project)
        {
            this.record_recent(entry, cx);
        }
        // The host also says that no extension provides a folder.
        if this.workspace.project.has_provided()
            || !this.disable_extensions
                && (!this.extension_paths.is_empty()
                    || !this.installed.is_empty()
                    || this.has_script_tabs())
        {
            this.start_first_host(window, cx);
        }
        this.start_host_soon(window, cx);
        this.title(window);
        let files = launch.files.into_iter();
        let files: Vec<_> = files.map(|file| file.of(&this.workspace.schemes)).collect();
        let waits = reply.is_some();
        this.wait_for(&files, reply);
        if files.is_empty() {
            this.open_startup_editor(window, cx);
        }
        let (files, strange) = this.known_startup(files, waits);
        if !strange.is_empty() {
            cx.defer_here(window, |app, w, cx| app.let_in_startup(strange, w, cx));
        }
        for editor in files {
            if !this.open_startup(editor, window, cx) {
                this.cli_wait = None;
            }
        }
        recent::Quiet::set(false, cx);
        this.await_cli_providers(cx);
        this.developer.marks.set(developer::startup::MADE);
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        this.start_routing(cx);
        this
    }

    /// Open what the command line names. Files can turn out to be unreadable.
    fn open_startup(
        &mut self,
        editor: crate::cli::StartupEditor,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match editor {
            crate::cli::StartupEditor::File(path, position) => {
                return self.open_named(&path, position, w, cx);
            }
            crate::cli::StartupEditor::Merge(paths) => {
                let files = [&paths.current, &paths.incoming, &paths.base].map(PathBuf::clone);
                // Files of another computer wait for the connection.
                self.with_newest(&files, w, cx, |app, w, cx| {
                    app.open_cli_merge(*paths, w, cx);
                });
            }
            crate::cli::StartupEditor::Diff(left, right) => {
                let files = [left.clone(), right.clone()];
                self.with_newest(&files, w, cx, |app, w, cx| {
                    app.compare_files(left, right, w, cx);
                });
            }
        }
        true
    }

    fn title(&mut self, window: &mut Window) {
        self.sync_tabs();
        if !self.auxiliary.has(window) {
            window.set_window_edited(self.tabs.iter().any(Tab::dirty));
        }
    }

    fn log(&mut self, text: String) {
        self.log_as(output::INFO, text);
    }

    fn log_as(&mut self, level: usize, text: String) {
        let text = crate::remote::legible(&text);
        self.channels.say(level, &text);
        for line in text.lines() {
            if self.output.len() >= 1000 {
                self.output.pop_front();
            }
            self.output.push_back(line.to_owned());
        }
    }

    fn test_action(&mut self, op: &str, id: Option<&str>, cx: &mut Context<Self>) {
        // The rows and the buttons above them mean the tests that are shown.
        let args = match op {
            "run" | "debug" | "coverage" => json!([{"visible":true}]),
            _ => json!([]),
        };
        self.tell_tests(op, id, args, cx);
    }

    fn tell_tests(&mut self, op: &str, id: Option<&str>, args: Value, cx: &mut Context<Self>) {
        let runs = matches!(
            op,
            "run"
                | "debug"
                | "coverage"
                | "rerun"
                | "failed"
                | "debugAgain"
                | "debugFailed"
                | "coverageAgain"
        );
        let allowed = match runs || matches!(op, "runUsing" | "watch") {
            true => Self::can_start_there,
            false => Self::require_trust_in_folder,
        };
        if self.host.is_some() && allowed(self, cx) {
            if runs || matches!(op, "cancel" | "clear") {
                self.coverage.clear(cx);
            }
            self.send(json!({"type":"testing","op":op,"id":id,"args":args}));
        }
    }

    fn show_side(&mut self, side: Sidebar, window: &mut Window, cx: &mut Context<Self>) {
        if side == Sidebar::Views {
            if let Some(view) = self.view_locations.primary.clone() {
                self.show_view(&view, false, window, cx);
            }
            return;
        }
        let place = self.sidebar_place(side);
        match place {
            view_locations::Side::Secondary => {
                self.secondary.selected = None;
                self.secondary.visible = true;
                self.view_locations.select_secondary(side.builtin());
                self.reveal_secondary_tab();
            }
            view_locations::Side::Panel => {
                self.view_locations.select_panel(side.builtin());
                self.view_locations.panel = None;
                self.bottom = Bottom::Views;
                self.bottom_visible = true;
                self.sync_terminal_selection();
            }
            view_locations::Side::Primary => {
                self.view_locations.select_primary();
                let before = std::mem::replace(&mut self.sidebar, side);
                let shown = std::mem::replace(&mut self.sidebar_visible, true);
                if before != side || !shown {
                    self.leave_view(before, window, cx);
                }
            }
        }
        self.note_view_focus(place);
        self.load_views();
        self.sync_panels();
        self.focus_view(side, place, window, cx);
        if side == Sidebar::Extensions && !self.disable_extensions {
            self.refresh_recommendations(cx);
        }
        if side == Sidebar::Testing {
            self.test_action("open", None, cx);
        }
        if side == Sidebar::Debug {
            self.refresh_launch();
        }
        if side == Sidebar::Git {
            self.refresh_git(cx);
            self.send(json!({"type":"scm", "op":"open"}));
        }
        if side == Sidebar::Explorer {
            self.workspace.refresh();
        }
        cx.notify()
    }

    fn show_bottom(&mut self, tab: Bottom, window: &mut Window, cx: &mut Context<Self>) {
        self.comments.opened |= tab == Bottom::Comments;
        if tab == Bottom::Views {
            return self.show_panel_views(window, cx);
        }
        if tab == Bottom::Output {
            return self.choose_output(self.channels.selected.clone(), false, window, cx);
        }
        if tab == Bottom::Terminal && self.active_terminal().is_none() && !self.tab_waits_there(tab)
        {
            return self.first_panel_shell(window, cx);
        }
        self.focus_tab(tab, window, cx);
        self.raise_tab(tab);
        cx.notify();
    }

    fn command(&mut self, cmd: &Cmd, window: &mut Window, cx: &mut Context<Self>) {
        debug_assert!(
            !self.groups.looking(),
            "a command runs while a window is drawn"
        );
        if self.runs_elsewhere(cmd, window, cx) {
            return;
        }
        self.terminals.note_command(cmd.0);
        if self.search.review.is_some() {
            if cmd.0 == "close" {
                self.replacement_action(replacement::Action::Cancel, window, cx);
            }
            return;
        }
        // A bound Ctrl+Space dispatches the action before key capture.
        if cmd.0 == "complete"
            && let Some(session) = self.rename_session()
        {
            self.request_rename_suggestions(session, false, cx);
            return;
        }
        if cmd.0 == "complete" && self.picker.is_some() {
            self.quick_command(quick_access::keys::HOVER, window, cx);
            return;
        }
        if cmd.0 == "complete" && self.gallery.query.focus_handle(cx).is_focused(window) {
            self.suggest_filters(true, cx);
            return;
        }
        if self.editor_switch_command(cmd.0, window, cx) || self.quick_command(cmd.0, window, cx) {
            return;
        }
        if cmd.0 == arrangement::CUSTOMIZE && matches!(self.picker, Some(Picker::Layout(_))) {
            return self.leave_quick(window, cx);
        }
        if self.picker.is_some() {
            self.dismiss(window, cx);
        }
        if self.quick_diff_refuses(cmd.0, window, cx)
            || self.peek_refuses(cmd.0, window, cx)
            || self.message_refuses(cmd.0, window, cx)
        {
            cx.propagate();
            return;
        }
        if self.chosen_command(cmd.0, window, cx)
            || self.modal_refuses(cmd.0)
            || self.defaults_refuse(cmd.0)
        {
            return;
        }
        if self.distant_refuses(cmd.0, cx) {
            return;
        }
        self.signal_command(cmd.0, cx);
        self.guide_event(&format!("onCommand:{}", cmd.0), cx);
        match cmd.0 {
            id if saving::conflict::handles(id) => self.settle_conflict(id, None, window, cx),
            id if browsers::handles(id) => self.browser_command(id, window, cx),
            clipboard::colored::COPY => self.copy_with_colors(window, cx),
            clipboard::selected::PASTE => self.paste_selected(window, cx),
            id if line_commands::is_command(id) => {
                self.line_command(id, Default::default(), window, cx);
            }
            id if selecting::handles(id) => {
                if let Err(error) = self.selecting_command(id, window, cx) {
                    self.message(
                        "error",
                        format!("Could not change how selections work. {error:#}"),
                        cx,
                    );
                }
            }
            id if multi_cursor::is_command(id) => {
                if !self.read_comparison(id, &Value::Null, window, cx) {
                    self.multi_cursor(id, window, cx);
                }
            }
            id if finder::handles(id) => {
                if !self.find_in_editor(id, &Value::Null, window, cx) {
                    cx.propagate();
                }
            }
            id if webviews::handles(id) => self.page_find(id, window, cx),
            diff::COPY => {
                self.read_comparison(diff::COPY, &Value::Null, window, cx);
            }
            id if editor_commands::handles(id) => {
                self.editor_command(id, &Value::Null, false, window, cx);
            }
            encoding::COMMAND => self.choose_encoding(None, window, cx),
            eol::COMMAND => self.choose_eol(None, window, cx),
            id if indentation::handles(id) => {
                self.indent_command(id, window, cx);
            }
            id if folding::is_command(id) => {
                self.fold_command(id, &Default::default(), window, cx);
            }
            sticky::TOGGLE
            | sticky::FOCUS
            | sticky::NEXT
            | sticky::PREV
            | sticky::GOTO
            | sticky::BACK => {
                if let Err(error) = self.sticky_command(cmd.0, window, cx) {
                    self.message("warn", error.to_string(), cx);
                }
            }
            id if hierarchy::command(id).is_some() => self.hierarchy_command(id, window, cx),
            id if debug::handles(id) => self.debug_list_command(id, window, cx),
            id if repl::handles(id) => self.console_command(id, window, cx),
            id if id.starts_with("debug.") => self.debug_action(&id[6..], window, cx),
            id if windows::handles(id) => self.windows_command(id, window, cx),
            distant::menu::SHOW => self.show_remote_menu(window, cx),
            distant::menu::RETRY => self.connect_again(window, cx),
            id if window_focus::handles(id) => self.focus_window(id, window, cx),
            "more" => {
                let menu = self.title_items(0., 0, window, cx);
                self.open_menu_of("editor-more", menu, window, cx);
            }
            trust::MANAGE => self.manage_trust(window, cx),
            toolbars::RESET => self.reset_buttons(cx),
            "settings" => self.open_settings(&Value::Null, window, cx),
            settings::files::PAGE => self.show_preferences(window, cx),
            settings::files::SAME => self.show_same_settings(window, cx),
            menus::shortcuts::OPEN => self.show_shortcuts(window, cx),
            menus::shortcuts::DEFINE => self.define_shortcut(window, cx),
            run_commands::RUN => self.run_commands(&Value::Null, window, cx),
            id if text_history::handles(id) => self.recall_command(id, window, cx),
            id if view_parts::handles(id) => self.parts_command(id, window, cx),
            id if menus::shortcuts::handles(id) => self.shortcuts_command(id, window, cx),
            id if menus::shortcuts::inspect::handles(id) => {
                self.inspect_key_mappings(id, window, cx);
            }
            id if settings::commands::handles(id) => {
                self.settings_command(id, &Value::Null, window, cx)
            }
            id if accounts::handles(id) => self.account_command(id, window, cx),
            id if profiles::handles(id) => self.profiles_command(id, window, cx),
            "settings.user" | "settings.workspace" | "keybindings" => {
                self.open_preference_file(cmd.0, window, cx)
            }
            "theme" => self.pick_theme(None, window, cx),
            id if color_themes::handles(id) => self.theme_command(id, window, cx),
            "workbench.action.selectIconTheme" => {
                self.pick_icon_theme(file_icons::Kind::File, window, cx)
            }
            "workbench.action.selectProductIconTheme" => {
                self.pick_icon_theme(file_icons::Kind::Product, window, cx)
            }
            "workbench.action.clearCommandHistory" => self.clear_quick_history(true, window, cx),
            "workbench.action.clearEditorHistory" => self.clear_quick_history(false, window, cx),
            "workbench.action.clearEditorHistoryWithoutConfirm" => self.quick.opened.clear(),
            id if local_history::handles(id) => self.history_command(id, window, cx),
            "recent" => self.choose_recent(window, cx),
            "clearRecent" => self.clear_recent(window, cx),
            "expandSelection" | "shrinkSelection" => {
                self.smart_select(cmd.0 == "shrinkSelection", cx)
            }
            "new" => self.new_file(window, cx),
            id if new_tab::handles(id) => self.new_tab(id, self.groups.focused(), window, cx),
            comparing::UNTITLED => self.compare_new_files(window, cx),
            new_file::LIST => self.show_new_files(window, cx),
            new_file::CREATE => self.create_new_file(&Value::Null, window, cx),
            "newNotebook" | "openNotebook" | "asNotebook" | "runCell" | "addCode"
            | "addMarkdown" | "deleteCell" | "selectAllCells" => {
                self.notebook_command(cmd.0, window, cx)
            }
            id if notebook::compare::handles(id) => self.cells_command(id, window, cx),
            id if notebook::handles(id) => self.notebook_command(id, window, cx),
            "saveWorkspaceAs" => self.save_project_as(self.workspace.project.clone(), window, cx),
            id if projects::commands::handles(id) => self.project_command(id, window, cx),
            projects::from_editor::OPEN => self.open_edited_workspace(None, window, cx),
            "open" | "openEncoding" | "folder" | "addFolder" | "openWorkspace" | "load"
            | "vsix" | "install" => self.prompt(cmd.0, window, cx),
            installs::UPDATE_ALL => self.update_all_extensions(window, cx),
            installs::PROFILES => self.choose_extension_profile(window, cx),
            id if installs::sides::handles(id) => self.choose_for_side(id, window, cx),
            id if gallery::commands::handles(id) => self.gallery_command(id, window, cx),
            "openWith" => self.reopen_with(window, cx),
            "save" | "saveAs" => self.save_active(cmd.0 == "saveAs", window, cx),
            id if file_dialogs::local::handles(id) => self.local_command(id, window, cx),
            "languageMode" => self.choose_mode(window, cx),
            readonly::SET | readonly::CLEAR | readonly::TOGGLE | readonly::RESET => {
                self.readonly_command(cmd.0, cx)
            }
            id if diff::commands::handles(id) => self.comparison_command(id, None, window, cx),
            id if diff::viewer::handles(id) => self.diff_viewer_command(id, window, cx),
            id if diff::many::commands::handles(id) => {
                self.multi_diff_command(id, None, window, cx)
            }
            "compareSaved" => self.compare_saved(window, cx),
            review::CLIPBOARD => self.compare_clipboard(window, cx),
            "editor.action.openLink" => self.open_document_link(window, cx),
            "highlight.trigger" => self.request_highlights(None, cx),
            "navigate.next" | "navigate.prev" => {
                let previous = cmd.0 == "navigate.prev";
                if self.active_merge().is_some() {
                    let id = if previous {
                        source_control::merge::PREVIOUS
                    } else {
                        source_control::merge::NEXT
                    };
                    self.merge_command(id, window, cx);
                } else if self.diff_uri().is_some() || self.active_multi_diff().is_some() {
                    let id = if previous {
                        diff::commands::PREVIOUS
                    } else {
                        diff::commands::NEXT
                    };
                    self.comparison_command(id, None, window, cx);
                } else {
                    self.navigate_highlight(previous, cx);
                }
            }
            "revert" => self.revert(window, cx),
            REVERT_CLOSE => self.revert_and_close(window, cx),
            "autoSave" => self.toggle_auto_save(cx),
            "saveAll" | saving::commands::FILES | saving::commands::GROUP => {
                self.save_all(cmd.0, window, cx)
            }
            saving::commands::RAW => self.save_raw(window, cx),
            "reopenClosed" => self.reopen_closed(window, cx),
            // The editor behind the bar must not close unseen.
            "close" if self.secondary_maximized() => {
                self.maximize_command(maximized::RESTORE, window, cx);
            }
            "close" => {
                if self.groups.split() && self.groups.selected(self.groups.focused()).is_none() {
                    self.close_empty_group(self.groups.focused(), window, cx);
                } else if self.tabs.is_empty() {
                    self.request_close(window, cx)
                } else {
                    self.close_active(window, cx)
                }
            }
            id if closing::handles(id) => self.close_editors(id, None, window, cx),
            id if modal::handles(id) => self.modal_command(id, window, cx),
            id if halves::handles(id) => self.halves_command(id, window, cx),
            id if walkthroughs::handles(id) => self.guides_command(id, window, cx),
            id if playground::handles(id) => self.playground_command(id, window, cx),
            id if group_merge::handles(id) => self.group_merge_command(id, window, cx),
            id if editor_walk::handles(id) => {
                self.walk_editors(id, &Value::Null, window, cx);
            }
            editor_types::TOGGLE if self.toggles_cells() => self.toggle_cells(cx),
            editor_types::AS_TEXT if self.compares_editors() => {
                self.reopen_compared("default", window, cx);
            }
            id if editor_types::handles(id) => self.editor_type_command(id),
            id if tab_moves::handles(id) => self.move_editor_command(id, &Value::Null, window, cx),
            id if linked::is_split(id) || id.starts_with("group.") => {
                self.group_command(cmd.0, window, cx)
            }
            "next" | "previous" => self.open_beside(cmd.0 == "next", window, cx),
            id if navigation::handles(id) => self.navigate(id, window, cx),
            id if frame::handles(id) => self.frame_command(id, window, cx),
            id if help::handles(id) => self.help_command(id, window, cx),
            id if updates::handles(id) => self.update_command(id, &Value::Null, window, cx),
            id if parts::handles(id) => self.part_command(id, window, cx),
            id if parts::banner::handles(id) => self.banner_command(id, window, cx),
            managed::DIAGNOSTICS => self.show_policy_diagnostics(window, cx),
            metered::CONFIGURE => self.pick_metered(window, cx),
            id if arrangement::handles(id) => self.layout_command(id, window, cx),
            id if arrangement::named::handles(id) => self.named_layout_command(id, window, cx),
            id if notices::handles(id) => self.notice_command(id, window, cx),
            maximized::MAXIMIZE | maximized::RESTORE | maximized::TOGGLE => {
                self.maximize_command(cmd.0, window, cx);
            }
            scroll_lock::TOGGLE | scroll_lock::HOLD => self.lock_scrolling(cmd.0, window, cx),
            id if shell_command::handles(id) => self.shell_command(id, window, cx),
            id if file_commands::handles(id) => self.file_command(id, None, window, cx),
            id if outline::handles(id) => self.outline_command(id, window, cx),
            id if tree_find::handles(id) => self.find_command(id, window, cx),
            list_extras::HOVER_ANY => self.command(&Cmd("hover"), window, cx),
            id if list_commands::handles(id) => self.run_list_command(id, window, cx),
            tree_pins::TOGGLE => self.toggle_pins(window, cx),
            id if crumbs::handles(id) => self.crumb_command(id, window, cx),
            id if inline::commands::action(id).is_some() => {
                self.inline_action(inline::commands::action(id).unwrap(), window, cx)
            }
            id if signatures::handles(id) => self.signature_command(id, cx),
            id if tests_here::handles(id) => self.run_tests_here(id, window, cx),
            test_tree::GO_TO => {
                if let Some(at) = self.selected_test() {
                    self.go_to_test(at, true, window, cx);
                }
            }
            id if media::handles(id) => self.image_command(id, window, cx),
            id if media::search::handles(id) => self.pdf_command(id, window, cx),
            open_editors::FOCUS => self.focus_open_editors(window, cx),
            id if explorer::sections::toggled(id).is_some() => {
                self.toggle_section(explorer::sections::toggled(id).unwrap(), window, cx)
            }
            id if id.starts_with("explorer.") || explorer::compact(id).is_some() => {
                self.explorer_command(id, window, cx)
            }
            "explorer" => self.show_side(Sidebar::Explorer, window, cx),
            "workbench.view.testing" => self.show_side(Sidebar::Testing, window, cx),
            "testing.runAll"
            | "testing.debugAll"
            | "testing.coverageAll"
            | "testing.startContinuousRun"
            | "testing.showHistory"
            | "testing.reRunLastRun"
            | "testing.reRunFailedFromLastRun"
            | "testing.debugLastRun"
            | "testing.debugFailedFromLastRun"
            | "testing.coverageLastRun"
            | "testing.refreshTests" => {
                self.show_side(Sidebar::Testing, window, cx);
                let op = match cmd.0 {
                    "testing.runAll" => "run",
                    "testing.debugAll" => "debug",
                    "testing.coverageAll" => "coverage",
                    "testing.startContinuousRun" => "watch",
                    "testing.showHistory" => "history",
                    "testing.reRunLastRun" => "rerun",
                    "testing.reRunFailedFromLastRun" => "failed",
                    "testing.debugLastRun" => "debugAgain",
                    "testing.debugFailedFromLastRun" => "debugFailed",
                    "testing.coverageLastRun" => "coverageAgain",
                    _ => "refresh",
                };
                self.tell_tests(op, None, json!([]), cx);
            }
            id if coverage::handles(id) => self.coverage_command(id, window, cx),
            id if test_results::handles(id) => self.result_command(id, window, cx),
            id if test_view::handles(id) => self.test_view_command(id, window, cx),
            test_filter::FOCUS => self.focus_test_filter(window, cx),
            "testing.clearTestResults" => self.test_action("clear", None, cx),
            "testing.cancelRun" => self.test_action("cancel", None, cx),
            "testing.stopContinuousRun" => self.test_action("unwatch", None, cx),
            "extensions" => self.show_side(Sidebar::Extensions, window, cx),
            id if ports::handles(id) => self.ports_command(id, window, cx),
            id if developer::handles(id) => self.developer_command(id, window, cx),
            id if search_editor::handles(id) => self.search_editor_command(id, window, cx),
            id if find_view::handles(id) => self.search_command(id, window, cx),
            replacement::REVIEW => self.review_replacements(window, cx),
            replacement::CANCEL => self.cancel_sidebar_search(cx),
            id if source_control::merge::handles(id) => self.merge_command(id, window, cx),
            id if graph::handles(id) => self.graph_command(id, window, cx),
            id if id.starts_with("codeGPUI.git.") && !source_control::commits::handles(id) => {
                self.change_row_command(id, window, cx)
            }
            id if id.starts_with("git.") || source_control::commits::handles(id) => {
                self.git_command(id, window, cx)
            }
            "scm" => self.show_side(Sidebar::Git, window, cx),
            "workbench.action.editor.nextChange" => self.navigate_scm_change(false, cx),
            "workbench.action.editor.previousChange" => self.navigate_scm_change(true, cx),
            id if quick_diff::handles(id) => self.quick_diff_command(id, window, cx),
            id if source_control::changes::handles(id) => self.changes_command(id, window, cx),
            id if repositories::handles(id) => self.repositories_command(id, window, cx),
            "scm.openChanges" => {
                if self.host.is_none() {
                    self.message("info", "No source control extension is running.", cx);
                } else if self.require_trust_in_folder(cx) {
                    self.execute(cmd.0);
                }
            }
            id @ ("files.openTimeline"
            | "timeline.showWorkspaceTimeline"
            | "timeline.refresh"
            | "timeline.focus"
            | "timeline.toggleFollowActiveEditor") => self.timeline_command(id, None, window, cx),
            timeline::COMPARE => self.compare_timeline(window, cx),
            "refresh" => self.refresh_side(self.focused_side(), cx),
            "secondary" => {
                self.set_secondary(!self.secondary.visible, window, cx);
                let text = match self.secondary.visible {
                    true => "Secondary Side Bar shown",
                    false => "Secondary Side Bar hidden",
                };
                self.speak(text, cx);
            }
            view_locations::MOVE
            | view_locations::FOCUSED
            | view_locations::RESET
            | view_locations::RESET_FOCUSED
            | view_locations::PANEL_TO_SECONDARY
            | view_locations::SECONDARY_TO_PANEL
            | view_locations::MOVE_UP
            | view_locations::MOVE_DOWN
            | view_locations::MOVE_LEFT
            | view_locations::MOVE_RIGHT => self.view_location_command(cmd.0, window, cx),
            "sidebar" => {
                self.sidebar_visible = !self.sidebar_visible;
                self.load_views();
                self.sync_panels();
                self.focus_editor(window, cx);
                let text = match self.sidebar_visible {
                    true => "Primary Side Bar shown",
                    false => "Primary Side Bar hidden",
                };
                self.speak(text, cx);
            }
            "panel" if self.bottom_visible => {
                self.bottom_visible = false;
                self.sync_terminal_selection();
                self.focus_editor(window, cx);
            }
            "terminal" if self.tab_open(Bottom::Terminal) => {
                self.lower_tab(Bottom::Terminal);
                self.focus_editor(window, cx);
            }
            "output" if self.tab_open(Bottom::Output) => {
                self.lower_tab(Bottom::Output);
                self.focus_editor(window, cx);
            }
            tasks::MANAGE => self.manage_folder_tasks(window, cx),
            tasks::CONFIGURE | tasks::DEFAULT_BUILD | tasks::DEFAULT_TEST => {
                self.configure_task(cmd.0, window, cx)
            }
            id if tasks::handles(id) => self.task_file_command(id, window, cx),
            "runTask" | "rerunTask" | "restartTask" | "buildTask" | "testTask" | "cleanTask"
            | "rebuildTask" | "stopTask" | "showTasks" | "switchTask" | "stopTasks"
            | "runningTasks" | "restartTasks" => self.task_command(cmd.0, window, cx),
            terminals::editor::NEW => self.new_terminal_editor(None, window, cx),
            terminals::editor::SIDE => self.new_terminal_editor(Some(-2), window, cx),
            terminals::profiles::SELECT => self.choose_shell_profile(true, window, cx),
            terminals::ZOOM_IN => self.zoom_terminals(Some(1), cx),
            terminals::ZOOM_OUT => self.zoom_terminals(Some(-1), cx),
            terminals::ZOOM_RESET => self.zoom_terminals(None, cx),
            id if accessible_view::handles(id) => self.accessible_command(id, window, cx),
            id if terminals::commands::handles(id) => self.terminal_command(id, window, cx),
            "terminalNew" => self.new_shell(window, cx),
            "terminalSplitPanel" => self.split_panel_terminal(window, cx),
            "terminalProfile" => self.choose_shell_profile(false, window, cx),
            "terminal" => self.show_bottom(Bottom::Terminal, window, cx),
            "panel" => self.show_bottom(self.bottom, window, cx),
            "output" => self.show_bottom(Bottom::Output, window, cx),
            "workbench.action.showOutputChannels"
            | "workbench.output.action.clearOutput"
            | "output.lock" => self.output_command(cmd.0, window, cx),
            id if output::handles(id) => self.output_command(id, window, cx),
            id if problems::handles(id) => self.problem_command(id, window, cx),
            id if refactor::handles(id) => self.refactor_command(id, window, cx),
            "workbench.panel.comments" => self.show_bottom(Bottom::Comments, window, cx),
            id if comment_threads::handles(id) => self.comment_command(id, false, window, cx),
            "workbench.action.addFileComment" => {
                self.comment_command("workbench.action.addComment", true, window, cx)
            }
            id @ ("workbench.action.addComment"
            | "workbench.action.focusCommentOnCurrentLine"
            | "editor.action.nextCommentThreadAction"
            | "editor.action.previousCommentThreadAction"
            | comment_threads::NEXT_COMMENTED
            | comment_threads::PREVIOUS_COMMENTED
            | comment_threads::NEXT_RANGE
            | comment_threads::PREVIOUS_RANGE
            | "editor.action.submitComment"
            | "workbench.action.hideComment") => self.comment_command(id, false, window, cx),
            "editor.action.fontZoomIn"
            | "editor.action.fontZoomOut"
            | "editor.action.fontZoomReset" => self.zoom_editor(cmd.0, cx),
            typing::OVERTYPE => self.toggle_overtype(cx),
            tab_focus::TOGGLE => self.toggle_tab_focus(cx),
            signals::TOGGLE_READER => self.toggle_reader(cx),
            reading::CURSOR => self.announce_cursor(window, cx),
            signals::SOUNDS | signals::TEXTS => {
                self.list_signals(cmd.0 == signals::SOUNDS, window, cx);
            }
            id if id == "editor.action.toggleRenderWhitespace"
                || id.starts_with("editor.action.renderWhitespace.") =>
            {
                if let Err(error) = self.set_whitespace(id, cx) {
                    self.message(
                        "error",
                        format!("Could not change whitespace rendering. {error:#}"),
                        cx,
                    );
                }
            }
            id if lookalikes::handles(id) => self.lookalike_command(id, &Value::Null, window, cx),
            id if inline::snooze::handles(id) => self.inline_command(id, &Value::Null, window, cx),
            id if group_navigation::handles(id) => self.navigate_group(id, window, cx),
            id if auxiliary::handles(id) => self.window_editor(id, self.active, window, cx),
            id if panel_position::handles(id) => self.position_panel(id, cx),
            id if group_sizing::handles(id) => self.size_command(id, window, cx),
            id if editor_layout::handles(id) => {
                if let Err(e) = self.editor_layout_command(id, &Value::Null, window, cx) {
                    self.message(
                        "error",
                        format!("Could not change editor layout. {e:#}"),
                        cx,
                    );
                }
            }
            id if view::tab_strip::command(id).is_some() => {
                if let Err(e) = self.tab_command(id, cx) {
                    self.message("error", format!("Could not change the tabs. {e:#}"), cx);
                }
            }
            id if zen::command(id) => {
                if let Err(e) = self.zen_command(id, window, cx) {
                    self.message("error", format!("Could not change Zen Mode. {e:#}"), cx);
                }
            }
            centered::TOGGLE => {
                self.resizing = None;
                self.centered.enabled = !self.centered.enabled;
                self.focus_editor(window, cx);
            }
            minimap::TOGGLE => {
                if let Err(error) = self.toggle_minimap(cx) {
                    self.message("error", format!("Could not change minimap. {error:#}"), cx);
                }
            }
            control_letters::TOGGLE => {
                if let Err(error) = self.toggle_control_letters(cx) {
                    self.message(
                        "error",
                        format!("Could not change the setting. {error:#}"),
                        cx,
                    );
                }
            }
            word_wrap::COMMAND => self.toggle_wrap(self.active, cx),
            "renameSymbol" => self.language_command(cmd.0, cx),
            "hover" if self.list_focused(window) => {
                self.run_list_command(list_extras::HOVER, window, cx);
            }
            "hover" => self.show_hover(&Value::Null, false, cx),
            settings::preferred::DROP_ACTION | settings::preferred::PASTE_ACTION => {
                self.configure_preferred(cmd.0, window, cx);
            }
            id if hovers::keys::handles(id) => {
                self.hover_command(id, &Value::Null, window, cx);
            }
            id if colors::handles(id) => self.color_command(id, window, cx),
            menu_key::SHOW => self.show_text_menu(window, cx),
            id if details::find::handles(id) => self.find_in_details(id, window, cx),
            page_reload::RELOAD => self.reload_pages(cx),
            id if sites::handles(id) => self.site_command(id, window, cx),
            locale::CHOOSE | locale::CLEAR => self.locale_command(cmd.0, window, cx),
            "codeAction" => {
                self.code_action(code_actions::FIX, &Value::Null, cx);
            }
            id if code_actions::handles(id) => {
                self.code_action(id, &Value::Null, cx);
            }
            id if action_list::handles(id) => {
                self.action_list_command(id, window, cx);
            }
            linked_editing::START => self.link_names(cx),
            linked_editing::CANCEL => self.unlink_names(cx),
            lenses::LIST => self.list_lenses(window, cx),
            line_hints::START | line_hints::STOP => self.line_hint_command(cmd.0, window, cx),
            signals::ASK_READER => self.ask_about_reader(cx),
            id if paste_choices::handles(id) => self.choices_command(id, cx),
            detection::DETECT => self.detect_language(cx),
            syntax::AGAIN => self.color_again(cx),
            id if goto::handles(id) => self.go_command(id, window, cx),
            id if peek::handles(id) => self.peek_command(id, window, cx),
            empty_hint::HIDE => self.close_empty_hint(cx),
            "editor.showCallHierarchy" | "editor.showTypeHierarchy" => {
                if self.active_key().is_some() && self.host.is_some() {
                    self.execute(cmd.0);
                } else {
                    self.message(
                        "info",
                        "Open a file with a matching language extension first.",
                        cx,
                    );
                }
            }
            "complete"
                if self
                    .focused_terminal(window, cx)
                    .is_some_and(|term| term.focus_handle(cx).is_focused(window)) =>
            {
                self.terminal_command("workbench.action.terminal.triggerSuggest", window, cx)
            }
            "complete" => self.complete(window, cx),
            "inline.trigger" => self.inline_action(host::InlineAction::Trigger, window, cx),
            "signature" => self.request_signature(false, window, cx),
            "toggleExtensionPaste" => self.toggle_extension_paste(window, cx),
            "pasteAs" | "pasteAsText" => {
                self.paste_action(cmd.0 == "pasteAsText", None, window, cx);
            }
            id if completions::keys::handles(id) => {
                self.suggest_command(id, &Value::Null, window, cx);
            }
            snippet_files::INSERT | snippet_files::SURROUND | snippet_files::FILL => {
                self.choose_snippet(cmd.0, cx)
            }
            snippet_files::OPEN => self.configure_snippets(window, cx),
            "editor.emmet.action.expandAbbreviation" if self.host.is_some() => self.execute(cmd.0),
            "format"
            | "formatSelection"
            | "formatChanges"
            | formatters::DOCUMENT_WITH
            | formatters::SELECTION_WITH => {
                if let Some(path) = self.active_key()
                    && self.host.is_some()
                {
                    let part = match cmd.0 {
                        "formatSelection" | formatters::SELECTION_WITH => json!(true),
                        "formatChanges" => json!("modified"),
                        _ => json!(false),
                    };
                    let choose = formatters::handles(cmd.0);
                    self.send(json!({"type":"format","path":path,"part":part,"choose":choose}));
                } else {
                    self.message(
                        "info",
                        "Open a document and load a formatter extension first.",
                        cx,
                    )
                }
            }
            // A desktop check that runs a wrong name would check nothing.
            id => debug_assert!(
                !cfg!(feature = "smoke") || COMMANDS.iter().any(|entry| entry.0 == id),
                "there is no command {id}"
            ),
        }
        cx.notify()
    }
}
